//! What `fetch` keeps between requests so a connection can be used again.
//!
//! Every exchange runs on one runtime, which keeps driving an idle
//! connection after the request that opened it has ended. A permission that
//! is revoked drops every idle connection, because a connection is checked
//! only when it is dialed.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use tokio::net::TcpStream;

use super::{Retarget, https_connector};

/// How long an idle connection is kept.
const IDLE: Duration = Duration::from_secs(30);
/// The most idle `http:` connections kept for one host and port.
const IDLE_PER_HOST: usize = 8;

pub(super) type HyperClient =
  Client<Retarget, http_body_util::Full<bytes::Bytes>>;

pub(super) fn runtime() -> Result<&'static tokio::runtime::Runtime, String> {
  static RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> =
    OnceLock::new();
  RUNTIME
    .get_or_init(|| {
      tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("yuzuko-fetch")
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn build(roots: Option<std::sync::Arc<rustls::RootCertStore>>) -> HyperClient {
  Client::builder(TokioExecutor::new())
    .pool_timer(TokioTimer::new())
    .pool_idle_timeout(IDLE)
    .build(https_connector(roots))
}

/// The shared client. Other roots than the default get one of their own.
pub(super) fn client(
  roots: Option<std::sync::Arc<rustls::RootCertStore>>,
) -> HyperClient {
  static SHARED: Mutex<Option<(u64, HyperClient)>> = Mutex::new(None);
  if roots.is_some() {
    return build(roots);
  }
  let generation = yuzuko_core::permission_generation();
  let mut shared = SHARED.lock().expect("fetch client");
  match &*shared {
    Some((made, client)) if *made == generation => client.clone(),
    _ => {
      let client = build(None);
      *shared = Some((generation, client.clone()));
      client
    }
  }
}

type Key = (String, u16);

struct Idle {
  stream: TcpStream,
  since: Instant,
  generation: u64,
}

impl Idle {
  fn expired(&self, generation: u64) -> bool {
    self.generation != generation || self.since.elapsed() >= IDLE
  }
}

fn idle() -> &'static Mutex<HashMap<Key, Vec<Idle>>> {
  static MAP: OnceLock<Mutex<HashMap<Key, Vec<Idle>>>> = OnceLock::new();
  MAP.get_or_init(Mutex::default)
}

/// One `http:` connection in use.
pub(super) struct Connection {
  pub(super) stream: TcpStream,
  key: Key,
  generation: u64,
}

impl Connection {
  pub(super) fn new(stream: TcpStream, host: &str, port: u16) -> Self {
    Self {
      stream,
      key: (host.to_string(), port),
      generation: yuzuko_core::permission_generation(),
    }
  }

  /// An idle connection that the server has not closed or written to.
  pub(super) fn take(host: &str, port: u16) -> Option<Self> {
    let generation = yuzuko_core::permission_generation();
    let key = (host.to_string(), port);
    let mut map = idle().lock().expect("fetch connections");
    let list = map.get_mut(&key)?;
    while let Some(found) = list.pop() {
      if found.expired(generation) {
        continue;
      }
      let mut byte = [0u8; 1];
      let open = matches!(
        found.stream.try_read(&mut byte),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
      );
      if open {
        return Some(Self {
          stream: found.stream,
          key,
          generation,
        });
      }
    }
    None
  }

  /// Keeps the connection for a later request. The response on it has been
  /// read to its end.
  pub(super) fn keep(self) {
    let generation = yuzuko_core::permission_generation();
    let mut map = idle().lock().expect("fetch connections");
    map.retain(|_, list| {
      list.retain(|entry| !entry.expired(generation));
      !list.is_empty()
    });
    let list = map.entry(self.key).or_default();
    if list.len() < IDLE_PER_HOST {
      list.push(Idle {
        stream: self.stream,
        since: Instant::now(),
        generation: self.generation,
      });
    }
  }
}
