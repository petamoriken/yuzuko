//! Packaged-application updates.
//!
//! The feed carries a signature and does not carry a public key. The caller
//! passes the feed URL and the Ed25519 trust anchor to `autoUpdate`. The key
//! that verified a staged payload is stored beside that stage and used on the
//! next launch. The feed URL is not stored.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use ed25519_dalek::Signature;
use ed25519_dalek::VerifyingKey;
use serde::Deserialize;

const PAYLOAD_MAGIC: &str = "YUZUKO2";
const FEED_LIMIT: usize = 1024 * 1024;
const PAYLOAD_LIMIT: usize = 512 * 1024 * 1024;
const FILE_LIMIT: usize = 100_000;
const PATH_LIMIT: usize = 1024;
const HEADER_LIMIT: usize = 64 * 1024;
const LINE_LIMIT: usize = 2048;
const TIMEOUT: Duration = Duration::from_secs(30);

const NO_FEED: Failure = Failure {
  name: "InvalidStateError",
  message: "There is no update feed.",
};
const NO_ANCHOR: Failure = Failure {
  name: "InvalidStateError",
  message: "There is no update trust anchor.",
};
const BAD_PACKAGED: Failure = Failure {
  name: "InvalidStateError",
  message: "The packaged version cannot be compared.",
};
const INVALID_FEED: Failure = Failure {
  name: "InvalidStateError",
  message: "The update feed is not valid.",
};
const BAD_SIGNATURE: Failure = Failure {
  name: "InvalidStateError",
  message: "The update signature is not valid.",
};
const INVALID_PAYLOAD: Failure = Failure {
  name: "InvalidStateError",
  message: "The update payload is not valid.",
};
const DOWNLOAD_FAILED: Failure = Failure {
  name: "NetworkError",
  message: "The update could not be downloaded.",
};
const TRUNCATED: Failure = Failure {
  name: "NetworkError",
  message: "The connection closed before the body ended.",
};
const NET_DENIED: Failure = Failure {
  name: "NotCapable",
  message: "Requires net access, run again with the --allow-net flag",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Failure {
  pub name: &'static str,
  pub message: &'static str,
}

const EXPECTS_OBJECT: &str = "Yuzuko.autoUpdate expects an options object.";
const BAD_URL: &str = "url must be an absolute http or https URL.";
const BAD_KEY: &str =
  "publicKey must be standard base64 of a 32-byte Ed25519 public key.";
const BAD_CALLBACK: &str = "onUpdateReady must be a function.";
const BAD_INTERVAL: &str = "The update interval must be a finite number of milliseconds from 1 through 2147483647.";

struct Options {
  ready: Option<v8::Global<v8::Function>>,
  interval: Option<Duration>,
  public_key: Option<[u8; 32]>,
  url: Option<String>,
}

/// One check and the poll that continues it.
///
/// `finish_check` would otherwise take the generation, the interval, the
/// callback, the key, and the URL as separate arguments.
struct Check {
  generation: u64,
  interval: Option<Duration>,
  ready: Option<v8::Global<v8::Function>>,
  key: Option<[u8; 32]>,
  url: Option<String>,
}

enum OptionsError {
  Type(&'static str),
  Thrown(v8::Global<v8::Value>),
}

pub(crate) struct BundleMeta {
  pub name: String,
  pub identifier: Option<String>,
  pub version: String,
  pub entry: String,
  pub permissions: Option<serde_json::Value>,
  pub flags: Vec<String>,
}

struct PayloadFile {
  path: String,
  bytes: Vec<u8>,
}

struct Payload {
  version: String,
  identifier: String,
  entry: String,
  files: Vec<PayloadFile>,
}

#[derive(Deserialize)]
struct FeedJson {
  version: String,
  payload: String,
  signature: String,
}

static RESOURCES: Mutex<Option<PathBuf>> = Mutex::new(None);
static INSTALL: Once = Once::new();
static GENERATION: AtomicU64 = AtomicU64::new(0);
static TIMER: Mutex<Option<i32>> = Mutex::new(None);
static FETCH: Mutex<()> = Mutex::new(());

/// Installs `Yuzuko.appVersion` and `Yuzuko.autoUpdate` on the main realm.
pub fn install_auto_update() {
  INSTALL
    .call_once(|| yuzuko_core::add_extension(&install_auto_update_globals));
}

/// Marks the process as a packaged app whose bundle lives at `resources`,
/// then installs the same globals. `appVersion` and the update feed are read
/// from that bundle.
pub fn enable_auto_update(resources: PathBuf) {
  *lock(&RESOURCES) = Some(resources);
  install_auto_update();
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn install_auto_update_globals(scope: &mut v8::PinScope) {
  if yuzuko_core::is_dedicated_worker() {
    return;
  }
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  let version = match packaged_version() {
    Some(text) => match v8::String::new(scope, &text) {
      Some(text) => text.into(),
      None => v8::null(scope).into(),
    },
    None => v8::null(scope).into(),
  };
  yuzuko_core::set_value(scope, yuzuko, "appVersion", version);
  yuzuko_core::set_function(scope, yuzuko, "autoUpdate", auto_update);
}

fn auto_update(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let options = match read_options(scope, args.get(0)) {
    Ok(options) => options,
    Err(OptionsError::Type(message)) => {
      yuzuko_core::throw_type(scope, message);
      return;
    }
    Err(OptionsError::Thrown(error)) => {
      let error = v8::Local::new(scope, error);
      scope.throw_exception(error);
      return;
    }
  };
  let Ok(resolver) = yuzuko_core::op::try_resolver(scope) else {
    return;
  };
  let promise = resolver.get_promise(scope);
  ret.set(promise.into());
  if !packaged() {
    resolver.resolve(scope, v8::undefined(scope).into());
    return;
  }
  let generation = GENERATION.fetch_add(1, AtomicOrdering::Relaxed) + 1;
  if let Some(id) = lock(&TIMER).take() {
    yuzuko_core::cancel_host(id);
  }
  let resolver = v8::Global::new(scope, resolver);
  start_check(
    Check {
      generation,
      interval: options.interval,
      ready: options.ready,
      key: options.public_key,
      url: options.url,
    },
    Some(resolver),
  );
}

fn start_check(
  check: Check,
  resolver: Option<v8::Global<v8::PromiseResolver>>,
) {
  let fetch_url = check.url.clone();
  let key = check.key;
  yuzuko_core::spawn(
    move || match resources_dir() {
      Ok(resources) => stage_update(&resources, key, fetch_url.as_deref()),
      Err(error) => Err(error),
    },
    move |scope, result| finish_check(scope, check, resolver, result),
  );
}

fn finish_check(
  scope: &mut v8::PinScope,
  check: Check,
  resolver: Option<v8::Global<v8::PromiseResolver>>,
  result: Result<Result<Option<String>, Failure>, ()>,
) {
  let live = check.generation == GENERATION.load(AtomicOrdering::Relaxed);
  let outcome = match result {
    Ok(outcome) => outcome,
    Err(()) => Err(DOWNLOAD_FAILED),
  };
  match outcome {
    Ok(staged) => {
      let thrown = if live {
        staged.as_ref().and_then(|version| {
          check
            .ready
            .as_ref()
            .and_then(|ready| call_ready(scope, ready, version).err())
        })
      } else {
        None
      };
      if let Some(resolver) = resolver.as_ref() {
        let resolver = v8::Local::new(scope, resolver);
        if let Some(error) = &thrown {
          let error = v8::Local::new(scope, error);
          resolver.reject(scope, error);
        } else {
          resolver.resolve(scope, v8::undefined(scope).into());
        }
      } else if let Some(error) = &thrown {
        let error = v8::Local::new(scope, error);
        report_uncaught(scope, error);
      }
      let continue_poll = check.generation
        == GENERATION.load(AtomicOrdering::Relaxed)
        && (thrown.is_none() || resolver.is_none());
      if continue_poll {
        schedule_next(check);
      }
    }
    Err(error) => {
      if let Some(resolver) = resolver.as_ref() {
        let resolver = v8::Local::new(scope, resolver);
        reject(scope, resolver, &error);
      } else if live {
        schedule_next(check);
      }
    }
  }
}

fn schedule_next(check: Check) {
  let Some(interval) = check.interval else {
    return;
  };
  if check.generation != GENERATION.load(AtomicOrdering::Relaxed) {
    return;
  }
  let generation = check.generation;
  let id = yuzuko_core::schedule_host(interval, move |_scope| {
    if generation != GENERATION.load(AtomicOrdering::Relaxed) {
      return;
    }
    start_check(check, None);
  });
  *lock(&TIMER) = Some(id);
}

fn call_ready(
  scope: &mut v8::PinScope,
  function: &v8::Global<v8::Function>,
  version: &str,
) -> Result<(), v8::Global<v8::Value>> {
  v8::tc_scope!(let tc, scope);
  let function = v8::Local::new(tc, function);
  match v8::String::new(tc, version) {
    Some(arg) => {
      let receiver = v8::undefined(tc);
      if function.call(tc, receiver.into(), &[arg.into()]).is_some() {
        Ok(())
      } else {
        Err(caught(tc))
      }
    }
    None => Err(caught(tc)),
  }
}

fn caught(
  scope: &mut v8::PinnedRef<v8::TryCatch<v8::HandleScope>>,
) -> v8::Global<v8::Value> {
  let exception = scope
    .exception()
    .unwrap_or_else(|| v8::undefined(scope).into());
  v8::Global::new(scope, exception)
}

fn report_uncaught(scope: &mut v8::PinScope, error: v8::Local<v8::Value>) {
  let global = yuzuko_core::global(scope);
  let Some(key) = v8::String::new(scope, "reportError") else {
    return;
  };
  let Some(report) = global
    .get(scope, key.into())
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
  else {
    return;
  };
  let _ = report.call(scope, global.into(), &[error]);
}

fn read_options(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Options, OptionsError> {
  if value.is_undefined() {
    return Ok(Options {
      ready: None,
      interval: None,
      public_key: None,
      url: None,
    });
  }
  if value.is_null()
    || value.is_function()
    || value.is_array()
    || !value.is_object()
  {
    return Err(OptionsError::Type(EXPECTS_OBJECT));
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OptionsError::Type(EXPECTS_OBJECT));
  };
  let url_value = property(scope, object, "url")?;
  let url_value = v8::Local::new(scope, url_value);
  let url = read_feed_url(scope, url_value)?;
  let key_value = property(scope, object, "publicKey")?;
  let key_value = v8::Local::new(scope, key_value);
  let public_key = if key_value.is_undefined() {
    None
  } else if let Ok(text) = v8::Local::<v8::String>::try_from(key_value) {
    let text = text.to_rust_string_lossy(scope);
    Some(decode_public_key(&text).map_err(|()| OptionsError::Type(BAD_KEY))?)
  } else {
    return Err(OptionsError::Type(BAD_KEY));
  };
  let ready_value = property(scope, object, "onUpdateReady")?;
  let ready_value = v8::Local::new(scope, ready_value);
  let ready = if ready_value.is_undefined() {
    None
  } else {
    let Ok(function) = v8::Local::<v8::Function>::try_from(ready_value) else {
      return Err(OptionsError::Type(BAD_CALLBACK));
    };
    Some(v8::Global::new(scope, function))
  };
  let interval_value = property(scope, object, "interval")?;
  let interval_value = v8::Local::new(scope, interval_value);
  let interval = if interval_value.is_undefined() {
    None
  } else if interval_value.is_number() {
    let ms = interval_value.number_value(scope).unwrap_or(f64::NAN);
    if !ms.is_finite() || ms < 1.0 || ms > 2_147_483_647.0 {
      return Err(OptionsError::Type(BAD_INTERVAL));
    }
    Some(Duration::from_millis(ms.trunc() as u64))
  } else {
    return Err(OptionsError::Type(BAD_INTERVAL));
  };
  Ok(Options {
    ready,
    interval,
    public_key,
    url,
  })
}

fn read_feed_url(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<String>, OptionsError> {
  if value.is_undefined() {
    return Ok(None);
  }
  let text = if let Ok(text) = v8::Local::<v8::String>::try_from(value) {
    text.to_rust_string_lossy(scope)
  } else if url_instance(scope, value) {
    let object = v8::Local::<v8::Object>::try_from(value)
      .map_err(|_| OptionsError::Type(BAD_URL))?;
    let Some(href) = yuzuko_core::brand::url_href(scope, object) else {
      return Err(OptionsError::Type(BAD_URL));
    };
    href
  } else {
    return Err(OptionsError::Type(BAD_URL));
  };
  if absolute_http(&text) {
    Ok(Some(text))
  } else {
    Err(OptionsError::Type(BAD_URL))
  }
}

fn url_instance(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> bool {
  yuzuko_core::brand::has(scope, value, "URL")
}

fn absolute_http(text: &str) -> bool {
  let Ok(url) = url::Url::parse(text) else {
    return false;
  };
  matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
}

fn property(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<v8::Global<v8::Value>, OptionsError> {
  v8::tc_scope!(let tc, scope);
  let Some(key) = v8::String::new(tc, name) else {
    return Err(OptionsError::Type(EXPECTS_OBJECT));
  };
  match object.get(tc, key.into()) {
    Some(value) if tc.exception().is_none() => Ok(v8::Global::new(tc, value)),
    _ => Err(OptionsError::Thrown(caught(tc))),
  }
}

fn resources_dir() -> Result<PathBuf, Failure> {
  lock(&RESOURCES).clone().ok_or(NO_FEED)
}

fn packaged() -> bool {
  lock(&RESOURCES).is_some()
}

fn packaged_version() -> Option<String> {
  let resources = lock(&RESOURCES).clone()?;
  read_bundle(&resources)
    .ok()
    .map(|manifest| manifest.version)
}

fn reject(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: &Failure,
) {
  let value =
    yuzuko_core::op::new_dom_exception(scope, error.name, error.message)
      .map(v8::Local::<v8::Value>::from)
      .unwrap_or_else(|| {
        let message = v8::String::new(scope, error.message).unwrap();
        v8::Exception::type_error(scope, message)
      });
  resolver.reject(scope, value);
}

fn stage_update(
  resources: &Path,
  key: Option<[u8; 32]>,
  url: Option<&str>,
) -> Result<Option<String>, Failure> {
  let _fetch = lock(&FETCH);
  let manifest = read_bundle(resources).map_err(|()| NO_FEED)?;
  let Some(base) = url else {
    return Err(NO_FEED);
  };
  let Some(key) = key else {
    return Err(NO_ANCHOR);
  };
  if version_parts(&manifest.version).is_err() {
    return Err(BAD_PACKAGED);
  }
  let identifier = installed_identifier(&manifest)?;
  // A readable newer stage raises the floor before the download, so an
  // older feed does not replace those files. The same check runs again
  // under the publication lock.
  let floor = version_floor(&manifest.version, resources);
  let url = feed_url(base)?;
  let body = http_get(&url, FEED_LIMIT)?;
  let feed = parse_feed(&body)?;
  let order = version_cmp(&feed.version, &floor).map_err(|()| INVALID_FEED)?;
  if order != Ordering::Greater {
    return Ok(None);
  }
  if already_staged(resources, &feed.signature, &key) {
    return Ok(None);
  }
  let payload_url = payload_url(base, &feed.payload)?;
  let payload = http_get(&payload_url, PAYLOAD_LIMIT)?;
  if !verify_bytes(&key, &payload, &feed.signature) {
    return Err(BAD_SIGNATURE);
  }
  let parsed = parse_payload(&payload)?;
  if parsed.version != feed.version || parsed.identifier != identifier {
    return Err(INVALID_PAYLOAD);
  }
  let order =
    version_cmp(&parsed.version, &floor).map_err(|()| INVALID_PAYLOAD)?;
  if order != Ordering::Greater {
    return Err(INVALID_PAYLOAD);
  }
  publish_stage(
    resources,
    &payload,
    &feed.signature,
    &key,
    &manifest.version,
    &parsed.version,
  )?;
  Ok(Some(feed.version))
}

fn installed_identifier(manifest: &BundleMeta) -> Result<&str, Failure> {
  match manifest.identifier.as_deref() {
    Some(identifier) if super::config::identifier_well_formed(identifier) => {
      Ok(identifier)
    }
    _ => Err(INVALID_PAYLOAD),
  }
}

/// The version a feed must beat.
///
/// A staged header newer than the installed manifest raises the floor.
/// A missing, truncated, or older header leaves the floor at the
/// installed version, so a broken stage does not block a real update.
fn version_floor(installed: &str, resources: &Path) -> String {
  match staged_version(resources) {
    Some(staged)
      if version_cmp(&staged, installed) == Ok(Ordering::Greater) =>
    {
      staged
    }
    _ => installed.to_string(),
  }
}

fn staged_version(resources: &Path) -> Option<String> {
  let bytes = read_prefix(&resources.join("Updates").join("payload"), 4096)?;
  let mut cursor = 0;
  if read_line(&bytes, &mut cursor).ok()?.as_str() != PAYLOAD_MAGIC {
    return None;
  }
  let version = read_line(&bytes, &mut cursor).ok()?;
  version_parts(&version).ok()?;
  Some(version)
}

fn read_prefix(path: &Path, limit: usize) -> Option<Vec<u8>> {
  let mut file = File::open(path).ok()?;
  let mut buf = vec![0u8; limit];
  let mut filled = 0;
  while filled < buf.len() {
    match file.read(&mut buf[filled..]) {
      Ok(0) => break,
      Ok(count) => filled += count,
      Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
      Err(_) => return None,
    }
  }
  buf.truncate(filled);
  Some(buf)
}

fn already_staged(
  resources: &Path,
  signature: &[u8; 64],
  key: &[u8; 32],
) -> bool {
  let updates = resources.join("Updates");
  let Ok(stored_signature) = read_limited(&updates.join("signature"), 64)
  else {
    return false;
  };
  if stored_signature.as_slice() != signature {
    return false;
  }
  let Ok(stored_key) = read_limited(&updates.join("public-key"), 32) else {
    return false;
  };
  stored_key.as_slice() == key && updates.join("payload").is_file()
}

pub(crate) fn version_is_ordered(text: &str) -> bool {
  version_parts(text).is_ok()
}

fn version_cmp(left: &str, right: &str) -> Result<Ordering, ()> {
  let left = version_parts(left)?;
  let right = version_parts(right)?;
  let width = left.len().max(right.len());
  for index in 0..width {
    let a = left.get(index).copied().unwrap_or(0);
    let b = right.get(index).copied().unwrap_or(0);
    if a != b {
      return Ok(a.cmp(&b));
    }
  }
  Ok(Ordering::Equal)
}

fn version_parts(text: &str) -> Result<Vec<u64>, ()> {
  if text.is_empty() {
    return Err(());
  }
  let mut parts = Vec::new();
  for part in text.split('.') {
    if part.is_empty()
      || part.len() > 20
      || !part.bytes().all(|byte| byte.is_ascii_digit())
    {
      return Err(());
    }
    parts.push(part.parse::<u64>().map_err(|_| ())?);
    if parts.len() > 32 {
      return Err(());
    }
  }
  Ok(parts)
}

pub(crate) fn decode_public_key(text: &str) -> Result<[u8; 32], ()> {
  let bytes = decode_standard(text)?;
  let bytes: [u8; 32] = bytes.try_into().map_err(|_| ())?;
  let key = VerifyingKey::from_bytes(&bytes).map_err(|_| ())?;
  if key.is_weak() {
    return Err(());
  }
  Ok(bytes)
}

fn decode_standard(text: &str) -> Result<Vec<u8>, ()> {
  if text.is_empty() || !text.len().is_multiple_of(4) {
    return Err(());
  }
  let padding = text.chars().rev().take_while(|char| *char == '=').count();
  if padding > 2 || text.trim_end_matches('=').contains('=') {
    return Err(());
  }
  if !text.bytes().all(|byte| {
    matches!(
      byte,
      b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' | b'='
    )
  }) {
    return Err(());
  }
  BASE64_STANDARD.decode(text).map_err(|_| ())
}

pub(crate) fn bundle_path_allowed(path: &str) -> bool {
  relative_path_ok(path)
}

fn relative_path_ok(path: &str) -> bool {
  if path.is_empty() || path.len() > PATH_LIMIT || path.starts_with('/') {
    return false;
  }
  if path
    .bytes()
    .any(|byte| byte < 0x20 || matches!(byte, b'\\' | b':' | b'?' | b'#' | 0))
  {
    return false;
  }
  let mut any = false;
  for segment in path.split('/') {
    // Win32 drops a trailing dot or space, so `.. ` and `...` would name
    // the parent there. Reject them on every target so a payload means the
    // same tree everywhere.
    if segment.is_empty() || segment.ends_with(['.', ' ']) {
      return false;
    }
    any = true;
  }
  any
}

pub(crate) fn push_relative(
  root: &Path,
  relative: &str,
) -> Result<PathBuf, ()> {
  if !relative_path_ok(relative) {
    return Err(());
  }
  let mut path = root.to_path_buf();
  for segment in relative.split('/') {
    path.push(segment);
  }
  Ok(path)
}

fn feed_url(base: &str) -> Result<String, Failure> {
  let mut url = anchored_url(base)?;
  {
    let mut segments = url.path_segments_mut().map_err(|()| INVALID_FEED)?;
    segments.pop_if_empty();
    segments.push("feed.json");
  }
  Ok(url.to_string())
}

fn payload_url(base: &str, relative: &str) -> Result<String, Failure> {
  if !relative_path_ok(relative) {
    return Err(INVALID_FEED);
  }
  let mut url = anchored_url(base)?;
  {
    let mut segments = url.path_segments_mut().map_err(|()| INVALID_FEED)?;
    segments.pop_if_empty();
    for part in relative.split('/') {
      segments.push(part);
    }
  }
  Ok(url.to_string())
}

fn anchored_url(base: &str) -> Result<url::Url, Failure> {
  let mut url = url::Url::parse(base).map_err(|_| INVALID_FEED)?;
  if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
    return Err(INVALID_FEED);
  }
  url.set_username("").map_err(|()| INVALID_FEED)?;
  url.set_password(None).map_err(|()| INVALID_FEED)?;
  url.set_query(None);
  url.set_fragment(None);
  Ok(url)
}

struct ParsedFeed {
  version: String,
  payload: String,
  signature: [u8; 64],
}

fn parse_feed(bytes: &[u8]) -> Result<ParsedFeed, Failure> {
  let feed: FeedJson =
    serde_json::from_slice(bytes).map_err(|_| INVALID_FEED)?;
  if version_parts(&feed.version).is_err() || !relative_path_ok(&feed.payload) {
    return Err(INVALID_FEED);
  }
  let signature = decode_standard(&feed.signature).map_err(|_| INVALID_FEED)?;
  let signature: [u8; 64] = signature.try_into().map_err(|_| INVALID_FEED)?;
  Ok(ParsedFeed {
    version: feed.version,
    payload: feed.payload,
    signature,
  })
}

fn parse_payload(bytes: &[u8]) -> Result<Payload, Failure> {
  let mut cursor = 0;
  if read_line(bytes, &mut cursor)? != PAYLOAD_MAGIC {
    return Err(INVALID_PAYLOAD);
  }
  let version = read_line(bytes, &mut cursor)?;
  if version_parts(&version).is_err() {
    return Err(INVALID_PAYLOAD);
  }
  let identifier = read_line(bytes, &mut cursor)?;
  if !super::config::identifier_well_formed(&identifier) {
    return Err(INVALID_PAYLOAD);
  }
  let entry = read_line(bytes, &mut cursor)?;
  if !relative_path_ok(&entry) {
    return Err(INVALID_PAYLOAD);
  }
  let count = parse_usize(&read_line(bytes, &mut cursor)?)?;
  if count > FILE_LIMIT {
    return Err(INVALID_PAYLOAD);
  }
  let mut files = Vec::with_capacity(count);
  let mut seen = BTreeSet::new();
  for _ in 0..count {
    let path = read_line(bytes, &mut cursor)?;
    if !relative_path_ok(&path) || !seen.insert(path.clone()) {
      return Err(INVALID_PAYLOAD);
    }
    let len = parse_usize(&read_line(bytes, &mut cursor)?)?;
    let end = cursor.checked_add(len).ok_or(INVALID_PAYLOAD)?;
    if end > bytes.len() {
      return Err(INVALID_PAYLOAD);
    }
    let data = bytes[cursor..end].to_vec();
    cursor = end;
    files.push(PayloadFile { path, bytes: data });
  }
  if cursor != bytes.len() || !files.iter().any(|file| file.path == entry) {
    return Err(INVALID_PAYLOAD);
  }
  Ok(Payload {
    version,
    identifier,
    entry,
    files,
  })
}

fn read_line(bytes: &[u8], cursor: &mut usize) -> Result<String, Failure> {
  let start = *cursor;
  let limit = start.saturating_add(LINE_LIMIT).min(bytes.len());
  let mut index = start;
  while index < limit {
    if bytes[index] == b'\n' {
      let line = &bytes[start..index];
      if line.contains(&b'\r') {
        return Err(INVALID_PAYLOAD);
      }
      let text = std::str::from_utf8(line).map_err(|_| INVALID_PAYLOAD)?;
      *cursor = index + 1;
      return Ok(text.to_string());
    }
    index += 1;
  }
  Err(INVALID_PAYLOAD)
}

fn parse_usize(text: &str) -> Result<usize, Failure> {
  if text.is_empty()
    || text.len() > 20
    || !text.bytes().all(|byte| byte.is_ascii_digit())
  {
    return Err(INVALID_PAYLOAD);
  }
  let value: u64 = text.parse().map_err(|_| INVALID_PAYLOAD)?;
  usize::try_from(value).map_err(|_| INVALID_PAYLOAD)
}

fn verify_bytes(key: &[u8; 32], payload: &[u8], signature: &[u8; 64]) -> bool {
  let Ok(key) = VerifyingKey::from_bytes(key) else {
    return false;
  };
  if key.is_weak() {
    return false;
  }
  let signature = Signature::from_bytes(signature);
  key.verify_strict(payload, &signature).is_ok()
}

fn staged_key(updates: &Path) -> Result<[u8; 32], ()> {
  let bytes = read_limited(&updates.join("public-key"), 32)?;
  let bytes: [u8; 32] = bytes.try_into().map_err(|_| ())?;
  check_public_key(&bytes)?;
  Ok(bytes)
}

fn check_public_key(bytes: &[u8; 32]) -> Result<(), ()> {
  let key = VerifyingKey::from_bytes(bytes).map_err(|_| ())?;
  if key.is_weak() { Err(()) } else { Ok(()) }
}

pub(crate) fn read_bundle(resources: &Path) -> Result<BundleMeta, ()> {
  let text =
    fs::read_to_string(resources.join("yuzuko.bundle.json")).map_err(|_| ())?;
  let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| ())?;
  let name = value
    .get("name")
    .and_then(|item| item.as_str())
    .ok_or(())?
    .to_string();
  let version = value
    .get("version")
    .and_then(|item| item.as_str())
    .ok_or(())?
    .to_string();
  let entry = value
    .get("entry")
    .and_then(|item| item.as_str())
    .ok_or(())?
    .to_string();
  let identifier = value
    .get("identifier")
    .and_then(|item| item.as_str())
    .filter(|id| !id.is_empty())
    .map(str::to_string);
  let permissions = match value.get("permissions") {
    None => None,
    Some(item) if item.is_object() => Some(item.clone()),
    Some(_) => return Err(()),
  };
  let flags = match value.get("flags") {
    None => Vec::new(),
    Some(item) => serde_json::from_value(item.clone()).map_err(|_| ())?,
  };
  Ok(BundleMeta {
    name,
    identifier,
    version,
    entry,
    permissions,
    flags,
  })
}

pub(crate) fn apply_pending(resources: &Path) {
  if ![
    "Updates",
    ".updates.lock",
    ".updates.previous",
    ".app.previous",
    ".app.updating",
  ]
  .iter()
  .any(|name| resources.join(name).exists())
  {
    return;
  }
  let Ok(_guard) = lock_stage(resources) else {
    return;
  };
  if recover_stage(resources).is_err() {
    return;
  }
  heal_app_dir(resources);
  let _ = remove_any(&resources.join(".app.updating"));
  if try_apply(resources).is_err() {
    delete_stage(resources);
  }
}

fn try_apply(resources: &Path) -> Result<(), ()> {
  let updates = resources.join("Updates");
  let payload_path = updates.join("payload");
  let signature_path = updates.join("signature");
  let key_path = updates.join("public-key");
  let ready = [
    payload_path.is_file(),
    signature_path.is_file(),
    key_path.is_file(),
  ];
  // An empty stage directory is not an update. A partial set of the three
  // files cannot be applied, and leaving it would retry the same files on
  // every later launch.
  if ready == [false, false, false] {
    return Ok(());
  }
  if ready.contains(&false) {
    return Err(());
  }
  let key = staged_key(&updates)?;
  let payload = read_limited(&payload_path, PAYLOAD_LIMIT)?;
  let signature = read_limited(&signature_path, 64)?;
  let signature: [u8; 64] = signature.try_into().map_err(|_| ())?;
  if !verify_bytes(&key, &payload, &signature) {
    return Err(());
  }
  let parsed = parse_payload(&payload).map_err(|_| ())?;
  let manifest = read_bundle(resources)?;
  if version_parts(&manifest.version).is_err() {
    return Err(());
  }
  let identifier = installed_identifier(&manifest).map_err(|_| ())?;
  if parsed.identifier != identifier {
    return Err(());
  }
  if version_cmp(&parsed.version, &manifest.version)? != Ordering::Greater {
    return Err(());
  }
  replace_app(resources, &parsed.files)?;
  if write_manifest_fields(resources, &parsed.version, &parsed.entry).is_err() {
    rollback_app(resources);
    return Err(());
  }
  let _ = remove_any(&resources.join(".app.previous"));
  delete_stage(resources);
  Ok(())
}

fn publish_stage(
  resources: &Path,
  payload: &[u8],
  signature: &[u8; 64],
  key: &[u8; 32],
  installed_version: &str,
  payload_version: &str,
) -> Result<(), Failure> {
  let _guard = lock_stage(resources).map_err(|_| INVALID_PAYLOAD)?;
  recover_stage(resources).map_err(|_| INVALID_PAYLOAD)?;
  // The feed was compared before this lock. Read the staged header again
  // so a payload published in between is not replaced by an older one.
  let floor = version_floor(installed_version, resources);
  if version_cmp(payload_version, &floor).map_err(|()| INVALID_PAYLOAD)?
    != Ordering::Greater
  {
    return Err(INVALID_PAYLOAD);
  }
  let pending = resources.join(".updates.pending");
  fs::create_dir(&pending).map_err(|_| INVALID_PAYLOAD)?;
  let result = (|| {
    fs::write(pending.join("payload"), payload)?;
    fs::write(pending.join("signature"), signature)?;
    fs::write(pending.join("public-key"), key)?;
    commit_stage(resources, &pending)
  })();
  if result.is_err() {
    let _ = remove_any(&pending);
  }
  result.map_err(|_| INVALID_PAYLOAD)
}

// Keep the lock file across launches. Removing it while another process is
// waiting would allow two different files to serve as the lock.
fn lock_stage(resources: &Path) -> std::io::Result<File> {
  let file = File::options()
    .read(true)
    .write(true)
    .create(true)
    .truncate(false)
    .open(resources.join(".updates.lock"))?;
  file.lock()?;
  Ok(file)
}

fn recover_stage(resources: &Path) -> Result<(), ()> {
  let previous = resources.join(".updates.previous");
  let active = resources.join("Updates");
  if previous.exists() {
    if active.exists() {
      remove_any(&previous)?;
    } else {
      fs::rename(&previous, &active).map_err(|_| ())?;
    }
  }
  remove_any(&resources.join(".updates.pending"))
}

fn commit_stage(resources: &Path, pending: &Path) -> std::io::Result<()> {
  let active = resources.join("Updates");
  let previous = resources.join(".updates.previous");
  let replacing = active.try_exists()?;
  if replacing {
    fs::rename(&active, &previous)?;
  }
  if let Err(error) = fs::rename(pending, &active) {
    if replacing {
      fs::rename(&previous, &active)?;
    }
    return Err(error);
  }
  // Publication succeeded. A leftover backup is cleaned on the next launch.
  if replacing {
    let _ = remove_any(&previous);
  }
  Ok(())
}

fn delete_stage(resources: &Path) {
  let updates = resources.join("Updates");
  for name in [
    "payload",
    "signature",
    "public-key",
    "payload.partial",
    "signature.partial",
    "public-key.partial",
  ] {
    let _ = fs::remove_file(updates.join(name));
  }
  let _ = fs::remove_dir(&updates);
}

fn replace_app(resources: &Path, files: &[PayloadFile]) -> Result<(), ()> {
  heal_app_dir(resources);
  let app = resources.join("app");
  let staging = resources.join(".app.updating");
  let backup = resources.join(".app.previous");
  remove_any(&staging)?;
  if backup.exists() {
    remove_any(&backup)?;
  }
  if let Err(error) = write_tree(&staging, files) {
    let _ = remove_any(&staging);
    return Err(error);
  }
  if app.exists() {
    fs::rename(&app, &backup).map_err(|_| ())?;
  }
  if fs::rename(&staging, &app).is_err() {
    let _ = fs::rename(&backup, &app);
    let _ = remove_any(&staging);
    return Err(());
  }
  Ok(())
}

fn write_tree(root: &Path, files: &[PayloadFile]) -> Result<(), ()> {
  fs::create_dir_all(root).map_err(|_| ())?;
  for file in files {
    let dest = push_relative(root, &file.path)?;
    if let Some(parent) = dest.parent() {
      fs::create_dir_all(parent).map_err(|_| ())?;
    }
    fs::write(&dest, &file.bytes).map_err(|_| ())?;
  }
  Ok(())
}

fn write_manifest_fields(
  resources: &Path,
  version: &str,
  entry: &str,
) -> Result<(), ()> {
  let path = resources.join("yuzuko.bundle.json");
  let text = fs::read_to_string(&path).map_err(|_| ())?;
  let mut value: serde_json::Value =
    serde_json::from_str(&text).map_err(|_| ())?;
  let object = value.as_object_mut().ok_or(())?;
  object.insert(
    "version".to_string(),
    serde_json::Value::String(version.to_string()),
  );
  object.insert(
    "entry".to_string(),
    serde_json::Value::String(entry.to_string()),
  );
  let next = serde_json::to_string_pretty(&value).map_err(|_| ())?;
  let partial = resources.join("yuzuko.bundle.json.partial");
  fs::write(&partial, next).map_err(|_| ())?;
  fs::rename(&partial, &path).map_err(|_| ())?;
  Ok(())
}

fn heal_app_dir(resources: &Path) {
  let app = resources.join("app");
  let backup = resources.join(".app.previous");
  if !app.exists() && backup.exists() {
    let _ = fs::rename(&backup, &app);
  }
}

fn rollback_app(resources: &Path) {
  let app = resources.join("app");
  let backup = resources.join(".app.previous");
  if !backup.exists() {
    return;
  }
  let _ = remove_any(&app);
  let _ = fs::rename(&backup, &app);
}

fn remove_any(path: &Path) -> Result<(), ()> {
  let Ok(meta) = fs::symlink_metadata(path) else {
    return Ok(());
  };
  let result = if meta.file_type().is_dir() {
    fs::remove_dir_all(path)
  } else {
    fs::remove_file(path)
  };
  result.map_err(|_| ())
}

fn read_limited(path: &Path, max: usize) -> Result<Vec<u8>, ()> {
  let file = File::open(path).map_err(|_| ())?;
  let max_len = u64::try_from(max).map_err(|_| ())?;
  if file.metadata().map_err(|_| ())?.len() > max_len {
    return Err(());
  }
  let mut bytes = Vec::new();
  file
    .take(max_len.saturating_add(1))
    .read_to_end(&mut bytes)
    .map_err(|_| ())?;
  if bytes.len() > max {
    return Err(());
  }
  Ok(bytes)
}

fn http_get(url_text: &str, max: usize) -> Result<Vec<u8>, Failure> {
  let url = url::Url::parse(url_text).map_err(|_| DOWNLOAD_FAILED)?;
  let host = url.host_str().ok_or(DOWNLOAD_FAILED)?.to_string();
  let port = url.port_or_known_default().ok_or(DOWNLOAD_FAILED)?;
  if yuzuko_core::check_net(&host, port).is_err() {
    return Err(NET_DENIED);
  }
  let deadline = Instant::now() + TIMEOUT;
  let stream = tcp_connect(&host, port, deadline)?;
  let response = match url.scheme() {
    "http" => exchange(stream, &url, max),
    "https" => {
      let stream = tls_handshake(stream, &host)?;
      exchange(stream, &url, max)
    }
    _ => Err(DOWNLOAD_FAILED),
  }?;
  remaining(deadline).map_err(|_| DOWNLOAD_FAILED)?;
  Ok(response)
}

/// Connects only to resolved addresses the net policy allows.
///
/// The feed names the payload URL, so its host can resolve to a loopback or
/// private address. Each such address is checked again, as `fetch` does.
fn tcp_connect(
  host: &str,
  port: u16,
  deadline: Instant,
) -> Result<DeadlineStream, Failure> {
  let addresses = resolve_before(host, port, deadline)?;
  let addresses = yuzuko_core::retain_resolved_addresses(addresses)
    .map_err(|_| NET_DENIED)?;
  for address in addresses {
    let timeout = remaining(deadline).map_err(|_| DOWNLOAD_FAILED)?;
    if let Ok(stream) = TcpStream::connect_timeout(&address, timeout) {
      return Ok(DeadlineStream { stream, deadline });
    }
  }
  Err(DOWNLOAD_FAILED)
}

fn remaining(deadline: Instant) -> std::io::Result<Duration> {
  deadline
    .checked_duration_since(Instant::now())
    .filter(|d| !d.is_zero())
    .ok_or_else(|| std::io::ErrorKind::TimedOut.into())
}

// getaddrinfo has no deadline. Keep at most one lookup running and one
// queued, even if an OS resolver stops responding.
fn resolve_before(
  host: &str,
  port: u16,
  deadline: Instant,
) -> Result<Vec<std::net::SocketAddr>, Failure> {
  // Literal addresses require no resolver thread or DNS queue slot.
  if let Ok(address) = host
    .trim_start_matches('[')
    .trim_end_matches(']')
    .parse::<std::net::IpAddr>()
  {
    return Ok(vec![std::net::SocketAddr::new(address, port)]);
  }
  use std::sync::mpsc;
  type Lookup = (
    String,
    u16,
    mpsc::Sender<std::io::Result<Vec<std::net::SocketAddr>>>,
  );
  static RESOLVER: OnceLock<mpsc::SyncSender<Lookup>> = OnceLock::new();
  let worker = RESOLVER.get_or_init(|| {
    let (tx, rx) = mpsc::sync_channel::<Lookup>(1);
    let _ = std::thread::Builder::new()
      .name("yuzuko-update-dns".into())
      .spawn(move || {
        for (host, port, reply) in rx {
          let result = yuzuko_core::with_env(|| {
            (host.as_str(), port)
              .to_socket_addrs()
              .map(Iterator::collect)
          });
          let _ = reply.send(result);
        }
      });
    tx
  });
  let (tx, rx) = mpsc::channel();
  worker
    .try_send((host.to_owned(), port, tx))
    .map_err(|_| DOWNLOAD_FAILED)?;
  rx.recv_timeout(remaining(deadline).map_err(|_| DOWNLOAD_FAILED)?)
    .map_err(|_| DOWNLOAD_FAILED)?
    .map_err(|_| DOWNLOAD_FAILED)
}

struct DeadlineStream {
  stream: TcpStream,
  deadline: Instant,
}

impl Read for DeadlineStream {
  fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
    self
      .stream
      .set_read_timeout(Some(remaining(self.deadline)?))?;
    self.stream.read(buf)
  }
}

impl Write for DeadlineStream {
  fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
    self
      .stream
      .set_write_timeout(Some(remaining(self.deadline)?))?;
    self.stream.write(buf)
  }

  fn flush(&mut self) -> std::io::Result<()> {
    self.stream.flush()
  }
}

fn tls_handshake(
  stream: DeadlineStream,
  host: &str,
) -> Result<
  rustls::StreamOwned<rustls::ClientConnection, DeadlineStream>,
  Failure,
> {
  let name = rustls::pki_types::ServerName::try_from(host)
    .map_err(|_| DOWNLOAD_FAILED)?
    .to_owned();
  let connection = rustls::ClientConnection::new(tls_config()?, name)
    .map_err(|_| DOWNLOAD_FAILED)?;
  Ok(rustls::StreamOwned::new(connection, stream))
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, Failure> {
  static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
  if let Some(config) = CONFIG.get() {
    return Ok(Arc::clone(config));
  }
  let roots = rustls::RootCertStore {
    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
  };
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let config = rustls::ClientConfig::builder_with_provider(provider)
    .with_safe_default_protocol_versions()
    .map_err(|_| DOWNLOAD_FAILED)?
    .with_root_certificates(roots)
    .with_no_client_auth();
  let config = Arc::new(config);
  Ok(Arc::clone(CONFIG.get_or_init(|| config)))
}

fn exchange(
  mut stream: impl Read + Write,
  url: &url::Url,
  max: usize,
) -> Result<Vec<u8>, Failure> {
  let host = host_header(url)?;
  let target = request_target(url);
  let request = format!(
    "GET {target} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Yuzuko\r\nAccept: */*\r\nConnection: close\r\n\r\n"
  );
  stream
    .write_all(request.as_bytes())
    .map_err(|_| DOWNLOAD_FAILED)?;
  stream.flush().map_err(|_| DOWNLOAD_FAILED)?;
  read_response(&mut stream, max)
}

fn host_header(url: &url::Url) -> Result<String, Failure> {
  let host = match url.host() {
    Some(url::Host::Domain(domain)) => domain.to_string(),
    Some(url::Host::Ipv4(address)) => address.to_string(),
    Some(url::Host::Ipv6(address)) => format!("[{address}]"),
    None => return Err(DOWNLOAD_FAILED),
  };
  Ok(match url.port() {
    Some(port) => format!("{host}:{port}"),
    None => host,
  })
}

fn request_target(url: &url::Url) -> String {
  let path = if url.path().is_empty() {
    "/"
  } else {
    url.path()
  };
  match url.query() {
    Some(query) if !query.is_empty() => format!("{path}?{query}"),
    _ => path.to_string(),
  }
}

fn read_response(
  stream: &mut impl Read,
  max: usize,
) -> Result<Vec<u8>, Failure> {
  let mut raw = Vec::new();
  let mut chunk = [0u8; 8192];
  let (start, code, content_length) = loop {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut response = httparse::Response::new(&mut headers);
    match response.parse(&raw).map_err(|_| DOWNLOAD_FAILED)? {
      httparse::Status::Complete(start) => {
        let content_length = update_body_length(response.headers)?;
        break (start, response.code, content_length);
      }
      httparse::Status::Partial if raw.len() > HEADER_LIMIT => {
        return Err(DOWNLOAD_FAILED);
      }
      httparse::Status::Partial => {}
    }
    let count = read_some(stream, &mut chunk).map_err(|()| DOWNLOAD_FAILED)?;
    if count == 0 {
      return Err(DOWNLOAD_FAILED);
    }
    raw.extend_from_slice(&chunk[..count]);
  };
  if start > HEADER_LIMIT || code != Some(200) {
    return Err(DOWNLOAD_FAILED);
  }
  let mut body = raw[start..].to_vec();
  if let Some(len) = content_length {
    let len = usize::try_from(len).map_err(|_| DOWNLOAD_FAILED)?;
    if len > max {
      return Err(DOWNLOAD_FAILED);
    }
    while body.len() < len {
      let count =
        read_some(stream, &mut chunk).map_err(|()| DOWNLOAD_FAILED)?;
      if count == 0 {
        return Err(TRUNCATED);
      }
      let need = len - body.len();
      body.extend_from_slice(&chunk[..count.min(need)]);
    }
    body.truncate(len);
    return Ok(body);
  }
  loop {
    if body.len() > max {
      return Err(DOWNLOAD_FAILED);
    }
    let count = read_some(stream, &mut chunk).map_err(|()| DOWNLOAD_FAILED)?;
    if count == 0 {
      break;
    }
    body.extend_from_slice(&chunk[..count]);
  }
  if body.len() > max {
    return Err(DOWNLOAD_FAILED);
  }
  Ok(body)
}

/// The `Content-Length` of an update response. A repeated length, a value
/// that is not digits, and a chunked transfer coding fail the download.
fn update_body_length(
  headers: &[httparse::Header<'_>],
) -> Result<Option<u64>, Failure> {
  let mut content_length = None;
  for header in headers {
    let value = std::str::from_utf8(header.value)
      .map_err(|_| DOWNLOAD_FAILED)?
      .trim();
    if header.name.eq_ignore_ascii_case("content-length") {
      if content_length.is_some()
        || value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
      {
        return Err(DOWNLOAD_FAILED);
      }
      content_length = Some(value.parse().map_err(|_| DOWNLOAD_FAILED)?);
    } else if header.name.eq_ignore_ascii_case("transfer-encoding")
      && value.to_ascii_lowercase().contains("chunked")
    {
      return Err(DOWNLOAD_FAILED);
    }
  }
  Ok(content_length)
}

fn read_some(stream: &mut impl Read, buf: &mut [u8]) -> Result<usize, ()> {
  loop {
    match stream.read(buf) {
      Ok(count) => return Ok(count),
      Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
        continue;
      }
      Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
        return Ok(0);
      }
      Err(_) => return Err(()),
    }
  }
}

#[cfg(test)]
mod tests {
  use std::cmp::Ordering;
  use std::fs;
  use std::io::{Read, Write};
  use std::net::TcpListener;
  use std::path::{Path, PathBuf};
  use std::sync::atomic::{
    AtomicBool, AtomicUsize, Ordering as AtomicOrdering,
  };
  use std::sync::{Arc, Mutex};
  use std::time::Duration;

  use super::*;
  use base64::Engine;
  use base64::prelude::BASE64_STANDARD;
  use ed25519_dalek::Signer;
  use ed25519_dalek::SigningKey;

  fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
      "yuzuko-update-{name}-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
  }

  const ID: &str = "com.example.game";

  fn signing() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
  }

  fn encode_payload(
    version: &str,
    entry: &str,
    files: &[(&str, &[u8])],
  ) -> Vec<u8> {
    encode_identified(ID, version, entry, files)
  }

  fn encode_identified(
    identifier: &str,
    version: &str,
    entry: &str,
    files: &[(&str, &[u8])],
  ) -> Vec<u8> {
    let mut out = Vec::new();
    for line in [
      PAYLOAD_MAGIC,
      version,
      identifier,
      entry,
      &files.len().to_string(),
    ] {
      out.extend_from_slice(line.as_bytes());
      out.push(b'\n');
    }
    for (path, bytes) in files {
      out.extend_from_slice(path.as_bytes());
      out.push(b'\n');
      out.extend_from_slice(bytes.len().to_string().as_bytes());
      out.push(b'\n');
      out.extend_from_slice(bytes);
    }
    out
  }

  #[test]
  fn interrupted_publication_preserves_the_complete_old_stage() {
    let dir = temp_dir("stage-rollback");
    let active = dir.join("Updates");
    fs::create_dir(&active).unwrap();
    for name in ["payload", "signature", "public-key"] {
      fs::write(active.join(name), name).unwrap();
    }
    assert!(commit_stage(&dir, &dir.join("missing")).is_err());
    fs::rename(&active, dir.join(".updates.previous")).unwrap();
    recover_stage(&dir).unwrap();
    for name in ["payload", "signature", "public-key"] {
      assert_eq!(fs::read(active.join(name)).unwrap(), name.as_bytes());
    }
    fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn expired_update_deadline_applies_to_reads_and_writes() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.write_all(b"ready").unwrap();
    let mut stream = DeadlineStream {
      stream,
      deadline: Instant::now(),
    };
    assert_eq!(
      stream.read(&mut [0]).unwrap_err().kind(),
      std::io::ErrorKind::TimedOut
    );
    assert_eq!(
      stream.write(b"x").unwrap_err().kind(),
      std::io::ErrorKind::TimedOut
    );
  }

  #[test]
  fn version_order_matches_the_numeric_rules() {
    assert_eq!(version_cmp("1.0", "1.0.0").unwrap(), Ordering::Equal);
    assert_eq!(version_cmp("1.10", "1.9").unwrap(), Ordering::Greater);
    assert_eq!(version_cmp("1.0.1", "1.0").unwrap(), Ordering::Greater);
    assert_eq!(version_cmp("01.2", "1.2.0").unwrap(), Ordering::Equal);
    assert_eq!(version_cmp("2", "1.9.9").unwrap(), Ordering::Greater);
    assert!(version_cmp("1..0", "1.0").is_err());
    assert!(version_cmp("1.a", "1.0").is_err());
    assert!(version_cmp("-1", "1").is_err());
    assert!(version_cmp("", "0").is_err());
    assert!(!version_is_ordered("1.0.0-beta"));
    assert!(version_is_ordered("0.0.0"));
  }

  #[test]
  fn standard_base64_rejects_other_alphabets() {
    assert_eq!(decode_standard("YQ==").unwrap(), b"a");
    assert!(decode_standard("YQ").is_err());
    assert!(decode_standard("YQ===").is_err());
    assert!(decode_standard("_-wgVQA=").is_err());
    assert!(decode_standard("YQ==\n").is_err());
    assert!(decode_public_key(&BASE64_STANDARD.encode([0u8; 32])).is_err());
    let public = signing().verifying_key().to_bytes();
    assert_eq!(
      decode_public_key(&BASE64_STANDARD.encode(public)).unwrap(),
      public
    );
  }

  #[test]
  fn feed_and_payload_urls_stay_under_the_base() {
    assert_eq!(
      feed_url("https://releases.example.com/my-game").unwrap(),
      "https://releases.example.com/my-game/feed.json"
    );
    assert_eq!(
      feed_url("http://127.0.0.1:9/game/").unwrap(),
      "http://127.0.0.1:9/game/feed.json"
    );
    assert_eq!(
      feed_url("http://127.0.0.1:9/game?x=1#frag").unwrap(),
      "http://127.0.0.1:9/game/feed.json"
    );
    assert_eq!(
      payload_url("http://127.0.0.1:9/game", "builds/1.1.0.yuzuko").unwrap(),
      "http://127.0.0.1:9/game/builds/1.1.0.yuzuko"
    );
    assert!(payload_url("http://127.0.0.1:9/game", "../x").is_err());
    assert!(payload_url("http://127.0.0.1:9/game", "/abs").is_err());
    assert!(payload_url("http://127.0.0.1:9/game", "https://evil/x").is_err());
  }

  #[test]
  fn absolute_http_accepts_only_a_hosted_http_url() {
    assert!(absolute_http("https://releases.example.com/my-game"));
    assert!(absolute_http("http://127.0.0.1:9/game?x=1#frag"));
    assert!(absolute_http("http://user:pass@127.0.0.1:9/game"));
    assert!(!absolute_http("file:///tmp"));
    assert!(!absolute_http("https://"));
    assert!(!absolute_http("/game"));
    assert!(!absolute_http(""));
  }

  #[test]
  fn read_response_parses_the_head_with_httparse() {
    let read =
      |bytes: &[u8]| read_response(&mut std::io::Cursor::new(bytes), 64);
    assert_eq!(
      read(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhiXX").unwrap(),
      b"hi"
    );
    assert_eq!(read(b"HTTP/1.0 200 OK\r\n\r\nall").unwrap(), b"all");
    for bad in [
      &b"HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\nhi"[..],
      b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nhi",
      b"HTTP/1.1 2000 OK\r\n\r\n",
      b"HTTP/1.1 404 200\r\n\r\n",
      b"HTTP/1.1 200 OK\r\nBad Name: x\r\n\r\n",
      b"HTTP/1.1 200 OK\r\n",
    ] {
      assert!(read(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
  }

  #[test]
  fn payload_framing_rejects_a_path_that_escapes() {
    let good =
      encode_payload("1.1.0", "src/main.ts", &[("src/main.ts", b"hi")]);
    let parsed = parse_payload(&good).unwrap();
    assert_eq!(parsed.version, "1.1.0");
    assert_eq!(parsed.identifier, ID);
    assert_eq!(parsed.files.len(), 1);
    let mut legacy = b"YUZUKO1\n".to_vec();
    legacy.extend_from_slice(&good["YUZUKO2\n".len()..]);
    assert!(parse_payload(&legacy).is_err());
    assert!(
      parse_payload(&encode_identified(
        "com",
        "1.1.0",
        "src/main.ts",
        &[("src/main.ts", b"hi")],
      ))
      .is_err()
    );
    let escaped = encode_payload(
      "1.1.0",
      "../yuzuko.update-key",
      &[("../yuzuko.update-key", b"no")],
    );
    assert!(parse_payload(&escaped).is_err());
    for path in [
      ".. /key",
      "a/... /key",
      "a/.../key",
      "a/b./c",
      "a/b /c",
      ".",
    ] {
      assert!(!relative_path_ok(path), "{path}");
      let trimmed = encode_payload("1.1.0", "main.ts", &[(path, b"no")]);
      assert!(parse_payload(&trimmed).is_err(), "{path}");
    }
    assert!(relative_path_ok("a/.hidden/b.txt"));
    let mut extra = good.clone();
    extra.push(b'x');
    assert!(parse_payload(&extra).is_err());
  }

  #[test]
  fn signature_uses_the_passed_key() {
    let key = signing();
    let public = key.verifying_key().to_bytes();
    let payload = encode_payload("1.2.0", "a.js", &[("a.js", b"next")]);
    let signature = Signer::try_sign(&key, &payload).unwrap().to_bytes();
    assert!(verify_bytes(&public, &payload, &signature));
    let mut bad = signature;
    bad[0] ^= 0xff;
    assert!(!verify_bytes(&public, &payload, &bad));
  }

  fn write_bundle(dir: &Path, version: &str) {
    fs::write(
      dir.join("yuzuko.bundle.json"),
      format!(
        r#"{{"name":"Game","identifier":"{ID}","version":"{version}","entry":"src/main.ts"}}"#
      ),
    )
    .unwrap();
  }

  fn stage_files(
    dir: &Path,
    payload: &[u8],
    signature: &[u8],
    key: Option<&[u8]>,
  ) {
    fs::create_dir_all(dir.join("Updates")).unwrap();
    fs::write(dir.join("Updates/payload"), payload).unwrap();
    fs::write(dir.join("Updates/signature"), signature).unwrap();
    let key_path = dir.join("Updates/public-key");
    match key {
      Some(key) => fs::write(key_path, key).unwrap(),
      None => {
        let _ = fs::remove_file(key_path);
      }
    }
  }

  #[test]
  fn apply_keeps_the_previous_tree_when_the_stage_is_bad() {
    let dir = temp_dir("apply-bad");
    let key = signing().verifying_key().to_bytes();
    // A leftover package file is not the trust anchor.
    fs::write(dir.join("yuzuko.update-key"), key).unwrap();
    write_bundle(&dir, "1.0.0");
    fs::create_dir_all(dir.join("app/src")).unwrap();
    fs::write(dir.join("app/src/main.ts"), "token-old\n").unwrap();
    let payload = encode_payload(
      "1.1.0",
      "src/main.ts",
      &[("src/main.ts", b"token-new\n")],
    );
    let signature = Signer::try_sign(&signing(), &payload).unwrap().to_bytes();
    stage_files(&dir, &payload, &[9u8; 64], Some(&key));
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );
    assert!(!dir.join("Updates/payload").exists());
    assert!(!dir.join("Updates/public-key").exists());

    let older =
      encode_payload("0.9.0", "src/main.ts", &[("src/main.ts", b"older\n")]);
    let older_sig = Signer::try_sign(&signing(), &older).unwrap().to_bytes();
    stage_files(&dir, &older, &older_sig, Some(&key));
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );
    assert!(!dir.join("Updates/payload").exists());

    stage_files(&dir, &payload, &signature, None);
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );
    assert!(!dir.join("Updates/payload").exists());
    assert_eq!(fs::read(dir.join("yuzuko.update-key")).unwrap(), key);

    let other = SigningKey::from_bytes(&[9u8; 32])
      .verifying_key()
      .to_bytes();
    stage_files(&dir, &payload, &signature, Some(&other));
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );

    stage_files(&dir, &payload, &signature, Some(&key));
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-new\n"
    );
    assert!(!dir.join("app/src/old.js").exists());
    let manifest = fs::read_to_string(dir.join("yuzuko.bundle.json")).unwrap();
    assert!(manifest.contains("1.1.0"), "{manifest}");
    assert!(manifest.contains(ID), "{manifest}");
    assert!(manifest.contains("src/main.ts"), "{manifest}");
    assert!(!dir.join("Updates/payload").exists());
    assert!(!dir.join("Updates/public-key").exists());
    assert_eq!(fs::read(dir.join("yuzuko.update-key")).unwrap(), key);
  }

  #[test]
  fn apply_drops_an_incomplete_stage() {
    let dir = temp_dir("apply-incomplete");
    fs::write(
      dir.join("yuzuko.bundle.json"),
      r#"{"name":"Game","version":"1.0.0","entry":"src/main.ts"}"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join("app/src")).unwrap();
    fs::write(dir.join("app/src/main.ts"), "token-old\n").unwrap();

    for name in ["payload", "signature", "public-key"] {
      fs::create_dir_all(dir.join("Updates")).unwrap();
      fs::write(dir.join("Updates").join(name), b"partial").unwrap();
      apply_pending(&dir);
      assert_eq!(
        fs::read(dir.join("app/src/main.ts")).unwrap(),
        b"token-old\n",
        "{name}"
      );
      assert!(!dir.join("Updates").exists(), "{name}");
    }

    fs::create_dir_all(dir.join("Updates")).unwrap();
    apply_pending(&dir);
    assert!(dir.join("Updates").is_dir());
    assert!(!dir.join("Updates/payload").exists());
    assert!(!dir.join("Updates/signature").exists());
    assert!(!dir.join("Updates/public-key").exists());
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );
  }

  #[test]
  fn directory_bundles_omit_a_trust_anchor_file() {
    let dir = temp_dir("anchor-layout");
    fs::write(dir.join("main.ts"), "console.log(\"anchor\");\n").unwrap();
    fs::write(dir.join("runtime"), b"not-a-real-binary").unwrap();
    fs::write(
      dir.join("yuzuko.json"),
      r#"{
          "name": "Anchor",
          "version": "1.2.0"
        }"#,
    )
    .unwrap();
    let config =
      crate::bundle::config::load_package(&dir.join("main.ts"), None).unwrap();
    for (target, output) in [
      (crate::bundle::package::Target::Linux, dir.join("linux-app")),
      (
        crate::bundle::package::Target::Windows,
        dir.join("windows-app"),
      ),
    ] {
      crate::bundle::package::package(
        &config,
        target,
        &dir.join("runtime"),
        &output,
      )
      .unwrap();
      assert!(!output.join("yuzuko.update-key").exists());
      assert!(output.join("yuzuko.bundle.json").is_file());
      assert!(output.join("app/main.ts").is_file());
    }
    assert!(output_absent(
      &dir,
      r#"{"name":"Anchor","version":"1.0.0-beta"}"#
    ));
  }

  fn output_absent(dir: &Path, config: &str) -> bool {
    fs::write(dir.join("yuzuko.json"), config).unwrap();
    let missing = dir.join("should-not-exist");
    let error = crate::bundle::config::load_package(&dir.join("main.ts"), None)
      .unwrap_err();
    !missing.exists() && !error.to_string().is_empty()
  }

  #[test]
  fn package_rejects_a_bad_version_and_a_bad_public_key() {
    let dir = temp_dir("reject-config");
    fs::write(dir.join("main.ts"), "console.log(1);\n").unwrap();
    fs::write(
      dir.join("yuzuko.json"),
      "{\"name\":\"Bad\",\"version\":\"1.0.0-beta\"}\n",
    )
    .unwrap();
    let error = crate::bundle::config::load_package(&dir.join("main.ts"), None)
      .unwrap_err();
    assert!(error.to_string().contains("dot-separated"), "{error}");
    fs::write(
      dir.join("yuzuko.json"),
      "{\"name\":\"Bad\",\"release\":{\"baseUrl\":\"https://example.invalid/app\"}}\n",
    )
    .unwrap();
    let error = crate::bundle::config::load_package(&dir.join("main.ts"), None)
      .unwrap_err();
    assert!(error.to_string().contains("unknown field"), "{error}");
    assert!(error.to_string().contains("release"), "{error}");
  }

  struct Serve {
    port: u16,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
  }

  impl Drop for Serve {
    fn drop(&mut self) {
      self.stop.store(true, AtomicOrdering::SeqCst);
      let _ = TcpStream::connect(("127.0.0.1", self.port));
      if let Some(thread) = self.thread.take() {
        let _ = thread.join();
      }
    }
  }

  fn serve(handler: impl Fn(&mut TcpStream, &str) + Send + 'static) -> Serve {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let hits_thread = Arc::clone(&hits);
    let stop_thread = Arc::clone(&stop);
    let thread = std::thread::spawn(move || {
      loop {
        if stop_thread.load(AtomicOrdering::SeqCst) {
          break;
        }
        let Ok((mut stream, _)) = listener.accept() else {
          break;
        };
        if stop_thread.load(AtomicOrdering::SeqCst) {
          break;
        }
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
          match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
              buf.extend_from_slice(&chunk[..count]);
              if buf.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
              }
            }
            Err(_) => break,
          }
          if buf.len() > 8192 {
            break;
          }
        }
        let text = String::from_utf8_lossy(&buf);
        let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
        if !path.is_empty() {
          hits_thread.fetch_add(1, AtomicOrdering::SeqCst);
        }
        handler(&mut stream, &path);
      }
    });
    Serve {
      port,
      hits,
      stop,
      thread: Some(thread),
    }
  }

  fn ok_response(body: &[u8]) -> Vec<u8> {
    let mut response = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
      body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
  }

  #[test]
  fn http_get_rejects_a_bad_status_a_short_body_and_chunking() {
    let server = serve(|stream, path| {
      let response = match path {
        "/ok" => ok_response(b"hello"),
        "/short" => b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nhi".to_vec(),
        "/status" => b"HTTP/1.1 500 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        "/chunked" => b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n0\r\n\r\n".to_vec(),
        "/drop" => {
          let _ = stream.shutdown(std::net::Shutdown::Both);
          return;
        }
        _ => ok_response(b""),
      };
      let _ = stream.write_all(&response);
    });
    let base = format!("http://127.0.0.1:{}", server.port);
    assert_eq!(http_get(&format!("{base}/ok"), 100).unwrap(), b"hello");
    assert_eq!(
      http_get(&format!("{base}/short"), 100).unwrap_err(),
      TRUNCATED
    );
    assert_eq!(
      http_get(&format!("{base}/status"), 100).unwrap_err(),
      DOWNLOAD_FAILED
    );
    assert_eq!(
      http_get(&format!("{base}/chunked"), 100).unwrap_err(),
      DOWNLOAD_FAILED
    );
    assert_eq!(
      http_get(&format!("{base}/drop"), 100).unwrap_err(),
      DOWNLOAD_FAILED
    );
  }

  #[test]
  fn https_to_a_plain_socket_fails_closed() {
    let server = serve(|stream, _path| {
      let _ = stream.shutdown(std::net::Shutdown::Both);
    });
    let error =
      http_get(&format!("https://127.0.0.1:{}/feed.json", server.port), 100)
        .unwrap_err();
    assert_eq!(error, DOWNLOAD_FAILED);
  }

  #[test]
  fn check_does_not_connect_without_a_feed_or_a_key() {
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&hits);
    let server = serve(move |stream, path| {
      seen.fetch_add(1, AtomicOrdering::SeqCst);
      let body = if path.ends_with("/feed.json") {
        br#"{"version":"9.0.0","payload":"a.js","signature":"aaaa"}"#.to_vec()
      } else {
        b"no".to_vec()
      };
      let _ = stream.write_all(&ok_response(&body));
    });
    let dir = temp_dir("no-connect");
    let key = signing().verifying_key().to_bytes();
    fs::write(
      dir.join("yuzuko.bundle.json"),
      r#"{"name":"Game","version":"1.0.0","entry":"main.ts"}"#,
    )
    .unwrap();
    let error = stage_update(&dir, Some(key), None).unwrap_err();
    assert_eq!(error, NO_FEED);
    assert_eq!(server.hits.load(AtomicOrdering::SeqCst), 0);

    let error = stage_update(
      &dir,
      None,
      Some(&format!("http://127.0.0.1:{}/game", server.port)),
    )
    .unwrap_err();
    assert_eq!(error, NO_ANCHOR);
    assert_eq!(server.hits.load(AtomicOrdering::SeqCst), 0);
    assert_eq!(hits.load(AtomicOrdering::SeqCst), 0);
    let _ = server;
  }

  #[test]
  fn download_stages_only_a_verified_newer_payload() {
    let key = signing();
    let public = key.verifying_key().to_bytes();
    let payload = encode_payload(
      "1.1.0",
      "src/main.ts",
      &[("src/main.ts", b"token-new\n")],
    );
    let signature = Signer::try_sign(&key, &payload).unwrap().to_bytes();
    let signature_b64 = BASE64_STANDARD.encode(signature);
    let mode = Arc::new(Mutex::new("older"));
    let mode_thread = Arc::clone(&mode);
    let payload_thread = payload.clone();
    let server = serve(move |stream, path| {
      let mode = mode_thread.lock().unwrap().to_string();
      if mode == "drop" {
        let _ = stream.shutdown(std::net::Shutdown::Both);
        return;
      }
      if path.ends_with("/feed.json") {
        let body = match mode.as_str() {
          "older" => format!(
            r#"{{"version":"0.9.0","payload":"builds/app.yuzuko","signature":"{signature_b64}"}}"#
          ),
          "missing" => {
            r#"{"version":"9.0.0","payload":"builds/app.yuzuko"}"#.to_string()
          }
          "bad" => format!(
            r#"{{"version":"1.1.0","payload":"builds/app.yuzuko","signature":"{}"}}"#,
            BASE64_STANDARD.encode([9u8; 64])
          ),
          "truncate" | "newer" => format!(
            r#"{{"version":"1.1.0","payload":"builds/app.yuzuko","signature":"{signature_b64}"}}"#
          ),
          _ => "{}".to_string(),
        };
        let _ = stream.write_all(&ok_response(body.as_bytes()));
        return;
      }
      if mode == "truncate" {
        let mut response = format!(
          "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
          payload_thread.len() + 40
        )
        .into_bytes();
        response.extend_from_slice(&payload_thread);
        let _ = stream.write_all(&response);
        return;
      }
      let _ = stream.write_all(&ok_response(&payload_thread));
    });
    let dir = temp_dir("stage");
    fs::create_dir_all(dir.join("app/src")).unwrap();
    fs::write(dir.join("app/src/main.ts"), "token-old\n").unwrap();
    let base = format!("http://127.0.0.1:{}/game", server.port);
    write_bundle(&dir, "1.0.0");

    assert_eq!(stage_update(&dir, Some(public), Some(&base)).unwrap(), None);
    assert!(!dir.join("Updates/payload").exists());

    *mode.lock().unwrap() = "missing";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base)).unwrap_err(),
      INVALID_FEED
    );
    assert!(!dir.join("Updates/payload").exists());

    *mode.lock().unwrap() = "bad";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base)).unwrap_err(),
      BAD_SIGNATURE
    );
    assert!(!dir.join("Updates/payload").exists());

    *mode.lock().unwrap() = "drop";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base)).unwrap_err(),
      DOWNLOAD_FAILED
    );
    assert!(!dir.join("Updates/payload").exists());

    *mode.lock().unwrap() = "truncate";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base)).unwrap_err(),
      TRUNCATED
    );
    assert!(!dir.join("Updates/payload").exists());
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );

    *mode.lock().unwrap() = "newer";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base))
        .unwrap()
        .as_deref(),
      Some("1.1.0")
    );
    assert_eq!(stage_update(&dir, Some(public), Some(&base)).unwrap(), None);
    assert_eq!(fs::read(dir.join("Updates/payload")).unwrap(), payload);
    assert_eq!(fs::read(dir.join("Updates/signature")).unwrap(), signature);
    assert_eq!(fs::read(dir.join("Updates/public-key")).unwrap(), public);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-new\n"
    );
    assert!(!dir.join("Updates/payload").exists());
    assert!(!dir.join("Updates/public-key").exists());
  }

  #[test]
  fn a_rotated_key_replaces_the_staged_trust_anchor() {
    let first_key = signing();
    let first_public = first_key.verifying_key().to_bytes();
    let second_key = SigningKey::from_bytes(&[9u8; 32]);
    let second_public = second_key.verifying_key().to_bytes();
    let first_payload =
      encode_payload("1.1.0", "src/main.ts", &[("src/main.ts", b"one\n")]);
    let second_payload =
      encode_payload("1.2.0", "src/main.ts", &[("src/main.ts", b"two\n")]);
    let first_sig = Signer::try_sign(&first_key, &first_payload)
      .unwrap()
      .to_bytes();
    let second_sig = Signer::try_sign(&second_key, &second_payload)
      .unwrap()
      .to_bytes();
    let mode = Arc::new(Mutex::new("first"));
    let mode_thread = Arc::clone(&mode);
    let first_body = first_payload.clone();
    let second_body = second_payload.clone();
    let first_b64 = BASE64_STANDARD.encode(first_sig);
    let second_b64 = BASE64_STANDARD.encode(second_sig);
    let server = serve(move |stream, path| {
      let current = *mode_thread.lock().unwrap();
      let (version, name, signature, body): (&str, &str, &str, &[u8]) =
        if current == "first" {
          ("1.1.0", "builds/1.1.0.yuzuko", &first_b64, &first_body)
        } else {
          ("1.2.0", "builds/1.2.0.yuzuko", &second_b64, &second_body)
        };
      if path.ends_with("/feed.json") {
        let feed = format!(
          r#"{{"version":"{version}","payload":"{name}","signature":"{signature}"}}"#
        );
        let _ = stream.write_all(&ok_response(feed.as_bytes()));
      } else {
        let _ = stream.write_all(&ok_response(body));
      }
    });
    let dir = temp_dir("rotate");
    fs::create_dir_all(dir.join("app/src")).unwrap();
    fs::write(dir.join("app/src/main.ts"), "old\n").unwrap();
    fs::write(dir.join("yuzuko.update-key"), first_public).unwrap();
    let base = format!("http://127.0.0.1:{}/game", server.port);
    write_bundle(&dir, "1.0.0");

    assert_eq!(
      stage_update(&dir, None, Some(&base)).unwrap_err(),
      NO_ANCHOR
    );
    assert_eq!(server.hits.load(AtomicOrdering::SeqCst), 0);
    assert_eq!(
      stage_update(&dir, Some(first_public), Some(&base))
        .unwrap()
        .as_deref(),
      Some("1.1.0")
    );
    assert_eq!(
      fs::read(dir.join("Updates/public-key")).unwrap(),
      first_public
    );
    // The staged 1.1.0 is the floor, so this equal feed is not downloaded.
    assert_eq!(
      stage_update(&dir, Some(second_public), Some(&base)).unwrap(),
      None
    );
    assert_eq!(
      fs::read(dir.join("Updates/public-key")).unwrap(),
      first_public
    );
    assert_eq!(
      fs::read(dir.join("Updates/payload")).unwrap(),
      first_payload
    );

    *mode.lock().unwrap() = "second";
    assert_eq!(
      stage_update(&dir, Some(second_public), Some(&base))
        .unwrap()
        .as_deref(),
      Some("1.2.0")
    );
    assert_eq!(
      fs::read(dir.join("Updates/public-key")).unwrap(),
      second_public
    );
    assert_eq!(
      fs::read(dir.join("Updates/payload")).unwrap(),
      second_payload
    );
    apply_pending(&dir);
    assert_eq!(fs::read(dir.join("app/src/main.ts")).unwrap(), b"two\n");
    assert!(!dir.join("Updates/public-key").exists());
    assert_eq!(
      fs::read(dir.join("yuzuko.update-key")).unwrap(),
      first_public
    );
    let _ = server;
  }

  #[test]
  fn version_floor_uses_a_newer_staged_header() {
    let dir = temp_dir("floor");
    assert_eq!(version_floor("1.0.0", &dir), "1.0.0");
    let staged =
      encode_payload("1.5.0", "src/main.ts", &[("src/main.ts", b"staged\n")]);
    fs::create_dir_all(dir.join("Updates")).unwrap();
    fs::write(dir.join("Updates/payload"), &staged).unwrap();
    assert_eq!(version_floor("1.0.0", &dir), "1.5.0");
    fs::write(
      dir.join("Updates/payload"),
      encode_payload("0.9.0", "src/main.ts", &[("src/main.ts", b"old\n")]),
    )
    .unwrap();
    assert_eq!(version_floor("1.0.0", &dir), "1.0.0");
    fs::write(dir.join("Updates/payload"), b"YUZUKO1\n9.0.0\n").unwrap();
    assert_eq!(version_floor("1.0.0", &dir), "1.0.0");
    fs::write(dir.join("Updates/payload"), b"YUZUKO2\n").unwrap();
    assert_eq!(version_floor("1.0.0", &dir), "1.0.0");
    fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn an_older_feed_does_not_replace_a_newer_stage() {
    let key = signing();
    let public = key.verifying_key().to_bytes();
    let between =
      encode_payload("1.1.0", "src/main.ts", &[("src/main.ts", b"between\n")]);
    let ahead =
      encode_payload("1.6.0", "src/main.ts", &[("src/main.ts", b"ahead\n")]);
    let staged =
      encode_payload("1.5.0", "src/main.ts", &[("src/main.ts", b"staged\n")]);
    let between_sig = Signer::try_sign(&key, &between).unwrap().to_bytes();
    let ahead_sig = Signer::try_sign(&key, &ahead).unwrap().to_bytes();
    let between_b64 = BASE64_STANDARD.encode(between_sig);
    let ahead_b64 = BASE64_STANDARD.encode(ahead_sig);
    let mode = Arc::new(Mutex::new("between"));
    let mode_thread = Arc::clone(&mode);
    let between_body = between.clone();
    let ahead_body = ahead.clone();
    let server = serve(move |stream, path| {
      let current = mode_thread.lock().unwrap().to_string();
      let (version, signature, body): (&str, &str, &[u8]) =
        if current == "ahead" {
          ("1.6.0", &ahead_b64, &ahead_body)
        } else {
          ("1.1.0", &between_b64, &between_body)
        };
      if path.ends_with("/feed.json") {
        let feed = format!(
          r#"{{"version":"{version}","payload":"builds/app.yuzuko","signature":"{signature}"}}"#
        );
        let _ = stream.write_all(&ok_response(feed.as_bytes()));
      } else {
        let _ = stream.write_all(&ok_response(body));
      }
    });
    let dir = temp_dir("floor-stage");
    write_bundle(&dir, "1.0.0");
    fs::create_dir_all(dir.join("app/src")).unwrap();
    fs::write(dir.join("app/src/main.ts"), b"old\n").unwrap();
    stage_files(&dir, &staged, &[3u8; 64], Some(&public));
    let base = format!("http://127.0.0.1:{}/game", server.port);

    assert_eq!(stage_update(&dir, Some(public), Some(&base)).unwrap(), None);
    assert_eq!(fs::read(dir.join("Updates/payload")).unwrap(), staged);

    *mode.lock().unwrap() = "ahead";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base))
        .unwrap()
        .as_deref(),
      Some("1.6.0")
    );
    assert_eq!(fs::read(dir.join("Updates/payload")).unwrap(), ahead);

    fs::write(dir.join("Updates/payload"), b"not-a-payload").unwrap();
    *mode.lock().unwrap() = "between";
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base))
        .unwrap()
        .as_deref(),
      Some("1.1.0")
    );
    assert_eq!(fs::read(dir.join("Updates/payload")).unwrap(), between);
    let _ = server;
  }

  #[test]
  fn a_payload_for_another_application_is_refused() {
    let key = signing();
    let public = key.verifying_key().to_bytes();
    let foreign = encode_identified(
      "com.example.other",
      "1.6.0",
      "src/main.ts",
      &[("src/main.ts", b"foreign\n")],
    );
    assert_eq!(
      parse_payload(&foreign).unwrap().identifier,
      "com.example.other"
    );
    let signature = Signer::try_sign(&key, &foreign).unwrap().to_bytes();
    let signature_b64 = BASE64_STANDARD.encode(signature);
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&hits);
    let body = foreign.clone();
    let server = serve(move |stream, path| {
      seen.fetch_add(1, AtomicOrdering::SeqCst);
      let response = if path.ends_with("/feed.json") {
        format!(
          r#"{{"version":"1.6.0","payload":"builds/app.yuzuko","signature":"{signature_b64}"}}"#
        )
        .into_bytes()
      } else {
        body.clone()
      };
      let _ = stream.write_all(&ok_response(&response));
    });
    let base = format!("http://127.0.0.1:{}/game", server.port);

    let missing = temp_dir("missing-id");
    fs::write(
      missing.join("yuzuko.bundle.json"),
      r#"{"name":"Game","version":"1.0.0","entry":"src/main.ts"}"#,
    )
    .unwrap();
    assert_eq!(
      stage_update(&missing, Some(public), Some(&base)).unwrap_err(),
      INVALID_PAYLOAD
    );
    assert_eq!(hits.load(AtomicOrdering::SeqCst), 0);

    let dir = temp_dir("foreign-id");
    write_bundle(&dir, "1.0.0");
    fs::create_dir_all(dir.join("app/src")).unwrap();
    fs::write(dir.join("app/src/main.ts"), b"token-old\n").unwrap();
    let kept =
      encode_payload("1.5.0", "src/main.ts", &[("src/main.ts", b"kept\n")]);
    stage_files(&dir, &kept, &[4u8; 64], Some(&public));
    assert_eq!(
      stage_update(&dir, Some(public), Some(&base)).unwrap_err(),
      INVALID_PAYLOAD
    );
    assert_eq!(fs::read(dir.join("Updates/payload")).unwrap(), kept);

    stage_files(&dir, &foreign, &signature, Some(&public));
    apply_pending(&dir);
    assert_eq!(
      fs::read(dir.join("app/src/main.ts")).unwrap(),
      b"token-old\n"
    );
    assert!(!dir.join("Updates/payload").exists());
    let manifest = fs::read_to_string(dir.join("yuzuko.bundle.json")).unwrap();
    assert!(manifest.contains("\"version\":\"1.0.0\""), "{manifest}");
    assert!(manifest.contains(ID), "{manifest}");
    let _ = server;
  }
}
