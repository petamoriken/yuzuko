//! `Yuzuko` file-system functions.
//!
//! Synchronous functions block the calling thread. Asynchronous functions
//! copy their arguments, run the operating-system call on a background
//! thread, and settle the promise on this realm's event loop.

use super::file::FsFile;
use super::io::{self, OpenFlags};
use super::value;
use super::watch::FsWatcher;
use super::{complete, ready, settle};
use crate::op::{Bytes, Js, New, OpError, OpException, ToV8};

pub(super) fn define(scope: &mut v8::PinScope) {
  let yuzuko = crate::namespace(scope, "Yuzuko");
  define_async(scope, yuzuko, "open", 1, None, open);
  define_fn(scope, yuzuko, "openSync", 1, open_sync);
  define_async(scope, yuzuko, "create", 1, None, create);
  define_fn(scope, yuzuko, "createSync", 1, create_sync);
  define_async(scope, yuzuko, "file", 1, None, file);
  define_fn(scope, yuzuko, "fileSync", 1, file_sync);
  define_async(scope, yuzuko, "readFile", 1, Some(1), read_file);
  define_fn(scope, yuzuko, "readFileSync", 1, read_file_sync);
  define_async(scope, yuzuko, "readTextFile", 1, Some(1), read_text_file);
  define_fn(scope, yuzuko, "readTextFileSync", 1, read_text_file_sync);
  define_async(scope, yuzuko, "writeFile", 2, Some(2), write_file);
  define_fn(scope, yuzuko, "writeFileSync", 2, write_file_sync);
  define_async(scope, yuzuko, "writeTextFile", 2, Some(2), write_text_file);
  define_fn(scope, yuzuko, "writeTextFileSync", 2, write_text_file_sync);
  define_async(scope, yuzuko, "mkdir", 1, None, mkdir);
  define_fn(scope, yuzuko, "mkdirSync", 1, mkdir_sync);
  define_async(scope, yuzuko, "remove", 1, None, remove);
  define_fn(scope, yuzuko, "removeSync", 1, remove_sync);
  define_async(scope, yuzuko, "rename", 2, None, rename);
  define_fn(scope, yuzuko, "renameSync", 2, rename_sync);
  define_async(scope, yuzuko, "stat", 1, None, stat);
  define_fn(scope, yuzuko, "statSync", 1, stat_sync);
  define_async(scope, yuzuko, "lstat", 1, None, lstat);
  define_fn(scope, yuzuko, "lstatSync", 1, lstat_sync);
  define_async(scope, yuzuko, "readDir", 1, None, read_dir);
  define_fn(scope, yuzuko, "readDirSync", 1, read_dir_sync);
  define_async(scope, yuzuko, "copyFile", 2, None, copy_file);
  define_fn(scope, yuzuko, "copyFileSync", 2, copy_file_sync);
  define_async(scope, yuzuko, "realPath", 1, None, real_path);
  define_fn(scope, yuzuko, "realPathSync", 1, real_path_sync);
  define_async(scope, yuzuko, "truncate", 1, None, truncate);
  define_fn(scope, yuzuko, "truncateSync", 1, truncate_sync);
  define_async(scope, yuzuko, "makeTempDir", 0, None, make_temp_dir);
  define_fn(scope, yuzuko, "makeTempDirSync", 0, make_temp_dir_sync);
  define_async(scope, yuzuko, "makeTempFile", 0, None, make_temp_file);
  define_fn(scope, yuzuko, "makeTempFileSync", 0, make_temp_file_sync);
  define_async(scope, yuzuko, "chmod", 2, None, chmod);
  define_fn(scope, yuzuko, "chmodSync", 2, chmod_sync);
  define_async(scope, yuzuko, "chown", 3, None, chown);
  define_fn(scope, yuzuko, "chownSync", 3, chown_sync);
  define_fn(scope, yuzuko, "umask", 0, umask);
  define_async(scope, yuzuko, "link", 2, None, link);
  define_fn(scope, yuzuko, "linkSync", 2, link_sync);
  define_async(scope, yuzuko, "symlink", 2, None, symlink);
  define_fn(scope, yuzuko, "symlinkSync", 2, symlink_sync);
  define_async(scope, yuzuko, "readLink", 1, None, read_link);
  define_fn(scope, yuzuko, "readLinkSync", 1, read_link_sync);
  define_async(scope, yuzuko, "utime", 3, None, utime);
  define_fn(scope, yuzuko, "utimeSync", 3, utime_sync);
  define_fn(scope, yuzuko, "watchFs", 1, watch_fs);
  iterate_directories(scope, yuzuko);
}

/// Installs a function that returns a promise. What the call would throw
/// rejects that promise instead, as in Deno.
///
/// `signal_in` is the argument whose `signal` aborts the call.
fn define_async(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  name: &str,
  length: i32,
  signal_in: Option<i32>,
  callback: impl v8::MapFnTo<v8::FunctionCallback> + Copy,
) {
  let inner = crate::op::function(scope, callback);
  let options = v8::Integer::new(scope, signal_in.unwrap_or(-1));
  let elements = [inner.into(), options.into()];
  let data = v8::Array::new_with_elements(scope, &elements);
  let outer = crate::op::build(scope, |_| {
    v8::Function::builder(run_async)
      .data(data.into())
      .length(length)
  });
  let key = v8::String::new(scope, name).unwrap();
  outer.set_name(key);
  let _ = target.set(scope, key.into(), outer.into());
}

fn run_async(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  v8::tc_scope!(let tc, scope);
  match call_async(tc, &args) {
    Some(value) => ret.set(value),
    None => {
      if !tc.can_continue() {
        tc.rethrow();
        return;
      }
      let Some(error) = tc.exception() else {
        return;
      };
      tc.reset();
      let resolver = crate::op::resolver(tc);
      let _ = resolver.reject(tc, error);
      ret.set(resolver.get_promise(tc).into());
    }
  }
}

fn call_async<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Option<v8::Local<'s, v8::Value>> {
  let data = v8::Local::<v8::Array>::try_from(args.data()).ok()?;
  let inner = data.get_index(scope, 0)?;
  let inner = v8::Local::<v8::Function>::try_from(inner).ok()?;
  let options = data.get_index(scope, 1)?.int32_value(scope)?;
  let signal = match options {
    -1 => None,
    index => abort_signal(scope, args.get(index))?,
  };
  let list: Vec<_> = (0..args.length()).map(|index| args.get(index)).collect();
  let result = inner.call(scope, args.this().into(), &list)?;
  let Some(signal) = signal else {
    return Some(result);
  };
  // The operating-system call is not interrupted. An abort while it runs
  // rejects when it ends.
  let promise = v8::Local::<v8::Promise>::try_from(result).ok()?;
  let then = crate::op::build(scope, |_| {
    v8::Function::builder(unless_aborted).data(signal.into())
  });
  Some(promise.then(scope, then)?.into())
}

/// The `signal` of `options`. An already aborted one throws its reason.
fn abort_signal<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  options: v8::Local<v8::Value>,
) -> Option<Option<v8::Local<'s, v8::Object>>> {
  let Ok(options) = v8::Local::<v8::Object>::try_from(options) else {
    return Some(None);
  };
  let key = v8::String::new(scope, "signal")?;
  let value = options.get(scope, key.into())?;
  if value.is_null_or_undefined() {
    return Some(None);
  }
  let signal = v8::Local::<v8::Object>::try_from(value).ok();
  let Some((signal, reason)) = signal.and_then(|signal| {
    Some((signal, crate::brand::signal_reason(scope, signal)?))
  }) else {
    crate::js::throw_type(scope, "The signal must be an AbortSignal.");
    return None;
  };
  if crate::brand::signal_aborted(scope, signal) {
    scope.throw_exception(reason);
    return None;
  }
  Some(Some(signal))
}

fn unless_aborted(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  if let Ok(signal) = v8::Local::<v8::Object>::try_from(args.data())
    && crate::brand::signal_aborted(scope, signal)
    && let Some(reason) = crate::brand::signal_reason(scope, signal)
  {
    scope.throw_exception(reason);
    return;
  }
  ret.set(args.get(0));
}

/// Gives `readDir` and `readDirSync` the iterables `Deno.readDir` returns.
const DIRECTORIES: &str = r#"(function (yuzuko) {
  "use strict";
  const list = yuzuko.readDir;
  const listSync = yuzuko.readDirSync;
  const reflectApply = Reflect.apply;
  const then = Promise.prototype.then;
  const values = Array.prototype.values;
  yuzuko.readDir = function readDir(path) {
    const entries = list(path);
    // A failure belongs to the iteration, so it is not unhandled before it.
    reflectApply(then, entries, [undefined, () => {}]);
    return {
      async *[Symbol.asyncIterator]() {
        const found = await entries;
        for (let index = 0; index < found.length; index++) {
          yield found[index];
        }
      },
    };
  };
  yuzuko.readDirSync = function readDirSync(path) {
    return reflectApply(values, listSync(path), []);
  };
})"#;

fn iterate_directories(
  scope: &mut v8::PinScope,
  yuzuko: v8::Local<v8::Object>,
) {
  let source = v8::String::new(scope, DIRECTORIES).unwrap();
  let install = v8::Script::compile(scope, source, None)
    .and_then(|script| script.run(scope))
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
    .expect("directory script");
  let receiver = v8::undefined(scope);
  install
    .call(scope, receiver.into(), &[yuzuko.into()])
    .expect("directory script");
}

use crate::js::define_function as define_fn;

fn present<T: ToV8>(
  scope: &mut v8::PinScope,
  ret: &mut v8::ReturnValue,
  result: Result<T, OpError>,
) {
  match result {
    Ok(value) => value.to_v8(scope, ret),
    Err(error) => OpException::throw(error, scope),
  }
}

macro_rules! callback {
  ($name:ident, $op:ident) => {
    fn $name(
      scope: &mut v8::PinScope,
      args: v8::FunctionCallbackArguments,
      mut ret: v8::ReturnValue,
    ) {
      let result = $op(scope, &args);
      present(scope, &mut ret, result);
    }
  };
}

fn read_path(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<std::path::PathBuf, OpError> {
  checked_read_path(scope, args, false)
}

fn read_entry_path(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<std::path::PathBuf, OpError> {
  checked_read_path(scope, args, true)
}

fn checked_read_path(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  entry: bool,
) -> Result<std::path::PathBuf, OpError> {
  let path = value::parse_path(scope, args.get(0));
  let path = ready(scope, path)?;
  let options = value::ignore_options(scope, args.get(1));
  ready(scope, options)?;
  // The job opens this absolute path. A later chdir cannot retarget it.
  let path = crate::permissions::anchor_path(&path)?;
  if entry {
    // `stat` and `lstat` name the directory entry. A final symlink's target
    // is not a separate read.
    crate::permissions::check_read_entry(&path)?;
  } else {
    crate::permissions::check_read(&path)?;
  }
  Ok(path)
}

fn anchored_path(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<std::path::PathBuf, OpError> {
  let path = value::parse_path(scope, args.get(0));
  let path = ready(scope, path)?;
  crate::permissions::anchor_path(&path)
}

fn path_pair(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, std::path::PathBuf), OpError> {
  let from = value::parse_path(scope, args.get(0));
  let from = ready(scope, from)?;
  let to = value::parse_path(scope, args.get(1));
  let to = ready(scope, to)?;
  Ok((from, to))
}

fn anchored_pair(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, std::path::PathBuf), OpError> {
  let (from, to) = path_pair(scope, args)?;
  Ok((
    crate::permissions::anchor_path(&from)?,
    crate::permissions::anchor_path(&to)?,
  ))
}

fn ready_open_flags(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<OpenFlags, OpError> {
  let flags = value::open_flags(scope, value);
  ready(scope, flags)
}

fn ready_copy(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  let bytes = value::copy_source(scope, value);
  ready(scope, bytes)
}

fn ready_write_flags(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<io::WriteFlags, OpError> {
  let flags = value::write_flags(scope, value);
  ready(scope, flags)
}

fn ready_text(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  let text = value::text_arg(scope, value);
  ready(scope, text)
}

fn ready_mkdir_flags(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<io::MkdirFlags, OpError> {
  let flags = value::mkdir_flags(scope, value);
  ready(scope, flags)
}

fn ready_remove_flags(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<io::RemoveFlags, OpError> {
  let flags = value::remove_flags(scope, value);
  ready(scope, flags)
}

fn ready_length(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u64, OpError> {
  let len = value::length_arg(scope, value);
  ready(scope, len)
}

fn ready_temp(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<io::TempSpec, OpError> {
  let spec = value::temp_spec(scope, value);
  ready(scope, spec)
}

fn permit_open(
  path: &std::path::Path,
  flags: OpenFlags,
) -> Result<(), OpError> {
  if flags.read {
    crate::permissions::check_read(path)?;
  }
  if flags.writes() {
    crate::permissions::check_write(path)?;
  }
  Ok(())
}

/// Fixes the directory the file is created in, then checks write access to it.
///
/// An omitted `dir` reads the temporary directory once. Creation uses the
/// directory that was checked, so a later change to `TMPDIR` does not move it.
fn permit_temp(spec: &mut io::TempSpec) -> Result<(), OpError> {
  let dir = spec.dir.take().unwrap_or_else(std::env::temp_dir);
  let dir = crate::permissions::anchor_path(&dir)?;
  crate::permissions::check_write(&dir)?;
  spec.dir = Some(dir);
  Ok(())
}

fn open_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, OpenFlags), OpError> {
  let path = anchored_path(scope, args)?;
  let flags = ready_open_flags(scope, args.get(1))?;
  permit_open(&path, flags)?;
  Ok((path, flags))
}

callback!(open, open_op);
fn open_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, flags) = open_args(scope, args)?;
  settle!(
    scope,
    move || io::open_file(&path, flags)
      .map_err(|error| error.during("open", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, file| {
        let object =
          unsafe { crate::op::wrap_instance(scope, FsFile::from_std(file)) };
        Ok(object.into())
      })
    }
  )
}

callback!(open_sync, open_sync_op);
fn open_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<New<FsFile>, OpError> {
  let (path, flags) = open_args(scope, args)?;
  let file = ready(
    scope,
    io::open_file(&path, flags).map_err(|error| error.during("open", &[&path])),
  )?;
  Ok(New(FsFile::from_std(file)))
}

fn create_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<std::path::PathBuf, OpError> {
  let path = anchored_path(scope, args)?;
  crate::permissions::check_read(&path)?;
  crate::permissions::check_write(&path)?;
  Ok(path)
}

callback!(create, create_op);
fn create_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = create_args(scope, args)?;
  let flags = OpenFlags::create_file();
  settle!(
    scope,
    move || io::open_file(&path, flags)
      .map_err(|error| error.during("open", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, file| {
        let object =
          unsafe { crate::op::wrap_instance(scope, FsFile::from_std(file)) };
        Ok(object.into())
      })
    }
  )
}

callback!(create_sync, create_sync_op);
fn create_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<New<FsFile>, OpError> {
  let path = create_args(scope, args)?;
  let file = ready(
    scope,
    io::open_file(&path, OpenFlags::create_file())
      .map_err(|error| error.during("open", &[&path])),
  )?;
  Ok(New(FsFile::from_std(file)))
}

fn file_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  path: &std::path::Path,
  file: &std::fs::File,
) -> Result<v8::Local<'s, v8::Object>, super::Error> {
  let factory =
    crate::user_file::file_object_factory().ok_or_else(super::Error::failed)?;
  factory(scope, path, file).map_err(super::Error::io)
}

callback!(file, file_op);
fn file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  settle!(
    scope,
    move || io::open_regular(&path)
      .map_err(|error| error.during("open", &[&path]))
      .map(|file| (path, file)),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, opened| {
        let (path, file): (std::path::PathBuf, std::fs::File) = opened;
        file_object(scope, &path, &file).map(Into::into)
      })
    }
  )
}

callback!(file_sync, file_sync_op);
fn file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  let file = ready(
    scope,
    io::open_regular(&path).map_err(|error| error.during("open", &[&path])),
  )?;
  let object = file_object(scope, &path, &file);
  let object: v8::Local<v8::Value> = ready(scope, object)?.into();
  Ok(Js(v8::Global::new(scope, object)))
}

callback!(read_file, read_file_op);
fn read_file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  settle!(
    scope,
    move || io::read_bytes(&path)
      .map_err(|error| error.during("readfile", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::bytes_value)
    }
  )
}

callback!(read_file_sync, read_file_sync_op);
fn read_file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Bytes, OpError> {
  let path = read_path(scope, args)?;
  ready(
    scope,
    io::read_bytes(&path)
      .map_err(|error| error.during("readfile", &[&path]))
      .map(Bytes),
  )
}

callback!(read_text_file, read_text_file_op);
fn read_text_file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  settle!(
    scope,
    move || io::read_text(&path)
      .map_err(|error| error.during("readfile", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, text: String| {
        value::string_value(scope, &text)
      })
    }
  )
}

callback!(read_text_file_sync, read_text_file_sync_op);
fn read_text_file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  let path = read_path(scope, args)?;
  ready(
    scope,
    io::read_text(&path).map_err(|error| error.during("readfile", &[&path])),
  )
}

fn write_file_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, Vec<u8>, io::WriteFlags), OpError> {
  let path = anchored_path(scope, args)?;
  let bytes = ready_copy(scope, args.get(1))?;
  let flags = ready_write_flags(scope, args.get(2))?;
  crate::permissions::check_write(&path)?;
  Ok((path, bytes, flags))
}

callback!(write_file, write_file_op);
fn write_file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, bytes, flags) = write_file_args(scope, args)?;
  settle!(
    scope,
    move || io::write_bytes(&path, &bytes, flags)
      .map_err(|error| error.during("writefile", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(write_file_sync, write_file_sync_op);
fn write_file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, bytes, flags) = write_file_args(scope, args)?;
  ready(
    scope,
    io::write_bytes(&path, &bytes, flags)
      .map_err(|error| error.during("writefile", &[&path])),
  )
}

fn write_text_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, String, io::WriteFlags), OpError> {
  let path = anchored_path(scope, args)?;
  let text = ready_text(scope, args.get(1))?;
  let flags = ready_write_flags(scope, args.get(2))?;
  crate::permissions::check_write(&path)?;
  Ok((path, text, flags))
}

callback!(write_text_file, write_text_file_op);
fn write_text_file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, text, flags) = write_text_args(scope, args)?;
  settle!(
    scope,
    move || io::write_text(&path, &text, flags)
      .map_err(|error| error.during("writefile", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(write_text_file_sync, write_text_file_sync_op);
fn write_text_file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, text, flags) = write_text_args(scope, args)?;
  ready(
    scope,
    io::write_text(&path, &text, flags)
      .map_err(|error| error.during("writefile", &[&path])),
  )
}

fn mkdir_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, io::MkdirFlags), OpError> {
  let path = anchored_path(scope, args)?;
  let flags = ready_mkdir_flags(scope, args.get(1))?;
  crate::permissions::check_write(&path)?;
  Ok((path, flags))
}

callback!(mkdir, mkdir_op);
fn mkdir_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, flags) = mkdir_args(scope, args)?;
  settle!(
    scope,
    move || io::mkdir_path(&path, flags)
      .map_err(|error| error.during("mkdir", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(mkdir_sync, mkdir_sync_op);
fn mkdir_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, flags) = mkdir_args(scope, args)?;
  ready(
    scope,
    io::mkdir_path(&path, flags)
      .map_err(|error| error.during("mkdir", &[&path])),
  )
}

fn remove_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, io::RemoveFlags), OpError> {
  let path = anchored_path(scope, args)?;
  let flags = ready_remove_flags(scope, args.get(1))?;
  permit_remove(&path, flags.recursive)?;
  Ok((path, flags))
}

callback!(remove, remove_op);
fn remove_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, flags) = remove_args(scope, args)?;
  settle!(
    scope,
    move || io::remove_path(&path, flags)
      .map_err(|error| error.during("remove", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(remove_sync, remove_sync_op);
fn remove_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, flags) = remove_args(scope, args)?;
  ready(
    scope,
    io::remove_path(&path, flags)
      .map_err(|error| error.during("remove", &[&path])),
  )
}

fn permit_remove(
  path: &std::path::Path,
  recursive: bool,
) -> Result<(), OpError> {
  if recursive {
    // A deny inside the tree blocks the delete. One entry does not look
    // inside, and neither check follows a final symlink.
    crate::permissions::check_write_tree(path)
  } else {
    crate::permissions::check_write_entry(path)
  }
}

fn rename_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, std::path::PathBuf), OpError> {
  let (from, to) = anchored_pair(scope, args)?;
  crate::permissions::check_read(&from)?;
  crate::permissions::check_write(&from)?;
  crate::permissions::check_read(&to)?;
  crate::permissions::check_write(&to)?;
  // Moving a directory moves its descendants. A deny inside the source
  // would stop covering them, and a write deny inside the destination
  // would gain them.
  crate::permissions::check_read_tree(&from)?;
  crate::permissions::check_write_tree(&from)?;
  crate::permissions::check_write_tree(&to)?;
  Ok((from, to))
}

callback!(rename, rename_op);
fn rename_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (from, to) = rename_args(scope, args)?;
  settle!(
    scope,
    move || io::rename_path(&from, &to)
      .map_err(|error| error.during("rename", &[&from, &to])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(rename_sync, rename_sync_op);
fn rename_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (from, to) = rename_args(scope, args)?;
  ready(
    scope,
    io::rename_path(&from, &to)
      .map_err(|error| error.during("rename", &[&from, &to])),
  )
}

callback!(stat, stat_op);
fn stat_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  stat_kind(scope, args, true)
}

callback!(lstat, lstat_op);
fn lstat_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  stat_kind(scope, args, false)
}

fn stat_kind(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  follow: bool,
) -> Result<Js, OpError> {
  let path = read_entry_path(scope, args)?;
  settle!(
    scope,
    move || io::stat_path(&path, follow).map_err(
      |error| error.during(if follow { "stat" } else { "lstat" }, &[&path])
    ),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, info| {
        value::info_value(scope, &info)
      })
    }
  )
}

callback!(stat_sync, stat_sync_op);
fn stat_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  stat_sync_kind(scope, args, true)
}

callback!(lstat_sync, lstat_sync_op);
fn lstat_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  stat_sync_kind(scope, args, false)
}

fn stat_sync_kind(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  follow: bool,
) -> Result<Js, OpError> {
  let path = read_entry_path(scope, args)?;
  let info = io::stat_path(&path, follow).map_err(|error| {
    error.during(if follow { "stat" } else { "lstat" }, &[&path])
  });
  let info = ready(scope, info)?;
  let value = value::info_value(scope, &info);
  let value = ready(scope, value)?;
  Ok(Js(v8::Global::new(scope, value)))
}

callback!(read_dir, read_dir_op);
fn read_dir_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  settle!(
    scope,
    move || io::read_directory(&path)
      .map_err(|error| error.during("readdir", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, entries: Vec<io::Entry>| {
        value::entries_value(scope, &entries)
      })
    }
  )
}

callback!(read_dir_sync, read_dir_sync_op);
fn read_dir_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  let entries = io::read_directory(&path)
    .map_err(|error| error.during("readdir", &[&path]));
  let entries = ready(scope, entries)?;
  let value = value::entries_value(scope, &entries);
  let value = ready(scope, value)?;
  Ok(Js(v8::Global::new(scope, value)))
}

fn copy_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, std::path::PathBuf), OpError> {
  let (from, to) = anchored_pair(scope, args)?;
  crate::permissions::check_read(&from)?;
  crate::permissions::check_write(&to)?;
  Ok((from, to))
}

callback!(copy_file, copy_file_op);
fn copy_file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (from, to) = copy_args(scope, args)?;
  settle!(
    scope,
    move || io::copy_path(&from, &to)
      .map_err(|error| error.during("copy", &[&from, &to])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(copy_file_sync, copy_file_sync_op);
fn copy_file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (from, to) = copy_args(scope, args)?;
  ready(
    scope,
    io::copy_path(&from, &to)
      .map_err(|error| error.during("copy", &[&from, &to])),
  )
}

callback!(real_path, real_path_op);
fn real_path_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_path(scope, args)?;
  settle!(
    scope,
    move || io::real_path(&path)
      .map_err(|error| error.during("realpath", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, path: String| {
        value::string_value(scope, &path)
      })
    }
  )
}

callback!(real_path_sync, real_path_sync_op);
fn real_path_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  let path = read_path(scope, args)?;
  ready(
    scope,
    io::real_path(&path).map_err(|error| error.during("realpath", &[&path])),
  )
}

fn truncate_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, u64), OpError> {
  let path = anchored_path(scope, args)?;
  let len = ready_length(scope, args.get(1))?;
  crate::permissions::check_write(&path)?;
  Ok((path, len))
}

callback!(truncate, truncate_op);
fn truncate_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, len) = truncate_args(scope, args)?;
  settle!(
    scope,
    move || io::truncate_path(&path, len)
      .map_err(|error| error.during("truncate", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(truncate_sync, truncate_sync_op);
fn truncate_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, len) = truncate_args(scope, args)?;
  ready(
    scope,
    io::truncate_path(&path, len)
      .map_err(|error| error.during("truncate", &[&path])),
  )
}

callback!(make_temp_dir, make_temp_dir_op);
fn make_temp_dir_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  temp_kind(scope, args, true)
}

callback!(make_temp_file, make_temp_file_op);
fn make_temp_file_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  temp_kind(scope, args, false)
}

fn temp_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<io::TempSpec, OpError> {
  let mut spec = ready_temp(scope, args.get(0))?;
  permit_temp(&mut spec)?;
  Ok(spec)
}

fn temp_kind(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  directory: bool,
) -> Result<Js, OpError> {
  let spec = temp_args(scope, args)?;
  settle!(
    scope,
    move || io::make_temp(directory, spec).map_err(
      |error| error.during(if directory { "tmpdir" } else { "tmpfile" }, &[])
    ),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, path: String| {
        value::string_value(scope, &path)
      })
    }
  )
}

callback!(make_temp_dir_sync, make_temp_dir_sync_op);
fn make_temp_dir_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  let spec = temp_args(scope, args)?;
  ready(
    scope,
    io::make_temp(true, spec).map_err(|error| error.during("tmpdir", &[])),
  )
}

callback!(make_temp_file_sync, make_temp_file_sync_op);
fn make_temp_file_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  let spec = temp_args(scope, args)?;
  ready(
    scope,
    io::make_temp(false, spec).map_err(|error| error.during("tmpfile", &[])),
  )
}

fn ready_mode(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u32, OpError> {
  let mode = value::mode_arg(scope, value);
  ready(scope, mode)
}

fn chown_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, Option<u32>, Option<u32>), OpError> {
  let path = anchored_path(scope, args)?;
  let uid = value::id_arg(
    scope,
    args.get(1),
    "The user id must be an integer or null.",
  );
  let uid = ready(scope, uid)?;
  let gid = value::id_arg(
    scope,
    args.get(2),
    "The group id must be an integer or null.",
  );
  let gid = ready(scope, gid)?;
  crate::permissions::check_write(&path)?;
  Ok((path, uid, gid))
}

fn symlink_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, std::path::PathBuf, io::LinkKind), OpError> {
  let (old, new) = path_pair(scope, args)?;
  let kind = value::link_kind(scope, args.get(2));
  let kind = ready(scope, kind)?;
  // The stored target stays the caller's string. The new path is absolute
  // so a later chdir cannot create the link somewhere else.
  let new = crate::permissions::anchor_path(&new)?;
  // A relative symbolic link is resolved from the new link's directory.
  // A Windows junction stores a target joined to the current directory. It
  // is joined once, here, so a later chdir cannot change the stored target
  // after the check. Unix ignores the type and creates a symbolic link.
  let junction = cfg!(windows) && matches!(kind, io::LinkKind::Junction);
  let old = if junction {
    crate::permissions::anchor_path(&old)?
  } else {
    old
  };
  crate::permissions::check_symlink_target(&old, &new, junction)?;
  crate::permissions::check_write(&new)?;
  Ok((old, new, kind))
}

fn utime_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, io::FileTime, io::FileTime), OpError> {
  let path = anchored_path(scope, args)?;
  let atime = value::time_arg(scope, args.get(1));
  let atime = ready(scope, atime)?;
  let mtime = value::time_arg(scope, args.get(2));
  let mtime = ready(scope, mtime)?;
  ready(scope, io::check_time(atime))?;
  ready(scope, io::check_time(mtime))?;
  crate::permissions::check_write(&path)?;
  Ok((path, atime, mtime))
}

fn chmod_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, u32), OpError> {
  let path = anchored_path(scope, args)?;
  let mode = ready_mode(scope, args.get(1))?;
  crate::permissions::check_write(&path)?;
  Ok((path, mode))
}

callback!(chmod, chmod_op);
fn chmod_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, mode) = chmod_args(scope, args)?;
  settle!(
    scope,
    move || io::chmod(&path, mode)
      .map_err(|error| error.during("chmod", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(chmod_sync, chmod_sync_op);
fn chmod_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, mode) = chmod_args(scope, args)?;
  ready(
    scope,
    io::chmod(&path, mode).map_err(|error| error.during("chmod", &[&path])),
  )
}

callback!(chown, chown_op);
fn chown_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, uid, gid) = chown_args(scope, args)?;
  settle!(
    scope,
    move || io::chown(&path, uid, gid)
      .map_err(|error| error.during("chown", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(chown_sync, chown_sync_op);
fn chown_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, uid, gid) = chown_args(scope, args)?;
  ready(
    scope,
    io::chown(&path, uid, gid).map_err(|error| error.during("chown", &[&path])),
  )
}

callback!(umask, umask_op);
fn umask_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<u32, OpError> {
  let value = args.get(0);
  let mask = if value.is_undefined() {
    None
  } else {
    Some(ready_mode(scope, value)?)
  };
  crate::permissions::check_write_all()?;
  ready(scope, io::umask(mask))
}

fn link_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(std::path::PathBuf, std::path::PathBuf), OpError> {
  let (old, new) = anchored_pair(scope, args)?;
  crate::permissions::check_read(&old)?;
  // The new name is the same inode. Writing it changes the old file.
  crate::permissions::check_write(&old)?;
  crate::permissions::check_write(&new)?;
  Ok((old, new))
}

callback!(link, link_op);
fn link_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (old, new) = link_args(scope, args)?;
  settle!(
    scope,
    move || io::link(&old, &new)
      .map_err(|error| error.during("link", &[&old, &new])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(link_sync, link_sync_op);
fn link_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (old, new) = link_args(scope, args)?;
  ready(
    scope,
    io::link(&old, &new).map_err(|error| error.during("link", &[&old, &new])),
  )
}

callback!(symlink, symlink_op);
fn symlink_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (old, new, kind) = symlink_args(scope, args)?;
  settle!(
    scope,
    move || io::symlink(&old, &new, kind)
      .map_err(|error| error.during("symlink", &[&old, &new])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(symlink_sync, symlink_sync_op);
fn symlink_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (old, new, kind) = symlink_args(scope, args)?;
  ready(
    scope,
    io::symlink(&old, &new, kind)
      .map_err(|error| error.during("symlink", &[&old, &new])),
  )
}

fn read_link_args(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<std::path::PathBuf, OpError> {
  let path = anchored_path(scope, args)?;
  crate::permissions::check_read(&path)?;
  Ok(path)
}

callback!(read_link, read_link_op);
fn read_link_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let path = read_link_args(scope, args)?;
  settle!(
    scope,
    move || io::read_link(&path)
      .map_err(|error| error.during("readlink", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, |scope, text: String| {
        value::string_value(scope, &text)
      })
    }
  )
}

callback!(read_link_sync, read_link_sync_op);
fn read_link_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  let path = read_link_args(scope, args)?;
  ready(
    scope,
    io::read_link(&path).map_err(|error| error.during("readlink", &[&path])),
  )
}

callback!(utime, utime_op);
fn utime_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let (path, atime, mtime) = utime_args(scope, args)?;
  settle!(
    scope,
    move || io::utime(&path, atime, mtime)
      .map_err(|error| error.during("utime", &[&path])),
    |scope, resolver, result| {
      complete(scope, resolver, result, value::undefined_value)
    }
  )
}

callback!(utime_sync, utime_sync_op);
fn utime_sync_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let (path, atime, mtime) = utime_args(scope, args)?;
  ready(
    scope,
    io::utime(&path, atime, mtime)
      .map_err(|error| error.during("utime", &[&path])),
  )
}

callback!(watch_fs, watch_fs_op);
fn watch_fs_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<New<FsWatcher>, OpError> {
  let paths = value::watch_paths(scope, args.get(0));
  let paths = ready(scope, paths)?;
  let mut paths = paths;
  for path in &mut paths {
    *path = crate::permissions::anchor_path(path)?;
    crate::permissions::check_read(path)?;
  }
  let recursive = value::watch_recursive(scope, args.get(1));
  let recursive = ready(scope, recursive)?;
  let watcher = ready(scope, super::watch::start(paths, recursive))?;
  Ok(New(watcher))
}

#[cfg(test)]
mod tests {
  use super::{io, permit_temp};

  #[test]
  fn an_omitted_temp_dir_is_fixed_when_checked() {
    let mut spec = io::TempSpec {
      dir: None,
      prefix: String::new(),
      suffix: String::new(),
    };
    permit_temp(&mut spec).unwrap();
    let dir = spec.dir.expect("the checked directory");
    assert!(dir.is_absolute());
    assert_eq!(dir, std::env::temp_dir());
  }
}
