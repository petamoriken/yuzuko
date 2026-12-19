//! `Yuzuko.FsFile`. The descriptor is shared with background operations.
//!
//! Closing waits for an in-flight operation on this file, then restores a
//! raw terminal and drops the descriptor. The file mutex is taken before the
//! terminal mutex. Dropping the last handle closes it when the caller did not.

use std::fs::File;
use std::sync::{Arc, Mutex};

use yuzuko_macros::op;

use super::error::{self, FsError};
use super::io::{self, FileTime};
use super::settle;
use super::value;
use crate::op::{Js, OpError};

pub struct FsFile {
  inner: Arc<Mutex<Option<File>>>,
  terminal: Mutex<io::TerminalState>,
}

unsafe impl v8::cppgc::GarbageCollected for FsFile {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"FsFile"
  }
}

impl FsFile {
  pub(super) fn from_std(file: File) -> Self {
    Self {
      inner: Arc::new(Mutex::new(Some(file))),
      terminal: Mutex::new(io::TerminalState::new()),
    }
  }

  /// Duplicates this descriptor for demux.
  ///
  /// On Unix the duplicate shares the file offset, so a regular file is
  /// only read with `pread`. On Windows a regular file is reopened with the
  /// read access that handle already has, because a duplicated handle shares
  /// the file pointer. A pipe is read through EOF on that shared offset.
  pub(super) fn duplicate_for_demux(
    &self,
  ) -> Result<crate::demux_file::DemuxSource, FsError> {
    let mut guard =
      self.inner.lock().unwrap_or_else(|error| error.into_inner());
    let Some(file) = guard.as_mut() else {
      return Err(FsError::closed());
    };
    let mut dup = file.try_clone().map_err(FsError::io)?;
    let meta = dup.metadata().map_err(FsError::io)?;
    if meta.is_file() {
      return Ok(crate::demux_file::DemuxSource::Random(
        crate::demux_file::MediaFile::new(dup, meta.len())
          .map_err(FsError::io)?,
      ));
    }
    if meta.is_dir() {
      return Err(FsError::directory());
    }
    let bytes =
      crate::demux_file::read_to_end(&mut dup).map_err(FsError::io)?;
    Ok(crate::demux_file::DemuxSource::Sequential(bytes))
  }

  pub(super) fn close_now(&self) -> Result<(), FsError> {
    let mut guard =
      self.inner.lock().unwrap_or_else(|error| error.into_inner());
    let Some(file) = guard.take() else {
      return Err(FsError::closed());
    };
    let restored = {
      let mut terminal = self
        .terminal
        .lock()
        .unwrap_or_else(|error| error.into_inner());
      io::restore_terminal(&file, &mut terminal)
    };
    drop(file);
    restored
  }

  fn with_file<T>(
    &self,
    body: impl FnOnce(&mut File) -> Result<T, FsError>,
  ) -> Result<T, FsError> {
    lock_map(&self.inner, body)
  }
}

fn lock_map<T>(
  inner: &Mutex<Option<File>>,
  body: impl FnOnce(&mut File) -> Result<T, FsError>,
) -> Result<T, FsError> {
  let mut guard = inner.lock().unwrap_or_else(|error| error.into_inner());
  let Some(file) = guard.as_mut() else {
    return Err(FsError::closed());
  };
  body(file)
}

struct ReadPayload {
  bytes: Vec<u8>,
  requested: usize,
}

fn read_shared(
  inner: &Mutex<Option<File>>,
  requested: usize,
) -> Result<ReadPayload, FsError> {
  lock_map(inner, |file| {
    let bytes = io::read_at(file, requested)?;
    Ok(ReadPayload { bytes, requested })
  })
}

#[op]
impl FsFile {
  #[promise]
  fn read(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let (view, requested) = read_view(scope, buffer)?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || read_shared(&inner, requested),
      move |scope, resolver, result| {
        super::complete(scope, resolver, result, |scope, read: ReadPayload| {
          let view = v8::Local::new(scope, &view);
          value::write_view(scope, view, &read.bytes)?;
          value::count_value(
            scope,
            io::read_outcome(read.bytes.len(), read.requested),
          )
        })
      }
    )
  }

  fn read_sync(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Option<u32>, OpError> {
    let (view, requested) = read_view(scope, buffer)?;
    let read = self.with_file(|file| io::read_at(file, requested));
    let read = super::ready(scope, read)?;
    let view = v8::Local::new(scope, view);
    let written = value::write_view(scope, view, &read);
    super::ready(scope, written)?;
    Ok(io::read_outcome(read.len(), requested))
  }

  #[promise]
  fn write(
    &self,
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let bytes = write_bytes(scope, data)?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || { lock_map(&inner, |file| io::write_at(file, &bytes)) },
      |scope, resolver, result| {
        super::complete(scope, resolver, result, |scope, count| {
          value::number_value(scope, count as f64)
        })
      }
    )
  }

  fn write_sync(
    &self,
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
  ) -> Result<u32, OpError> {
    let bytes = write_bytes(scope, data)?;
    let count = self.with_file(|file| io::write_at(file, &bytes));
    let count = super::ready(scope, count)?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
  }

  #[promise]
  fn seek(
    &self,
    scope: &mut v8::PinScope,
    offset: f64,
    whence: f64,
  ) -> Result<Js, OpError> {
    let from = super::ready(scope, io::seek_from(offset, whence))?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::seek_file(file, from)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, |scope, position| {
          value::number_value(scope, position as f64)
        })
      }
    )
  }

  fn seek_sync(
    &self,
    scope: &mut v8::PinScope,
    offset: f64,
    whence: f64,
  ) -> Result<f64, OpError> {
    let from = super::ready(scope, io::seek_from(offset, whence))?;
    let position =
      super::ready(scope, self.with_file(|file| io::seek_file(file, from)))?;
    Ok(position as f64)
  }

  #[promise]
  fn stat(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::stat_file(file)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, |scope, info| {
          value::info_value(scope, &info)
        })
      }
    )
  }

  fn stat_sync(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let info = self.with_file(|file| io::stat_file(file));
    let info = super::ready(scope, info)?;
    let value = value::info_value(scope, &info);
    let value = super::ready(scope, value)?;
    Ok(Js(v8::Global::new(scope, value)))
  }

  #[promise]
  fn truncate(
    &self,
    scope: &mut v8::PinScope,
    len: Option<f64>,
  ) -> Result<Js, OpError> {
    let len = super::ready(scope, io::byte_length(len.unwrap_or(0.0)))?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::truncate_file(file, len)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, value::undefined_value)
      }
    )
  }

  fn truncate_sync(
    &self,
    scope: &mut v8::PinScope,
    len: Option<f64>,
  ) -> Result<(), OpError> {
    let len = super::ready(scope, io::byte_length(len.unwrap_or(0.0)))?;
    super::ready(scope, self.with_file(|file| io::truncate_file(file, len)))
  }

  #[promise]
  fn sync(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    self.sync_kind(scope, false)
  }

  fn sync_sync(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    super::ready(scope, self.with_file(|file| io::sync_file(file, false)))
  }

  #[promise]
  fn sync_data(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    self.sync_kind(scope, true)
  }

  fn sync_data_sync(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    super::ready(scope, self.with_file(|file| io::sync_file(file, true)))
  }

  fn close(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    super::ready(scope, self.close_now())
  }

  #[promise]
  fn lock(
    &self,
    scope: &mut v8::PinScope,
    exclusive: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    let exclusive = exclusive_flag(scope, exclusive)?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::lock_file(file, exclusive)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, value::undefined_value)
      }
    )
  }

  fn lock_sync(
    &self,
    scope: &mut v8::PinScope,
    exclusive: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    let exclusive = exclusive_flag(scope, exclusive)?;
    super::ready(scope, self.with_file(|file| io::lock_file(file, exclusive)))
  }

  #[promise]
  fn try_lock(
    &self,
    scope: &mut v8::PinScope,
    exclusive: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    let exclusive = exclusive_flag(scope, exclusive)?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::try_lock_file(file, exclusive)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, |scope, locked: bool| {
          Ok(v8::Boolean::new(scope, locked).into())
        })
      }
    )
  }

  fn try_lock_sync(
    &self,
    scope: &mut v8::PinScope,
    exclusive: Option<v8::Local<v8::Value>>,
  ) -> Result<bool, OpError> {
    let exclusive = exclusive_flag(scope, exclusive)?;
    super::ready(
      scope,
      self.with_file(|file| io::try_lock_file(file, exclusive)),
    )
  }

  #[promise]
  fn unlock(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::unlock_file(file)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, value::undefined_value)
      }
    )
  }

  fn unlock_sync(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    super::ready(scope, self.with_file(|file| io::unlock_file(file)))
  }

  #[promise]
  fn utime(
    &self,
    scope: &mut v8::PinScope,
    atime: v8::Local<v8::Value>,
    mtime: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let (atime, mtime) = utime_times(scope, atime, mtime)?;
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::utime_file(file, atime, mtime)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, value::undefined_value)
      }
    )
  }

  fn utime_sync(
    &self,
    scope: &mut v8::PinScope,
    atime: v8::Local<v8::Value>,
    mtime: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let (atime, mtime) = utime_times(scope, atime, mtime)?;
    super::ready(
      scope,
      self.with_file(|file| io::utime_file(file, atime, mtime)),
    )
  }

  fn is_terminal(&self, scope: &mut v8::PinScope) -> Result<bool, OpError> {
    super::ready(scope, self.with_file(|file| io::is_terminal(file)))
  }

  fn set_raw(
    &self,
    scope: &mut v8::PinScope,
    mode: v8::Local<v8::Value>,
    options: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    let mode = boolean_mode(scope, mode)?;
    let cbreak = value::cbreak_arg(scope, options);
    let cbreak = super::ready(scope, cbreak)?;
    super::ready(scope, self.set_raw_now(mode, cbreak))
  }
}

impl FsFile {
  fn set_raw_now(&self, raw: bool, cbreak: bool) -> Result<(), FsError> {
    let mut guard =
      self.inner.lock().unwrap_or_else(|error| error.into_inner());
    let Some(file) = guard.as_mut() else {
      return Err(FsError::closed());
    };
    let mut terminal = self
      .terminal
      .lock()
      .unwrap_or_else(|error| error.into_inner());
    io::set_raw(file, &mut terminal, raw, cbreak)
  }

  fn sync_kind(
    &self,
    scope: &mut v8::PinScope,
    data_only: bool,
  ) -> Result<Js, OpError> {
    let inner = Arc::clone(&self.inner);
    settle!(
      scope,
      move || lock_map(&inner, |file| io::sync_file(file, data_only)),
      |scope, resolver, result| {
        super::complete(scope, resolver, result, value::undefined_value)
      }
    )
  }
}

pub(super) fn dispose(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if let Err(error) = close_receiver(scope, args.this()) {
    error::throw(scope, error);
  }
}

pub(super) fn async_dispose(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    error::throw(scope, FsError::failed());
    return;
  };
  ret.set(resolver.get_promise(scope).into());
  match close_receiver(scope, args.this()) {
    Ok(()) => {
      let _ = resolver.resolve(scope, v8::undefined(scope).into());
    }
    Err(error) => {
      let exception = error.exception(scope);
      let _ = resolver.reject(scope, exception);
    }
  }
}

fn read_view(
  scope: &mut v8::PinScope,
  buffer: v8::Local<v8::Value>,
) -> Result<(v8::Global<v8::ArrayBufferView>, usize), OpError> {
  let view = value::require_view(scope, buffer);
  super::ready(scope, view)
}

fn write_bytes(
  scope: &mut v8::PinScope,
  data: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  let bytes = value::copy_source(scope, data);
  super::ready(scope, bytes)
}

fn exclusive_flag(
  scope: &mut v8::PinScope,
  exclusive: Option<v8::Local<v8::Value>>,
) -> Result<bool, OpError> {
  let exclusive = value::exclusive_arg(scope, exclusive);
  super::ready(scope, exclusive)
}

fn utime_times(
  scope: &mut v8::PinScope,
  atime: v8::Local<v8::Value>,
  mtime: v8::Local<v8::Value>,
) -> Result<(FileTime, FileTime), OpError> {
  Ok((file_time(scope, atime)?, file_time(scope, mtime)?))
}

fn file_time(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<FileTime, OpError> {
  let time = value::time_arg(scope, value);
  let time = super::ready(scope, time)?;
  super::ready(scope, io::check_time(time))?;
  Ok(time)
}

fn boolean_mode(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<bool, OpError> {
  let read = {
    v8::tc_scope!(let tc, scope);
    let flag = value.boolean_value(tc);
    if let Some(exception) = tc.exception() {
      Err(v8::Global::new(tc, exception))
    } else {
      Ok(flag)
    }
  };
  match read {
    Ok(flag) => Ok(flag),
    Err(exception) => {
      let exception = v8::Local::new(scope, exception);
      Err(OpError::thrown(scope, exception))
    }
  }
}

fn close_receiver(
  scope: &mut v8::PinScope,
  this: v8::Local<v8::Object>,
) -> Result<(), FsError> {
  let Some(host) = (unsafe { crate::op::host_ref::<FsFile>(scope, this) })
  else {
    return Err(FsError::type_("illegal invocation"));
  };
  host.get().close_now()
}

pub(super) fn open_demux_file(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<crate::demux_file::DemuxSource>, OpError> {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Ok(None);
  };
  // The brand is the pollution boundary. Prototype methods are not called.
  if !crate::op::has_brand(scope, object, std::any::type_name::<FsFile>()) {
    return Ok(None);
  }
  let opened = {
    let Some(file) = (unsafe { crate::op::host_ref::<FsFile>(scope, object) })
    else {
      return Ok(None);
    };
    file.get().duplicate_for_demux()
  };
  match opened {
    Ok(source) => Ok(Some(source)),
    Err(error) => Err(error.into_op_error(scope)),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn scratch(name: &str) -> std::path::PathBuf {
    std::env::temp_dir()
      .join(format!("yuzuko-demux-{name}-{}", std::process::id()))
  }

  #[test]
  fn a_closed_file_is_rejected() {
    let path = scratch("closed");
    std::fs::write(&path, b"mp4").unwrap();
    let host = FsFile::from_std(std::fs::File::open(&path).unwrap());
    host.close_now().unwrap();
    let result = host.duplicate_for_demux();
    let _ = std::fs::remove_file(&path);
    match result {
      Err(FsError::Os {
        class: super::error::Class::BadResource,
        message,
        ..
      }) => assert_eq!(message, "The file is closed."),
      other => panic!("{other:?}"),
    }
  }

  #[test]
  fn a_directory_is_not_media() {
    let path = scratch("dir");
    std::fs::create_dir_all(&path).unwrap();
    let opened = std::fs::File::open(&path);
    let Ok(file) = opened else {
      let _ = std::fs::remove_dir(&path);
      return;
    };
    let host = FsFile::from_std(file);
    let result = host.duplicate_for_demux();
    let _ = std::fs::remove_dir(&path);
    match result {
      Err(FsError::Os {
        class: super::error::Class::IsADirectory,
        message,
        ..
      }) => assert_eq!(message, "The path is a directory."),
      other => panic!("{other:?}"),
    }
  }
}
