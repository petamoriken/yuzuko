//! Optional `Yuzuko` foreign function interface, as `Deno.dlopen` and the
//! `Deno.Unsafe*` classes have it.
//!
//! The `ffi` feature installs these on the main realm and on a dedicated
//! worker. A library is loaded on the caller thread. Calls go through
//! libffi.

mod callback;
mod types;
mod unsafe_api;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use yuzuko_macros::op;

use crate::op::{Js, OpError, OpException, wrap_instance};
use types::{Held, Signature, Type, UNSUPPORTED, decode, encode, read_type};

const MAX_SYMBOLS: u32 = 256;
const MAX_PARAMS: u32 = 256;

const ARITY: &str = "Not enough arguments";
const PATH_TYPE: &str = "The path must be a string or a file URL.";
const PATH_EMPTY: &str = "The path must not be empty.";
const PATH_NUL: &str = "The path must not contain a null character.";
const SYMBOLS: &str = "The symbols must be an object.";
const SYMBOLS_READ: &str = "The symbols could not be read.";
const NAME_TYPE: &str = "The symbol name must be a string.";
const NAME_EMPTY: &str = "The symbol name must not be empty.";
const NAME_NUL: &str = "The symbol name must not contain a null character.";
const TOO_MANY: &str = "There are too many symbols.";
const DEFINITION: &str = "The symbol definition must be an object.";
const OPEN_FAIL: &str = "The library could not be opened.";
const CLOSED: &str = "The library is closed.";

static NEXT: AtomicU64 = AtomicU64::new(1);

thread_local! {
  /// What each foreign function calls, by the number it carries.
  static SYMBOLS_MAP: RefCell<HashMap<u64, Rc<Symbol>>> =
    RefCell::new(HashMap::new());
  static OPEN: RefCell<HashMap<u64, Vec<u64>>> = RefCell::new(HashMap::new());
}

/// A loaded library. It is unloaded when the last call into it is done.
struct Handle(usize);

impl Drop for Handle {
  fn drop(&mut self) {
    unload(self.0);
  }
}

struct Symbol {
  address: usize,
  signature: Signature,
  nonblocking: bool,
  library: Option<Arc<Handle>>,
}

enum Target {
  Function {
    signature: Signature,
    nonblocking: bool,
  },
  Static(Type),
}

struct Definition {
  /// The property of `symbols`.
  key: String,
  /// The name the loader looks up.
  name: String,
  optional: bool,
  target: Target,
}

#[derive(yuzuko_macros::Collected)]
pub struct Library {
  id: u64,
  alive: Cell<bool>,
  symbols: v8::TracedReference<v8::Object>,
}

impl Drop for Library {
  fn drop(&mut self) {
    if self.alive.replace(false) {
      release(self.id);
    }
  }
}

#[op(name = "Library")]
impl Library {
  #[getter]
  fn symbols(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let local = crate::op::traced_local(scope, &self.symbols)
      .ok_or_else(|| plain_error(scope, CLOSED))?;
    Ok(Js::new(scope, local))
  }

  fn close(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if !self.alive.replace(false) {
      return Err(plain_error(scope, CLOSED));
    }
    release(self.id);
    Ok(())
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  Library::install(scope);
  move_constructor(scope, "Library");
  let yuzuko = crate::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "dlopen", 2, dlopen_callback);
  unsafe_api::install(scope, yuzuko);
}

pub(crate) fn clear() {
  callback::clear();
  SYMBOLS_MAP.with_borrow_mut(HashMap::clear);
  OPEN.with_borrow_mut(HashMap::clear);
}

fn dlopen_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match dlopen_op(scope, &args) {
    Ok(object) => ret.set(object.into()),
    Err(error) => OpException::throw(error, scope),
  }
}

fn read_path(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  if !crate::js::is_url(scope, value) {
    return crate::js::require_string_primitive(scope, value, PATH_TYPE);
  }
  v8::Local::<v8::Object>::try_from(value)
    .ok()
    .and_then(|object| crate::js::url_href(scope, object))
    .and_then(|href| url::Url::parse(&href).ok())
    .filter(|url| url.scheme() == "file")
    .and_then(|url| url.to_file_path().ok())
    .and_then(|path| path.into_os_string().into_string().ok())
    .ok_or_else(|| OpError::type_(PATH_TYPE))
}

fn dlopen_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if args.length() < 2 {
    return Err(OpError::type_(ARITY));
  }
  let path = read_path(scope, args.get(0))?;
  if path.is_empty() {
    return Err(OpError::type_(PATH_EMPTY));
  }
  if path.contains('\0') {
    return Err(OpError::type_(PATH_NUL));
  }
  let definitions = read_symbols(scope, args.get(1))?;
  // Anchor once. The check and the loader see the same path, so another
  // worker's `chdir` between them cannot retarget a relative path.
  let load = library_load(&path)?;
  crate::permissions::check_ffi(&load.path)?;
  let handle =
    open_library(&load)?.ok_or_else(|| plain_error(scope, OPEN_FAIL))?;
  let library = Arc::new(Handle(handle));
  // Every symbol is found before any is made, so a failure leaves nothing.
  let mut addresses = Vec::with_capacity(definitions.len());
  for definition in &definitions {
    let address = lookup(library.0, &definition.name);
    if address.is_none() && !definition.optional {
      return Err(plain_error(scope, OPEN_FAIL));
    }
    addresses.push(address);
  }
  let symbols = v8::Object::new(scope);
  let mut ids = Vec::new();
  for (definition, address) in definitions.into_iter().zip(addresses) {
    let value: v8::Local<v8::Value> = match (address, definition.target) {
      (None, _) => v8::null(scope).into(),
      (Some(address), Target::Static(kind)) => {
        read_static(scope, &kind, address)?
      }
      (
        Some(address),
        Target::Function {
          signature,
          nonblocking,
        },
      ) => {
        let (id, function) = make_function(
          scope,
          &definition.key,
          Symbol {
            address,
            signature,
            nonblocking,
            library: Some(Arc::clone(&library)),
          },
        )?;
        ids.push(id);
        function.into()
      }
    };
    let Some(key) = v8::String::new(scope, &definition.key) else {
      return Err(plain_error(scope, OPEN_FAIL));
    };
    if symbols.create_data_property(scope, key.into(), value) != Some(true) {
      return Err(plain_error(scope, OPEN_FAIL));
    }
  }
  let id = next_id();
  OPEN.with_borrow_mut(|open| open.insert(id, ids));
  let symbols = v8::TracedReference::new(scope, symbols);
  // Safety: `Library::install` cached this realm's `Library` template.
  let object = unsafe {
    wrap_instance(
      scope,
      Library {
        id,
        alive: Cell::new(true),
        symbols,
      },
    )
  };
  Ok(object)
}

/// The value at a data symbol. A `"buffer"` is the address of the symbol.
fn read_static<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  kind: &Type,
  address: usize,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  if *kind == Type::Buffer {
    return types::pointer_value(scope, address);
  }
  let mut words = vec![0u64; kind.words()];
  // Safety: the caller of `dlopen` declared the type of this symbol.
  unsafe {
    std::ptr::copy_nonoverlapping(
      address as *const u8,
      words.as_mut_ptr().cast::<u8>(),
      kind.layout().0,
    );
  }
  decode(scope, kind, &words)
}

/// A host function that calls `symbol` while its number is registered.
fn make_function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  symbol: Symbol,
) -> Result<(u64, v8::Local<'s, v8::Function>), OpError> {
  let id = next_id();
  let bits = usize::try_from(id).map_err(|_| plain_error(scope, OPEN_FAIL))?;
  let data = v8::External::new(scope, bits as *mut c_void);
  let length = i32::try_from(symbol.signature.params.len()).unwrap_or(0);
  let Ok(function) = crate::op::try_build(
    scope,
    v8::Function::builder(symbol_callback)
      .data(data.into())
      .length(length)
      .constructor_behavior(v8::ConstructorBehavior::Throw),
  ) else {
    return Err(plain_error(scope, OPEN_FAIL));
  };
  let Some(name) = v8::String::new(scope, name) else {
    return Err(plain_error(scope, OPEN_FAIL));
  };
  function.set_name(name);
  SYMBOLS_MAP.with_borrow_mut(|symbols| symbols.insert(id, Rc::new(symbol)));
  Ok((id, function))
}

fn forget_function(id: u64) {
  // The entry is dropped after the map is released: unloading a library
  // runs its destructors.
  let symbol = SYMBOLS_MAP.with_borrow_mut(|symbols| symbols.remove(&id));
  drop(symbol);
}

fn release(id: u64) {
  let ids = OPEN.with_borrow_mut(|open| open.remove(&id));
  for id in ids.into_iter().flatten() {
    forget_function(id);
  }
}

fn symbol_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match symbol_op(scope, &args) {
    Ok(value) => ret.set(value),
    Err(error) => OpException::throw(error, scope),
  }
}

fn symbol_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let id = v8::Local::<v8::External>::try_from(args.data())
    .map(|external| external.value() as usize as u64)
    .map_err(|_| OpError::type_("illegal invocation"))?;
  // The clone keeps the library loaded until this call is done, even when a
  // callback closes it.
  let symbol = SYMBOLS_MAP
    .with_borrow(|symbols| symbols.get(&id).cloned())
    .ok_or_else(|| plain_error(scope, CLOSED))?;
  let params = &symbol.signature.params;
  if usize::try_from(args.length()).unwrap_or(0) < params.len() {
    return Err(OpError::type_(ARITY));
  }
  let mut held = Held::default();
  let mut values = Vec::with_capacity(params.len());
  for (index, kind) in (0i32..).zip(params) {
    values.push(encode(scope, kind, args.get(index), &mut held)?);
  }
  if symbol.nonblocking {
    return call_later(scope, &symbol, values, held);
  }
  let (words, thrown) = callback::enter(scope, || {
    // Safety: the caller of `dlopen` declared the signature.
    unsafe { types::invoke(symbol.address, &symbol.signature, &mut values) }
  });
  if let Some(thrown) = thrown {
    let thrown = v8::Local::new(scope, &thrown);
    return Err(OpError::thrown(scope, thrown));
  }
  // A result may point into an argument, such as a string C returns.
  let result = decode(scope, &symbol.signature.result, &words);
  drop(held);
  result
}

/// A `nonblocking` call runs on the host pool and settles a promise.
fn call_later<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  symbol: &Symbol,
  mut values: Vec<Vec<u64>>,
  held: Held,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let address = symbol.address;
  let signature = symbol.signature.clone();
  let result = signature.result.clone();
  let library = symbol.library.clone();
  // The arguments are not freed if the realm ends while C may still read
  // them.
  let held = ManuallyDrop::new(held);
  let promise = crate::event_loop::jobs::offload(
    scope,
    move || {
      let _library = library;
      // Safety: the caller of `dlopen` declared the signature.
      unsafe { types::invoke(address, &signature, &mut values) }
    },
    move |scope, resolver, words| {
      v8::tc_scope!(let tc, scope);
      let value = match words {
        Ok(words) => decode(tc, &result, &words),
        Err(()) => Err(OpError::type_("The foreign call failed.")),
      };
      drop(ManuallyDrop::into_inner(held));
      match value {
        Ok(value) => {
          let _ = resolver.resolve(tc, value);
        }
        Err(error) => {
          error.throw(tc);
          if let Some(thrown) = tc.exception() {
            tc.reset();
            let _ = resolver.reject(tc, thrown);
          }
        }
      }
    },
  )?;
  Ok(v8::Local::new(scope, &promise.0))
}

fn read_symbols(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<Definition>, OpError> {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(SYMBOLS));
  };
  let names = own_names(scope, object)?;
  let mut definitions = Vec::with_capacity(names.len());
  for key in names {
    if key.is_empty() {
      return Err(OpError::type_(NAME_EMPTY));
    }
    if key.contains('\0') {
      return Err(OpError::type_(NAME_NUL));
    }
    let Some(field) = read_field(scope, object, &key)? else {
      return Err(OpError::type_(SYMBOLS_READ));
    };
    definitions.push(read_definition(scope, key, field)?);
  }
  Ok(definitions)
}

fn own_names(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<String>, OpError> {
  let names = crate::js::own_enumerable_names(scope, object, SYMBOLS_READ)?;
  let length = names.length();
  if length > MAX_SYMBOLS {
    return Err(OpError::type_(TOO_MANY));
  }
  let mut keys = Vec::with_capacity(length as usize);
  for index in 0..length {
    let value = crate::js::array_element(scope, names, index, SYMBOLS_READ)?;
    keys.push(crate::js::require_string_primitive(
      scope, value, NAME_TYPE,
    )?);
  }
  Ok(keys)
}

/// A member of a definition, or `None` when it is absent.
fn member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  let value = read_field(scope, object, name)?
    .ok_or_else(|| OpError::type_(SYMBOLS_READ))?;
  Ok((!value.is_null_or_undefined()).then_some(value))
}

fn definition_object<'s>(
  value: v8::Local<'s, v8::Value>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if value.is_array() {
    return Err(OpError::type_(DEFINITION));
  }
  v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(DEFINITION))
}

fn read_definition(
  scope: &mut v8::PinScope,
  key: String,
  value: v8::Local<v8::Value>,
) -> Result<Definition, OpError> {
  let object = definition_object(value)?;
  let name = match member(scope, object, "name")? {
    Some(name) => crate::js::require_string_primitive(scope, name, NAME_TYPE)?,
    None => key.clone(),
  };
  if name.contains('\0') {
    return Err(OpError::type_(NAME_NUL));
  }
  let optional =
    member(scope, object, "optional")?.is_some_and(|value| value.is_true());
  let target = match member(scope, object, "type")? {
    Some(kind) => {
      let kind = read_type(scope, kind)?;
      if kind == Type::Void {
        return Err(OpError::type_(UNSUPPORTED));
      }
      Target::Static(kind)
    }
    None => Target::Function {
      signature: read_signature(scope, object)?,
      nonblocking: member(scope, object, "nonblocking")?
        .is_some_and(|value| value.is_true()),
    },
  };
  Ok(Definition {
    key,
    name,
    optional,
    target,
  })
}

/// The `parameters` and `result` of a definition.
fn read_signature(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Signature, OpError> {
  let mut params = Vec::new();
  if let Some(field) = member(scope, object, "parameters")? {
    let Ok(array) = v8::Local::<v8::Array>::try_from(field) else {
      return Err(OpError::type_(UNSUPPORTED));
    };
    let length = array.length();
    if length > MAX_PARAMS {
      return Err(OpError::type_(UNSUPPORTED));
    }
    for index in 0..length {
      let value = crate::js::array_element(scope, array, index, SYMBOLS_READ)?;
      let kind = read_type(scope, value)?;
      if kind == Type::Void {
        return Err(OpError::type_(UNSUPPORTED));
      }
      params.push(kind);
    }
  }
  let result = match member(scope, object, "result")? {
    Some(result) => read_type(scope, result)?,
    None => Type::Void,
  };
  Ok(Signature { params, result })
}

fn next_id() -> u64 {
  loop {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if id != 0 {
      return id;
    }
  }
}

fn read_field<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  crate::js::read_field(scope, object, name, SYMBOLS_READ)
}

use crate::js::define_function as define_fn;
use crate::js::relocate_constructor as move_constructor;
use crate::js::thrown_error as plain_error;

/// The path Unix checks and loads.
///
/// A relative path such as `sub/x.so` is joined to the current directory
/// once, before the permission check, so another worker's `chdir` cannot
/// retarget it. A bare name stays the caller's string and is searched by the
/// loader, which requires `ffi` granted as a whole.
#[cfg(not(windows))]
struct LibraryLoad {
  path: std::path::PathBuf,
}

#[cfg(not(windows))]
fn library_load(path: &str) -> Result<LibraryLoad, OpError> {
  if !path.contains('/') && !path.contains('\\') {
    return Ok(LibraryLoad {
      path: std::path::PathBuf::from(path),
    });
  }
  Ok(LibraryLoad {
    path: crate::permissions::anchor_path(std::path::Path::new(path))?,
  })
}

#[cfg(unix)]
fn open_library(load: &LibraryLoad) -> Result<Option<usize>, OpError> {
  use std::os::unix::ffi::OsStrExt;

  let Ok(path) = CString::new(load.path.as_os_str().as_bytes()) else {
    return Ok(None);
  };
  let handle =
    unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
  if handle.is_null() {
    Ok(None)
  } else {
    Ok(Some(handle as usize))
  }
}

#[cfg(unix)]
fn lookup(handle: usize, name: &str) -> Option<usize> {
  if handle == 0 {
    return None;
  }
  let name = CString::new(name).ok()?;
  let symbol = unsafe { libc::dlsym(handle as *mut c_void, name.as_ptr()) };
  if symbol.is_null() {
    None
  } else {
    Some(symbol as usize)
  }
}

#[cfg(unix)]
fn unload(handle: usize) {
  if handle == 0 {
    return;
  }
  unsafe {
    libc::dlclose(handle as *mut c_void);
  }
}

#[cfg(windows)]
fn open_library(load: &LibraryLoad) -> Result<Option<usize>, OpError> {
  use std::os::windows::ffi::OsStrExt;

  use windows_sys::Win32::System::LibraryLoader::{
    LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW, LoadLibraryW,
  };
  let mut wide: Vec<u16> = load.path.as_os_str().encode_wide().collect();
  wide.push(0);
  // SAFETY: `wide` is a NUL-terminated path. `LOAD_WITH_ALTERED_SEARCH_PATH`
  // is passed only with an absolute path. The reserved file handle is null.
  let handle = unsafe {
    if load.altered {
      LoadLibraryExW(
        wide.as_ptr(),
        std::ptr::null_mut(),
        LOAD_WITH_ALTERED_SEARCH_PATH,
      )
    } else {
      LoadLibraryW(wide.as_ptr())
    }
  };
  if handle.is_null() {
    Ok(None)
  } else {
    Ok(Some(handle as usize))
  }
}

/// The path Windows checks and loads, and whether the default DLL search is
/// disabled.
///
/// A relative path such as `sub\x.dll` would otherwise match
/// `System32\sub\x.dll`. It is anchored once, before the permission check,
/// so the loader opens the path that check named. A bare name still uses the loader search, which requires `ffi`
/// granted as a whole.
#[cfg(windows)]
struct LibraryLoad {
  path: std::path::PathBuf,
  altered: bool,
}

#[cfg(windows)]
fn library_load(path: &str) -> Result<LibraryLoad, OpError> {
  if !path.contains('/') && !path.contains('\\') {
    return Ok(LibraryLoad {
      path: std::path::PathBuf::from(path),
      altered: false,
    });
  }
  Ok(LibraryLoad {
    path: crate::permissions::anchor_path(std::path::Path::new(path))?,
    altered: true,
  })
}

#[cfg(windows)]
fn lookup(handle: usize, name: &str) -> Option<usize> {
  use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
  if handle == 0 {
    return None;
  }
  let name = CString::new(name).ok()?;
  let symbol = unsafe {
    GetProcAddress(handle as *mut c_void, name.as_ptr().cast::<u8>())
  }?;
  let pointer = symbol as *const () as usize;
  if pointer == 0 { None } else { Some(pointer) }
}

#[cfg(windows)]
fn unload(handle: usize) {
  use windows_sys::Win32::Foundation::FreeLibrary;
  if handle == 0 {
    return;
  }
  unsafe {
    let _ = FreeLibrary(handle as *mut c_void);
  }
}

#[cfg(not(any(unix, windows)))]
fn open_library(_load: &LibraryLoad) -> Result<Option<usize>, OpError> {
  Ok(None)
}

#[cfg(not(any(unix, windows)))]
fn lookup(_handle: usize, _name: &str) -> Option<usize> {
  None
}

#[cfg(not(any(unix, windows)))]
fn unload(_handle: usize) {}

#[cfg(all(test, unix))]
mod tests {
  use super::library_load;

  #[test]
  fn a_relative_library_path_is_absolute() {
    let current = std::env::current_dir().unwrap();
    let relative = library_load("sub/x.so").unwrap().path;
    assert!(relative.is_absolute());
    assert_eq!(relative, current.join("sub/x.so"));

    let bare = library_load("x.so").unwrap().path;
    assert_eq!(bare, std::path::PathBuf::from("x.so"));

    let absolute = current.join("sub/x.so");
    let loaded = library_load(absolute.to_str().unwrap()).unwrap().path;
    assert_eq!(loaded, absolute);
  }
}

#[cfg(all(test, windows))]
mod tests {
  use super::library_load;

  #[test]
  fn a_relative_library_path_is_absolute() {
    let current = std::env::current_dir().unwrap();
    let relative = library_load(r"sub\x.dll").unwrap();
    assert!(relative.altered);
    assert!(relative.path.is_absolute());
    assert_eq!(relative.path, current.join(r"sub\x.dll"));

    let slashed = library_load("sub/x.dll").unwrap();
    assert!(slashed.altered);
    assert_eq!(slashed.path, current.join("sub/x.dll"));

    let bare = library_load("x.dll").unwrap();
    assert!(!bare.altered);
    assert_eq!(bare.path, std::path::Path::new("x.dll"));

    let absolute = current.join(r"sub\x.dll");
    let loaded = library_load(absolute.to_str().unwrap()).unwrap();
    assert!(loaded.altered);
    assert_eq!(loaded.path, absolute);

    let prefix: String = current.to_string_lossy().chars().take(2).collect();
    if prefix.ends_with(':') {
      let drive_relative = format!("{prefix}sub\\x.dll");
      let loaded = library_load(&drive_relative).unwrap();
      assert!(loaded.altered);
      assert_eq!(loaded.path, current.join(r"sub\x.dll"));
    }
  }
}
