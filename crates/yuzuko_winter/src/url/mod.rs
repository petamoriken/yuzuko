//! `URL`, `URLSearchParams`, and `URLPattern`. Parsing is the `url` crate.
//! A URL and its `searchParams` share one `Rc<RefCell<url::Url>>`.

pub(crate) mod pattern;

use std::cell::{Cell, Ref, RefCell};
use std::rc::Rc;

use yuzuko_core::SequenceIterator;
use yuzuko_core::op::{
  Js, New, OpError, OpException, host_ref, traced, traced_local, wrap_instance,
};
use yuzuko_macros::op;

use crate::util::iterator_result;

pub struct Url {
  shared: Rc<RefCell<url::Url>>,
  params: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

unsafe impl v8::cppgc::GarbageCollected for Url {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    if let Ok(params) = self.params.try_borrow()
      && let Some(params) = params.as_ref()
    {
      visitor.trace(params);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"URL"
  }
}

impl Url {
  fn from_parsed(parsed: url::Url) -> Self {
    Self {
      shared: Rc::new(RefCell::new(parsed)),
      params: RefCell::new(None),
    }
  }

  fn href(&self) -> String {
    self.shared.borrow().as_str().to_string()
  }
}

#[op(
  name = "URL",
  inspect = [
    "href",
    "origin",
    "protocol",
    "username",
    "password",
    "host",
    "hostname",
    "port",
    "pathname",
    "hash",
    "search",
  ]
)]
impl Url {
  #[constructor]
  fn new(input: String, base: Option<String>) -> Result<Url, OpError> {
    let parsed = parse_url(&input, base.as_deref()).map_err(OpError::type_)?;
    Ok(Url::from_parsed(parsed))
  }

  #[static_method]
  #[rename("canParse")]
  fn can_parse(input: String, base: Option<String>) -> bool {
    parse_url(&input, base.as_deref()).is_ok()
  }

  #[static_method]
  #[rename("createObjectURL")]
  fn create_object_url(
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Value>,
  ) -> Result<String, OpError> {
    crate::blob::create_object_url(scope, object)
  }

  #[static_method]
  #[rename("revokeObjectURL")]
  fn revoke_object_url(url: String) {
    crate::blob::revoke_object_url(&url);
  }

  #[static_method]
  fn parse(input: String, base: Option<String>) -> Option<New<Url>> {
    parse_url(&input, base.as_deref())
      .ok()
      .map(Url::from_parsed)
      .map(New)
  }

  #[getter]
  fn href(&self) -> String {
    self.href()
  }

  #[setter]
  fn href(&self, value: String) -> Result<(), OpError> {
    let parsed =
      parse_url(&value, None).map_err(|_| OpError::type_("Invalid URL"))?;
    *self.shared.borrow_mut() = parsed;
    Ok(())
  }

  #[getter]
  fn origin(&self) -> String {
    url::quirks::origin(&self.shared.borrow()).to_string()
  }

  #[getter]
  fn protocol(&self) -> String {
    url::quirks::protocol(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn protocol(&self, value: String) {
    let _ = url::quirks::set_protocol(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn username(&self) -> String {
    url::quirks::username(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn username(&self, value: String) {
    let _ = url::quirks::set_username(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn password(&self) -> String {
    url::quirks::password(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn password(&self, value: String) {
    let _ = url::quirks::set_password(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn host(&self) -> String {
    url::quirks::host(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn host(&self, value: String) {
    let _ = url::quirks::set_host(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn hostname(&self) -> String {
    url::quirks::hostname(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn hostname(&self, value: String) {
    let _ = url::quirks::set_hostname(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn port(&self) -> String {
    url::quirks::port(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn port(&self, value: String) {
    apply_port(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn pathname(&self) -> String {
    url::quirks::pathname(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn pathname(&self, value: String) {
    let mut url = self.shared.borrow_mut();
    // `quirks` leaves the path of a non-special URL with a host when the value
    // is empty, which the standard erases. An empty host is still an authority.
    let special = matches!(
      url.scheme(),
      "ftp" | "file" | "http" | "https" | "ws" | "wss"
    );
    if value.is_empty() && !special && url.has_authority() {
      url.set_path("");
      return;
    }
    url::quirks::set_pathname(&mut url, &value);
  }

  #[getter]
  fn search(&self) -> String {
    url::quirks::search(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn search(&self, value: String) {
    url::quirks::set_search(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn hash(&self) -> String {
    url::quirks::hash(&self.shared.borrow()).to_string()
  }

  #[setter]
  fn hash(&self, value: String) {
    url::quirks::set_hash(&mut self.shared.borrow_mut(), &value);
  }

  #[getter]
  fn search_params(&self, scope: &mut v8::PinScope) -> Js {
    if let Some(existing) = self
      .params
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
    {
      return Js::new(scope, existing);
    }
    let params = UrlSearchParams {
      pairs: RefCell::new(Vec::new()),
      parsed: RefCell::new(None),
      shared: Some(Rc::clone(&self.shared)),
    };
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, params) };
    *self.params.borrow_mut() = Some(traced(scope, object));
    Js::new(scope, object)
  }

  #[rename("toString")]
  fn stringify(&self) -> String {
    self.href()
  }

  #[rename("toJSON")]
  fn to_json(&self) -> String {
    self.href()
  }
}

pub struct UrlSearchParams {
  pairs: RefCell<Vec<(String, String)>>,
  /// The query `pairs` was parsed from, when `shared` is present.
  parsed: RefCell<Option<String>>,
  shared: Option<Rc<RefCell<url::Url>>>,
}

unsafe impl v8::cppgc::GarbageCollected for UrlSearchParams {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"URLSearchParams"
  }
}

#[op(name = "URLSearchParams")]
impl UrlSearchParams {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<UrlSearchParams, OpError> {
    if args.length() == 0 || args.get(0).is_undefined() {
      return Ok(UrlSearchParams::empty());
    }
    let init = args.get(0);
    // Primitives, including null, use the string parser. Objects use the
    // Web IDL union: iterable, then record.
    if !init.is_object() {
      let text = yuzuko_core::to_string(scope, init)?;
      return Ok(UrlSearchParams::from_pairs(parse_pairs(query_text(&text))));
    }
    let object = v8::Local::<v8::Object>::try_from(init)
      .map_err(|_| OpError::type_("URLSearchParams init is not an object"))?;
    if let Some(method) = yuzuko_core::iterator_method(scope, object)? {
      return Ok(UrlSearchParams::from_pairs(read_sequence(
        scope, object, method,
      )?));
    }
    Ok(UrlSearchParams::from_pairs(read_record(scope, object)?))
  }

  #[getter]
  fn size(&self) -> i32 {
    self.pairs().len() as i32
  }

  fn append(&self, name: String, value: String) {
    self.mutate(|pairs| pairs.push((name, value)));
  }

  fn delete(&self, name: String, value: Option<String>) {
    self.mutate(|pairs| {
      pairs.retain(|(key, item)| {
        key != &name || value.as_ref().is_some_and(|value| item != value)
      });
    });
  }

  fn get(&self, name: String) -> Option<String> {
    self
      .pairs()
      .iter()
      .find(|(key, _)| key == &name)
      .map(|(_, value)| value.clone())
  }

  #[rename("getAll")]
  fn get_all(&self, name: String) -> Vec<String> {
    self
      .pairs()
      .iter()
      .filter(|(key, _)| key == &name)
      .map(|(_, value)| value.clone())
      .collect()
  }

  fn has(&self, name: String, value: Option<String>) -> bool {
    self.pairs().iter().any(|(key, item)| {
      key == &name && value.as_ref().is_none_or(|value| item == value)
    })
  }

  fn set(&self, name: String, value: String) {
    self.mutate(|pairs| {
      let mut seen = false;
      pairs.retain(|(key, _)| {
        if key != &name {
          return true;
        }
        if seen {
          return false;
        }
        seen = true;
        true
      });
      if let Some((_, item)) = pairs.iter_mut().find(|(key, _)| key == &name) {
        *item = value;
      } else {
        pairs.push((name, value));
      }
    });
  }

  fn sort(&self) {
    // URLSearchParams sorts by UTF-16 code units, not Unicode scalars.
    self.mutate(|pairs| {
      pairs.sort_by(|left, right| {
        left.0.encode_utf16().cmp(right.0.encode_utf16())
      });
    });
  }

  fn for_each(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
    callback: v8::Local<v8::Value>,
    this_arg: Option<v8::Local<v8::Value>>,
  ) {
    let Ok(callback) = v8::Local::<v8::Function>::try_from(callback) else {
      OpException::throw(
        OpError::type_("URLSearchParams.forEach requires a function"),
        scope,
      );
      return;
    };
    let receiver = this_arg.unwrap_or_else(|| v8::undefined(scope).into());
    // The list is live, and the callback may mutate it, so read one pair at a
    // time without holding the borrow.
    for index in 0.. {
      let Some((name, value)) = self.pairs().get(index).cloned() else {
        return;
      };
      let Some(name) = v8::String::new(scope, &name) else {
        return;
      };
      let Some(value) = v8::String::new(scope, &value) else {
        return;
      };
      if callback
        .call(scope, receiver, &[value.into(), name.into(), object.into()])
        .is_none()
      {
        return;
      }
    }
  }

  fn entries(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) -> Js {
    iterator_object(scope, object, IterKind::Entries)
  }

  fn keys(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) -> Js {
    iterator_object(scope, object, IterKind::Keys)
  }

  fn values(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) -> Js {
    iterator_object(scope, object, IterKind::Values)
  }

  #[rename("toString")]
  fn stringify(&self) -> String {
    self.serialized()
  }
}

impl UrlSearchParams {
  fn empty() -> Self {
    Self {
      pairs: RefCell::new(Vec::new()),
      parsed: RefCell::new(None),
      shared: None,
    }
  }

  fn from_pairs(pairs: Vec<(String, String)>) -> Self {
    Self {
      pairs: RefCell::new(pairs),
      parsed: RefCell::new(None),
      shared: None,
    }
  }

  pub(crate) fn serialized(&self) -> String {
    serialize_pairs(&self.pairs())
  }

  /// The current list. A URL's query is parsed again only after it changed.
  fn pairs(&self) -> Ref<'_, Vec<(String, String)>> {
    if let Some(shared) = &self.shared {
      let url = shared.borrow();
      let query = url.query().unwrap_or("");
      let mut parsed = self.parsed.borrow_mut();
      if parsed.as_deref() != Some(query) {
        *self.pairs.borrow_mut() = parse_pairs(query);
        *parsed = Some(query.to_string());
      }
    }
    self.pairs.borrow()
  }

  fn mutate(&self, body: impl FnOnce(&mut Vec<(String, String)>)) {
    drop(self.pairs());
    body(&mut self.pairs.borrow_mut());
    if let Some(shared) = &self.shared {
      let query = serialize_pairs(&self.pairs.borrow());
      let mut url = shared.borrow_mut();
      url.set_query((!query.is_empty()).then_some(query.as_str()));
      *self.parsed.borrow_mut() = Some(url.query().unwrap_or("").to_string());
    }
  }
}

pub fn install(scope: &mut v8::PinScope) {
  Url::install(scope);
  UrlSearchParams::install(scope);
  yuzuko_core::brand::register::<Url>("URL");
  yuzuko_core::brand::register::<UrlSearchParams>("URLSearchParams");
  let iterator = SearchIter::template(scope);
  crate::util::adopt_iterator_prototype(scope, iterator);
  let constructor = UrlSearchParams::template(scope)
    .get_function(scope)
    .expect("URLSearchParams");
  let Some(prototype) = constructor
    .get(scope, v8::String::new(scope, "prototype").unwrap().into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
  else {
    return;
  };
  let entries_key = v8::String::new(scope, "entries").unwrap();
  let Some(entries) = prototype.get(scope, entries_key.into()) else {
    return;
  };
  let _ = prototype.define_own_property(
    scope,
    v8::Symbol::get_iterator(scope).into(),
    entries,
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn parse_url(input: &str, base: Option<&str>) -> Result<url::Url, String> {
  let parsed = match base {
    Some(base) => {
      let base = parse_base(base)?;
      url::Url::options()
        .base_url(Some(&base))
        .parse(input)
        .map_err(|error| error.to_string())?
    }
    None => url::Url::parse(input).map_err(|error| error.to_string())?,
  };
  Ok(repair_opaque_space(parsed))
}

const BASE_CACHE_ENTRIES: usize = 4;
/// A longer base, such as a `data:` URL, is not retained.
const BASE_CACHE_MAX_LEN: usize = 2048;

thread_local! {
  /// Recently parsed base URLs, most recent first.
  static BASES: RefCell<Vec<(String, url::Url)>> =
    const { RefCell::new(Vec::new()) };
}

fn parse_base(base: &str) -> Result<url::Url, String> {
  BASES.with(|slot| {
    let mut bases = slot.borrow_mut();
    if let Some(index) = bases.iter().position(|(text, _)| text == base) {
      bases[..=index].rotate_right(1);
      return Ok(bases[0].1.clone());
    }
    let parsed = url::Url::parse(base).map_err(|error| error.to_string())?;
    if base.len() <= BASE_CACHE_MAX_LEN {
      bases.truncate(BASE_CACHE_ENTRIES - 1);
      bases.insert(0, (base.to_string(), parsed.clone()));
    }
    Ok(parsed)
  })
}

/// The URL parser encodes a space immediately before `?` or `#` in an opaque
/// path as `%20`. The `url` crate keeps that space and later strips it.
fn repair_opaque_space(parsed: url::Url) -> url::Url {
  if !parsed.cannot_be_a_base() {
    return parsed;
  }
  let text = parsed.as_str();
  let Some(index) = text.find(['?', '#']).filter(|index| *index > 0) else {
    return parsed;
  };
  if text.as_bytes()[index - 1] != b' ' {
    return parsed;
  }
  let mut repaired = String::with_capacity(text.len() + 2);
  repaired.push_str(&text[..index - 1]);
  repaired.push_str("%20");
  repaired.push_str(&text[index..]);
  url::Url::parse(&repaired).unwrap_or(parsed)
}

fn parse_pairs(query: &str) -> Vec<(String, String)> {
  url::form_urlencoded::parse(query.as_bytes())
    .into_owned()
    .collect()
}

fn serialize_pairs(pairs: &[(String, String)]) -> String {
  let mut serializer = url::form_urlencoded::Serializer::new(String::new());
  for (name, value) in pairs {
    serializer.append_pair(name, value);
  }
  serializer.finish()
}

fn strip_url_space(value: &str) -> String {
  value
    .chars()
    .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
    .collect()
}

/// Port state override: collect leading digits, then stop. A non-digit after
/// at least one digit still commits that port. No digits is failure.
fn apply_port(url: &mut url::Url, value: &str) {
  if value.is_empty() {
    let _ = url.set_port(None);
    return;
  }
  let stripped = strip_url_space(value);
  let mut port: u32 = 0;
  let mut saw_digit = false;
  for byte in stripped.bytes() {
    if !byte.is_ascii_digit() {
      break;
    }
    saw_digit = true;
    port = port
      .saturating_mul(10)
      .saturating_add(u32::from(byte - b'0'));
    if port > u32::from(u16::MAX) {
      return;
    }
  }
  if saw_digit {
    let _ = url.set_port(Some(port as u16));
  }
}

fn query_text(text: &str) -> &str {
  text.strip_prefix('?').unwrap_or(text)
}

const NOT_ITERABLE: &str = "URLSearchParams sequence is not iterable";

fn read_sequence(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  method: v8::Local<v8::Function>,
) -> Result<Vec<(String, String)>, OpError> {
  let iterator =
    SequenceIterator::from_method(scope, object, method, NOT_ITERABLE)?;
  let mut pairs = Vec::new();
  while let Some(item) = iterator.next(scope)? {
    let mut values = read_usv_sequence(scope, item)?;
    if values.len() != 2 {
      return Err(OpError::type_(
        "URLSearchParams pair must contain exactly two items",
      ));
    }
    let value = values.pop().unwrap();
    let name = values.pop().unwrap();
    pairs.push((name, value));
  }
  Ok(pairs)
}

fn read_usv_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<String>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
    OpError::type_("URLSearchParams sequence element is not iterable")
  })?;
  let Some(method) = yuzuko_core::iterator_method(scope, object)? else {
    return Err(OpError::type_(
      "URLSearchParams sequence element is not iterable",
    ));
  };
  let iterator =
    SequenceIterator::from_method(scope, object, method, NOT_ITERABLE)?;
  let mut values = Vec::new();
  while let Some(item) = iterator.next(scope)? {
    values.push(yuzuko_core::to_string(scope, item)?);
  }
  Ok(values)
}

fn read_record(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<(String, String)>, OpError> {
  let args = v8::GetPropertyNamesArgsBuilder::new()
    .property_filter(
      v8::PropertyFilter::ONLY_ENUMERABLE | v8::PropertyFilter::SKIP_SYMBOLS,
    )
    .key_conversion(v8::KeyConversionMode::ConvertToString)
    .build();
  let names = {
    v8::tc_scope!(let tc, scope);
    match object.get_own_property_names(tc, args) {
      Some(names) => Capture::Value(v8::Global::new(tc, names)),
      None => Capture::Thrown(exception_global(tc)),
    }
  };
  let names = finish(scope, names)?;
  let names = v8::Local::new(scope, names);
  let mut pairs = Vec::new();
  for index in 0..names.length() {
    let Some(key) = names.get_index(scope, index) else {
      return Err(OpError::type_("failed to read a record key"));
    };
    let name = yuzuko_core::to_string(scope, key)?;
    let value = yuzuko_core::get_property(scope, object, key)?;
    let value = yuzuko_core::to_string(scope, value)?;
    if let Some((_, existing)) = pairs.iter_mut().find(|(key, _)| key == &name)
    {
      *existing = value;
    } else {
      pairs.push((name, value));
    }
  }
  Ok(pairs)
}

enum Capture<T> {
  Value(T),
  Thrown(v8::Global<v8::Value>),
}

fn finish<T>(
  scope: &mut v8::PinScope,
  captured: Capture<T>,
) -> Result<T, OpError> {
  match captured {
    Capture::Value(value) => Ok(value),
    Capture::Thrown(exception) => {
      let exception = v8::Local::new(scope, exception);
      Err(OpError::thrown(scope, exception))
    }
  }
}

fn exception_global(
  scope: &mut v8::PinnedRef<v8::TryCatch<v8::HandleScope>>,
) -> v8::Global<v8::Value> {
  let exception = scope.exception().unwrap_or_else(|| {
    let message =
      v8::String::new(scope, "URLSearchParams conversion failed").unwrap();
    v8::Exception::type_error(scope, message)
  });
  v8::Global::new(scope, exception)
}

#[derive(Clone, Copy)]
enum IterKind {
  Entries,
  Keys,
  Values,
}

struct SearchIter {
  target: v8::TracedReference<v8::Object>,
  index: Cell<usize>,
  kind: IterKind,
}

unsafe impl v8::cppgc::GarbageCollected for SearchIter {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(&self.target);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"URLSearchParams Iterator"
  }
}

#[op(name = "URLSearchParams Iterator")]
impl SearchIter {
  fn next(&self, scope: &mut v8::PinScope) -> Js {
    let done = iterator_result(scope, true, v8::undefined(scope).into());
    let Some(object) = traced_local(scope, &self.target) else {
      return done;
    };
    let Some(host) = (unsafe { host_ref::<UrlSearchParams>(scope, object) })
    else {
      return done;
    };
    let pairs = host.get().pairs();
    let index = self.index.get();
    if index >= pairs.len() {
      return done;
    }
    self.index.set(index + 1);
    let (name, value) = &pairs[index];
    let Some(name) = v8::String::new(scope, name) else {
      return done;
    };
    let Some(value) = v8::String::new(scope, value) else {
      return done;
    };
    let item = match self.kind {
      IterKind::Entries => {
        let array = v8::Array::new(scope, 2);
        yuzuko_core::define_element(scope, array.into(), 0, name.into());
        yuzuko_core::define_element(scope, array.into(), 1, value.into());
        array.into()
      }
      IterKind::Keys => name.into(),
      IterKind::Values => value.into(),
    };
    iterator_result(scope, false, item)
  }
}

fn iterator_object(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  kind: IterKind,
) -> Js {
  let _ = SearchIter::template(scope);
  let target = traced(scope, object);
  let iter = unsafe {
    wrap_instance(
      scope,
      SearchIter {
        target,
        index: Cell::new(0),
        kind,
      },
    )
  };
  Js::new(scope, iter)
}
