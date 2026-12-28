//! Optional `Yuzuko` file system.
//!
//! The `fs` feature installs these names on the main realm and on a dedicated
//! worker. A synchronous call blocks that realm's thread. An asynchronous
//! call uses [`crate::event_loop::jobs`] and settles on the realm event loop.
//!
//! A packaged launch records the bundle root. JavaScript may read that tree
//! and cannot modify it. `yuzuko run` records no root.

mod entry;
mod error;
mod file;
mod io;
mod ops;
mod path;
mod value;
mod watch;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use error::FsError as Error;

static BUNDLE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Records the packaged application root. Later file operations in this
/// process refuse to modify that directory. The root is not cleared when a
/// realm exits, so a worker sees the same root as the main realm.
pub fn set_process_bundle_root(path: &Path) {
  let root =
    crate::canonicalize(path).unwrap_or_else(|_| path::lexical_absolute(path));
  *BUNDLE.lock().unwrap_or_else(|error| error.into_inner()) = Some(root);
}

pub(super) fn bundle_root() -> Option<PathBuf> {
  BUNDLE
    .lock()
    .unwrap_or_else(|error| error.into_inner())
    .clone()
}

/// Installs a bundle root for one test and restores the previous root.
#[cfg(test)]
pub(super) struct BundleRootGuard {
  previous: Option<PathBuf>,
}

#[cfg(test)]
pub(super) fn replace_bundle_root(path: Option<&Path>) -> BundleRootGuard {
  let previous = bundle_root();
  let next = path.map(|path| {
    crate::canonicalize(path).unwrap_or_else(|_| path::lexical_absolute(path))
  });
  *BUNDLE.lock().unwrap_or_else(|error| error.into_inner()) = next;
  BundleRootGuard { previous }
}

#[cfg(test)]
impl Drop for BundleRootGuard {
  fn drop(&mut self) {
    *BUNDLE.lock().unwrap_or_else(|error| error.into_inner()) =
      self.previous.take();
  }
}

pub(crate) fn open_demux_file(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<crate::demux_file::DemuxSource>, crate::op::OpError> {
  file::open_demux_file(scope, value)
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  publish_class(scope, "FsFile", file::FsFile::install);
  publish_class(scope, "FsWatcher", watch::FsWatcher::install);
  ops::define(scope);
  install_seek_mode(scope);
  install_dispose(scope);
  install_async_iterator(scope);
  // The stream script captures `Yuzuko.stdin`.
  install_stdio(scope);
  install_streams(scope);
}

pub(crate) fn clear() {
  watch::clear();
}

fn ready<T>(
  scope: &mut v8::PinScope,
  result: Result<T, Error>,
) -> Result<T, crate::op::OpError> {
  result.map_err(|error| error.into_op_error(scope))
}

fn complete<'scope, T>(
  scope: &mut v8::PinScope<'scope, '_>,
  resolver: v8::Local<'scope, v8::PromiseResolver>,
  result: Result<T, Error>,
  map: impl FnOnce(
    &mut v8::PinScope<'scope, '_>,
    T,
  ) -> Result<v8::Local<'scope, v8::Value>, Error>,
) {
  let value = match result {
    Ok(value) => map(scope, value),
    Err(error) => Err(error),
  };
  match value {
    Ok(value) => {
      let _ = resolver.resolve(scope, value);
    }
    Err(error) => {
      let exception = error.exception(scope);
      let _ = resolver.reject(scope, exception);
    }
  }
}

macro_rules! settle {
  ($scope:expr, $work:expr, $finish:expr) => {{
    match crate::op::try_resolver($scope).ok() {
      None => Err(crate::fs::error::FsError::failed().into_op_error($scope)),
      Some(__resolver) => {
        let __promise = __resolver.get_promise($scope);
        let __promise_value: ::v8::Local<::v8::Value> = __promise.into();
        let __promise_global = ::v8::Global::new($scope, __promise_value);
        let __resolver_global = ::v8::Global::new($scope, __resolver);
        crate::event_loop::jobs::spawn($work, move |scope, result| {
          let resolver = ::v8::Local::new(scope, &__resolver_global);
          let outcome = match result {
            Ok(value) => value,
            Err(()) => Err(crate::fs::error::FsError::failed()),
          };
          let finish = $finish;
          finish(scope, resolver, outcome);
        });
        Ok(crate::op::Js(__promise_global))
      }
    }
  }};
}
pub(super) use settle;

fn publish_class(
  scope: &mut v8::PinScope,
  name: &str,
  install: fn(&mut v8::PinScope),
) {
  install(scope);
  crate::js::relocate_constructor(scope, name);
}

fn install_seek_mode(scope: &mut v8::PinScope) {
  let object = v8::Object::new(scope);
  for (name, value) in [("Start", 0_i32), ("Current", 1), ("End", 2)] {
    let key = v8::String::new(scope, name).unwrap();
    let number = v8::Integer::new(scope, value);
    object.set(scope, key.into(), number.into());
  }
  let yuzuko = crate::namespace(scope, "Yuzuko");
  let key = v8::String::new(scope, "SeekMode").unwrap();
  yuzuko.set(scope, key.into(), object.into());
}

fn install_dispose(scope: &mut v8::PinScope) {
  let Some(proto) = class_prototype(scope, "FsFile") else {
    return;
  };
  if let Some(symbol) = global_symbol(scope, "dispose") {
    crate::js::define_function_key(
      scope,
      proto,
      "dispose",
      symbol.into(),
      0,
      file::dispose,
    );
  }
  if let Some(symbol) = global_symbol(scope, "asyncDispose") {
    crate::js::define_function_key(
      scope,
      proto,
      "asyncDispose",
      symbol.into(),
      0,
      file::async_dispose,
    );
  }
}

fn install_async_iterator(scope: &mut v8::PinScope) {
  let Some(proto) = class_prototype(scope, "FsWatcher") else {
    return;
  };
  if let Some(symbol) = global_symbol(scope, "asyncIterator") {
    crate::js::define_function_key(
      scope,
      proto,
      "asyncIterator",
      symbol.into(),
      0,
      watch::async_iterator,
    );
  }
}

enum StdSlot {
  In,
  Out,
  Err,
}

/// Duplicates a process standard stream onto `Yuzuko`.
///
/// `close` drops the duplicate. The process descriptor stays open. A failed
/// duplicate omits that property.
fn install_stdio(scope: &mut v8::PinScope) {
  let yuzuko = crate::namespace(scope, "Yuzuko");
  for (name, slot) in [
    ("stdin", StdSlot::In),
    ("stdout", StdSlot::Out),
    ("stderr", StdSlot::Err),
  ] {
    let Some(file) = duplicate_stdio(slot) else {
      continue;
    };
    // Safety: `FsFile::install` cached this realm's template earlier in
    // `install`.
    let object =
      unsafe { crate::op::wrap_instance(scope, file::FsFile::from_std(file)) };
    let Some(key) = v8::String::new(scope, name) else {
      continue;
    };
    yuzuko.set(scope, key.into(), object.into());
  }
}

#[cfg(unix)]
fn duplicate_stdio(slot: StdSlot) -> Option<std::fs::File> {
  use std::os::fd::FromRawFd;

  let fd = match slot {
    StdSlot::In => 0,
    StdSlot::Out => 1,
    StdSlot::Err => 2,
  };
  // Safety: `fd` is a process standard descriptor. `dup` returns a new
  // descriptor, or -1. `from_raw_fd` owns that new descriptor. `FD_CLOEXEC`
  // keeps a later spawn from inheriting it.
  unsafe {
    let duped = libc::dup(fd);
    if duped < 0 {
      return None;
    }
    libc::fcntl(duped, libc::F_SETFD, libc::FD_CLOEXEC);
    Some(std::fs::File::from_raw_fd(duped))
  }
}

#[cfg(windows)]
fn duplicate_stdio(slot: StdSlot) -> Option<std::fs::File> {
  use std::os::windows::io::{FromRawHandle, RawHandle};

  use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE,
  };
  use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
  };
  use windows_sys::Win32::System::Threading::GetCurrentProcess;

  let which = match slot {
    StdSlot::In => STD_INPUT_HANDLE,
    StdSlot::Out => STD_OUTPUT_HANDLE,
    StdSlot::Err => STD_ERROR_HANDLE,
  };
  // Safety: the standard handle belongs to this process. The duplicate is
  // not inheritable. `from_raw_handle` owns it.
  unsafe {
    let handle = GetStdHandle(which);
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
      return None;
    }
    let mut duped: HANDLE = std::ptr::null_mut();
    let ok = DuplicateHandle(
      GetCurrentProcess(),
      handle,
      GetCurrentProcess(),
      &mut duped,
      0,
      0,
      DUPLICATE_SAME_ACCESS,
    );
    if ok == 0 || duped.is_null() {
      return None;
    }
    Some(std::fs::File::from_raw_handle(duped as RawHandle))
  }
}

#[cfg(not(any(unix, windows)))]
fn duplicate_stdio(_slot: StdSlot) -> Option<std::fs::File> {
  None
}

fn install_streams(scope: &mut v8::PinScope) {
  let source = v8::String::new(scope, STREAMS).expect("file streams");
  let script = v8::Script::compile(scope, source, None).expect("file streams");
  let value = script.run(scope).expect("file streams");
  let function =
    v8::Local::<v8::Function>::try_from(value).expect("file streams");
  let check = crate::op::function(scope, is_fs_file);
  let global = scope.get_current_context().global(scope);
  function
    .call(scope, global.into(), &[check.into()])
    .expect("file streams");
}

fn is_fs_file(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  ret.set_bool(crate::brand::of::<file::FsFile>(scope, args.get(0)));
}

fn class_prototype<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
) -> Option<v8::Local<'s, v8::Object>> {
  let yuzuko = crate::namespace(scope, "Yuzuko");
  let key = v8::String::new(scope, name)?;
  let constructor = yuzuko.get(scope, key.into())?;
  let constructor = v8::Local::<v8::Object>::try_from(constructor).ok()?;
  let proto_key = v8::String::new(scope, "prototype")?;
  let proto = constructor.get(scope, proto_key.into())?;
  v8::Local::<v8::Object>::try_from(proto).ok()
}

fn global_symbol<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
) -> Option<v8::Local<'s, v8::Symbol>> {
  let global = scope.get_current_context().global(scope);
  let symbol_key = v8::String::new(scope, "Symbol")?;
  let symbol_obj = global.get(scope, symbol_key.into())?;
  let symbol_obj = v8::Local::<v8::Object>::try_from(symbol_obj).ok()?;
  let key = v8::String::new(scope, name)?;
  let value = symbol_obj.get(scope, key.into())?;
  if !value.is_symbol() {
    return None;
  }
  v8::Local::<v8::Symbol>::try_from(value).ok()
}

/// `readable` and `writable` stay in JavaScript so this crate does not depend
/// on the stream implementation. The script closes over `FsFile` and the
/// intrinsics those getters call later. The file brand check is the host
/// function passed in. It reads the private symbol, so
/// `Object.prototype.isPrototypeOf` and `Symbol.hasInstance` are not
/// consulted. A pull reads at most 16384 bytes.
const STREAMS: &str = r#"(function (isFsFile) {
  "use strict";
  const reflectApply = Reflect.apply;
  const isPrototypeOf = Object.prototype.isPrototypeOf;
  const objectCreate = Object.create;
  const TypeErrorCtor = TypeError;
  const Uint8ArrayCtor = Uint8Array;
  const uint8Prototype = Uint8ArrayCtor.prototype;
  const typedArrayPrototype = Object.getPrototypeOf(uint8Prototype);
  const typedBuffer = Object.getOwnPropertyDescriptor(typedArrayPrototype, "buffer").get;
  const typedByteOffset = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteOffset").get;
  const typedByteLength = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteLength").get;
  const dataViewPrototype = DataView.prototype;
  const dataViewBuffer = Object.getOwnPropertyDescriptor(dataViewPrototype, "buffer").get;
  const dataViewByteOffset = Object.getOwnPropertyDescriptor(dataViewPrototype, "byteOffset").get;
  const dataViewByteLength = Object.getOwnPropertyDescriptor(dataViewPrototype, "byteLength").get;
  const isView = ArrayBuffer.isView;
  const arrayBufferPrototype = ArrayBuffer.prototype;
  const SharedArrayBufferCtor = typeof SharedArrayBuffer === "function" ? SharedArrayBuffer : null;
  const sharedPrototype = SharedArrayBufferCtor === null ? null : SharedArrayBufferCtor.prototype;
  const ReadableStreamCtor = globalThis.ReadableStream;
  const WritableStreamCtor = globalThis.WritableStream;
  const hasController = typeof ReadableStreamDefaultController === "function";
  const enqueue = hasController ? ReadableStreamDefaultController.prototype.enqueue : null;
  const closeController = hasController ? ReadableStreamDefaultController.prototype.close : null;
  const weakGet = WeakMap.prototype.get;
  const weakSet = WeakMap.prototype.set;

  const FsFile = globalThis.Yuzuko.FsFile;
  const proto = FsFile.prototype;
  // Deno leaves standard input open when its stream ends.
  const stdin = globalThis.Yuzuko.stdin;
  const readFile = proto.read;
  const writeFile = proto.write;
  const closeFile = proto.close;
  const readableStreams = new WeakMap();
  const writableStreams = new WeakMap();

  function isInstance(prototype, value) {
    return reflectApply(isPrototypeOf, prototype, [value]);
  }

  function requireFile(value) {
    if (!isFsFile(value)) {
      throw new TypeErrorCtor("illegal invocation");
    }
    return value;
  }

  function viewBytes(chunk, bufferGet, offsetGet, lengthGet) {
    return new Uint8ArrayCtor(
      reflectApply(bufferGet, chunk, []),
      reflectApply(offsetGet, chunk, []),
      reflectApply(lengthGet, chunk, []),
    );
  }

  function bytesOf(chunk) {
    if (isInstance(uint8Prototype, chunk)) {
      return chunk;
    }
    if (isView(chunk)) {
      if (isInstance(dataViewPrototype, chunk)) {
        return viewBytes(chunk, dataViewBuffer, dataViewByteOffset, dataViewByteLength);
      }
      return viewBytes(chunk, typedBuffer, typedByteOffset, typedByteLength);
    }
    if (isInstance(arrayBufferPrototype, chunk)) {
      return new Uint8ArrayCtor(chunk);
    }
    if (sharedPrototype !== null && isInstance(sharedPrototype, chunk)) {
      return new Uint8ArrayCtor(chunk);
    }
    throw new TypeErrorCtor("Data must be a BufferSource.");
  }

  function bytesAt(view, start, end) {
    const buffer = reflectApply(typedBuffer, view, []);
    const offset = reflectApply(typedByteOffset, view, []);
    const length = reflectApply(typedByteLength, view, []);
    const to = end === undefined ? length : end;
    return new Uint8ArrayCtor(buffer, offset + start, to - start);
  }

  // A stream that is finished closes its file, which the caller or the
  // other stream of that file may have closed already.
  function release(file) {
    try {
      reflectApply(closeFile, file, []);
    } catch {}
  }

  function releaseRead(file) {
    if (file !== stdin) {
      release(file);
    }
  }

  function readableSource(pull, cancel) {
    const source = objectCreate(null);
    source.pull = pull;
    source.cancel = cancel;
    return source;
  }

  function writableSource(write, close, abort) {
    const source = objectCreate(null);
    source.write = write;
    source.close = close;
    source.abort = abort;
    return source;
  }

  Object.defineProperty(proto, "readable", {
    enumerable: true,
    configurable: true,
    get: function readable() {
      const self = requireFile(this);
      const existing = reflectApply(weakGet, readableStreams, [self]);
      if (existing) {
        return existing;
      }
      const stream = new ReadableStreamCtor(readableSource(async function pull(controller) {
        const buffer = new Uint8ArrayCtor(16384);
        let n;
        try {
          n = await reflectApply(readFile, self, [buffer]);
        } catch (error) {
          releaseRead(self);
          throw error;
        }
        if (n === null) {
          releaseRead(self);
          reflectApply(closeController, controller, []);
          return;
        }
        if (n === 0) {
          return;
        }
        reflectApply(enqueue, controller, [bytesAt(buffer, 0, n)]);
      }, function cancel() {
        releaseRead(self);
      }));
      reflectApply(weakSet, readableStreams, [self, stream]);
      return stream;
    },
  });

  Object.defineProperty(proto, "writable", {
    enumerable: true,
    configurable: true,
    get: function writable() {
      const self = requireFile(this);
      const existing = reflectApply(weakGet, writableStreams, [self]);
      if (existing) {
        return existing;
      }
      const stream = new WritableStreamCtor(writableSource(async function write(chunk) {
        try {
          const view = bytesOf(chunk);
          let offset = 0;
          const length = reflectApply(typedByteLength, view, []);
          while (offset < length) {
            const slice = offset === 0 ? view : bytesAt(view, offset);
            const wrote = await reflectApply(writeFile, self, [slice]);
            if (wrote === 0) {
              throw new TypeErrorCtor("The write wrote no bytes.");
            }
            offset += wrote;
          }
        } catch (error) {
          release(self);
          throw error;
        }
      }, function close() {
        release(self);
      }, function abort() {
        release(self);
      }));
      reflectApply(weakSet, writableStreams, [self, stream]);
      return stream;
    },
  });
})"#;
