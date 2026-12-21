//! DNS HTTPS and SVCB discovery for the first HTTP/3 request.
//!
//! Port 443 queries type HTTPS. Any other port queries `_port._https.host`
//! as SVCB. An `Alt-Svc` entry still wins while it is cached. The result
//! stays in memory for this process.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use yuzuko_core::{
  SERVICE_HTTPS, SERVICE_SVCB, ServiceBinding, ServiceParam, lookup_service,
};

use super::alt_svc;

const ALIAS_LIMIT: u8 = 5;
const NEGATIVE_TTL: u32 = 60;
const MAX_TTL: u32 = 24 * 60 * 60;

pub(super) struct Target {
  pub host: String,
  pub port: u16,
  pub hints: Vec<SocketAddr>,
}

#[cfg(test)]
struct Answer {
  qtype: u16,
  records: Vec<ServiceBinding>,
}

enum Slot {
  Ready {
    host: String,
    port: u16,
    hints: Vec<SocketAddr>,
    expires: Instant,
    broken: bool,
  },
  Absent {
    expires: Instant,
  },
}

enum Found {
  Ready(Target, u32),
  Miss { ttl: u32 },
  Error,
}

static CACHE: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);

#[cfg(test)]
static TEST_RECORDS: std::sync::LazyLock<Mutex<HashMap<String, Answer>>> =
  std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

fn cache() -> std::sync::MutexGuard<'static, Option<HashMap<String, Slot>>> {
  CACHE.lock().unwrap_or_else(|error| error.into_inner())
}

/// Resolves an HTTPS or SVCB record when this origin has no `Alt-Svc` entry.
pub(super) async fn prepare(url: &str) {
  if fresh(url) {
    return;
  }
  let Some((host, qtype, port)) = query_of(url) else {
    return;
  };
  let found = tokio::task::spawn_blocking(move || discover(&host, qtype, port))
    .await
    .unwrap_or(Found::Error);
  settle(url, found);
}

/// The cached DNS target. A broken or absent entry yields nothing.
pub(super) fn lookup(url: &str) -> Option<Target> {
  let key = alt_svc::origin_key(url)?;
  let copied = {
    let mut cache = cache();
    let map = cache.as_mut()?;
    let slot = map.get(&key)?;
    if expires(slot) <= Instant::now() {
      map.remove(&key);
      return None;
    }
    let Slot::Ready {
      host,
      port,
      hints,
      broken,
      ..
    } = slot
    else {
      return None;
    };
    if *broken {
      return None;
    }
    Target {
      host: host.clone(),
      port: *port,
      hints: hints.clone(),
    }
  };
  if yuzuko_core::check_net(&copied.host, copied.port).is_err() {
    return None;
  }
  Some(copied)
}

/// Keeps the origin on TCP until the cached record expires.
pub(super) fn break_endpoint(url: &str) {
  let Some(key) = alt_svc::origin_key(url) else {
    return;
  };
  if let Some(map) = cache().as_mut()
    && let Some(Slot::Ready { broken, .. }) = map.get_mut(&key)
  {
    *broken = true;
  }
}

#[cfg(test)]
pub(super) fn install_test(
  name: &str,
  qtype: u16,
  records: Vec<ServiceBinding>,
) {
  test_records().insert(name.to_ascii_lowercase(), Answer { qtype, records });
}

#[cfg(test)]
pub(super) fn clear_test(url: &str, name: &str) {
  if let Some(key) = alt_svc::origin_key(url)
    && let Some(map) = cache().as_mut()
  {
    map.remove(&key);
  }
  test_records().remove(&name.to_ascii_lowercase());
}

fn fresh(url: &str) -> bool {
  let Some(key) = alt_svc::origin_key(url) else {
    return false;
  };
  let mut cache = cache();
  let Some(map) = cache.as_mut() else {
    return false;
  };
  let Some(slot) = map.get(&key) else {
    return false;
  };
  if expires(slot) <= Instant::now() {
    map.remove(&key);
    return false;
  }
  true
}

fn expires(slot: &Slot) -> Instant {
  match slot {
    Slot::Ready { expires, .. } | Slot::Absent { expires } => *expires,
  }
}

fn settle(url: &str, found: Found) {
  let Some(key) = alt_svc::origin_key(url) else {
    return;
  };
  let mut cache = cache();
  let map = cache.get_or_insert_with(HashMap::new);
  match found {
    Found::Error => {}
    Found::Miss { ttl } => {
      map.insert(
        key,
        Slot::Absent {
          expires: expires_at(ttl),
        },
      );
    }
    Found::Ready(target, ttl) => {
      map.insert(
        key,
        Slot::Ready {
          host: target.host,
          port: target.port,
          hints: target.hints,
          expires: expires_at(ttl),
          broken: false,
        },
      );
    }
  }
}

fn expires_at(ttl: u32) -> Instant {
  let now = Instant::now();
  now
    .checked_add(Duration::from_secs(u64::from(ttl)))
    .unwrap_or(now)
}

fn query_of(url: &str) -> Option<(String, u16, u16)> {
  let url = url::Url::parse(url).ok()?;
  if url.scheme() != "https" {
    return None;
  }
  let host = match url.host()? {
    url::Host::Domain(name) if !name.is_empty() => name.to_string(),
    _ => return None,
  };
  let port = url.port_or_known_default()?;
  if port == 443 {
    Some((host, SERVICE_HTTPS, port))
  } else {
    Some((format!("_{port}._https.{host}"), SERVICE_SVCB, port))
  }
}

fn discover(host: &str, qtype: u16, url_port: u16) -> Found {
  let mut name = host.to_string();
  let mut seen = HashSet::new();
  let mut floor = MAX_TTL;
  for _ in 0..ALIAS_LIMIT {
    let folded = name.to_ascii_lowercase();
    if !seen.insert(folded) {
      return Found::Miss {
        ttl: remembered(floor),
      };
    }
    let records = match load(&name, qtype) {
      Ok(records) => records,
      Err(()) => return Found::Error,
    };
    if records.is_empty() {
      let ttl = if floor == MAX_TTL {
        NEGATIVE_TTL
      } else {
        floor
      };
      return Found::Miss {
        ttl: remembered(ttl),
      };
    }
    if let Some(alias) = records.iter().find(|record| record.priority == 0) {
      floor = floor.min(alias.ttl);
      name = alias.target.clone();
      continue;
    }
    let mut best: Option<(u16, Target, u32)> = None;
    let mut min_ttl = floor;
    for record in &records {
      min_ttl = min_ttl.min(record.ttl);
      let Some(target) = usable(record, url_port) else {
        continue;
      };
      let replace = best
        .as_ref()
        .is_none_or(|(priority, _, _)| record.priority < *priority);
      if replace {
        best = Some((record.priority, target, record.ttl));
      }
    }
    if let Some((_, target, ttl)) = best {
      return Found::Ready(target, remembered(min_ttl.min(ttl)));
    }
    return Found::Miss {
      ttl: remembered(min_ttl),
    };
  }
  Found::Miss {
    ttl: remembered(floor),
  }
}

fn remembered(ttl: u32) -> u32 {
  ttl.clamp(1, MAX_TTL)
}

fn usable(record: &ServiceBinding, url_port: u16) -> Option<Target> {
  if record.priority == 0 {
    return None;
  }
  let mut alpn = Vec::new();
  let mut port = None;
  let mut hints = Vec::new();
  let mut mandatory = Vec::new();
  let mut present = Vec::new();
  for param in &record.params {
    match param {
      ServiceParam::Alpn(ids) => {
        present.push(1);
        alpn.clone_from(ids);
      }
      ServiceParam::NoDefaultAlpn => present.push(2),
      ServiceParam::Port(value) => {
        present.push(3);
        port = Some(*value);
      }
      ServiceParam::Ipv4(addrs) => {
        present.push(4);
        hints.extend(
          addrs
            .iter()
            .map(|addr| SocketAddr::new(IpAddr::V4(*addr), 0)),
        );
      }
      ServiceParam::Ipv6(addrs) => {
        present.push(6);
        hints.extend(
          addrs
            .iter()
            .map(|addr| SocketAddr::new(IpAddr::V6(*addr), 0)),
        );
      }
      ServiceParam::Mandatory(keys) => mandatory.clone_from(keys),
      ServiceParam::Other(key) => present.push(*key),
    }
  }
  if mandatory
    .iter()
    .any(|key| !supported(*key) || !present.contains(key))
  {
    return None;
  }
  if !alpn.iter().any(|id| id == "h3") {
    return None;
  }
  let port = port.unwrap_or(url_port);
  for hint in &mut hints {
    hint.set_port(port);
  }
  Some(Target {
    host: record.target.clone(),
    port,
    hints,
  })
}

fn supported(key: u16) -> bool {
  matches!(key, 1 | 2 | 3 | 4 | 6)
}

fn load(name: &str, qtype: u16) -> Result<Vec<ServiceBinding>, ()> {
  #[cfg(test)]
  if let Some(records) = installed(name, qtype) {
    return Ok(records);
  }
  // Reserved names stay inside the test process. A missing install is an
  // empty answer, so a unit test does not query the system resolver.
  #[cfg(test)]
  if name.to_ascii_lowercase().ends_with(".invalid") {
    return Ok(Vec::new());
  }
  lookup_service(name, qtype)
}

#[cfg(test)]
fn installed(name: &str, qtype: u16) -> Option<Vec<ServiceBinding>> {
  let map = test_records();
  let answer = map.get(&name.to_ascii_lowercase())?;
  if answer.qtype != qtype {
    return None;
  }
  Some(answer.records.clone())
}

#[cfg(test)]
fn test_records() -> std::sync::MutexGuard<'static, HashMap<String, Answer>> {
  TEST_RECORDS
    .lock()
    .unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
  use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

  use yuzuko_core::{
    SERVICE_HTTPS, SERVICE_SVCB, ServiceBinding, ServiceParam,
  };

  use super::{Found, discover, install_test, lookup, prepare, query_of};

  struct Clear(&'static str, &'static str);

  impl Drop for Clear {
    fn drop(&mut self) {
      super::clear_test(self.0, self.1);
    }
  }

  fn binding(
    priority: u16,
    target: &str,
    ttl: u32,
    params: Vec<ServiceParam>,
  ) -> ServiceBinding {
    ServiceBinding {
      priority,
      target: target.to_string(),
      ttl,
      params,
    }
  }

  fn h3(port: u16, hint: Ipv4Addr) -> Vec<ServiceParam> {
    vec![
      ServiceParam::Alpn(vec!["h3".to_string()]),
      ServiceParam::Port(port),
      ServiceParam::Ipv4(vec![hint]),
    ]
  }

  #[test]
  fn query_names_follow_the_url_port() {
    let (host, qtype, port) = query_of("https://Example.com/a").expect("443");
    assert_eq!(host, "example.com");
    assert_eq!(qtype, SERVICE_HTTPS);
    assert_eq!(port, 443);
    let (host, qtype, port) =
      query_of("https://example.com:8443/a").expect("8443");
    assert_eq!(host, "_8443._https.example.com");
    assert_eq!(qtype, SERVICE_SVCB);
    assert_eq!(port, 8443);
    assert!(query_of("https://127.0.0.1/").is_none());
    assert!(query_of("http://example.com/").is_none());
  }

  #[test]
  fn lowest_h3_record_wins_and_ech_is_skipped_when_mandatory() {
    let _clear = Clear("https://priority.invalid/", "priority.invalid");
    install_test(
      "priority.invalid",
      SERVICE_HTTPS,
      vec![
        binding(2, "late.invalid", 30, h3(444, Ipv4Addr::LOCALHOST)),
        binding(
          1,
          "early.invalid",
          30,
          vec![
            ServiceParam::Mandatory(vec![5]),
            ServiceParam::Alpn(vec!["h3".to_string()]),
            ServiceParam::Other(5),
          ],
        ),
        binding(1, "also.invalid", 90, h3(445, Ipv4Addr::new(127, 0, 0, 2))),
      ],
    );
    let Found::Ready(target, ttl) =
      discover("priority.invalid", SERVICE_HTTPS, 443)
    else {
      panic!("missing h3");
    };
    assert_eq!(target.host, "also.invalid");
    assert_eq!(target.port, 445);
    assert_eq!(
      target.hints,
      vec![SocketAddr::from((Ipv4Addr::new(127, 0, 0, 2), 445))]
    );
    assert_eq!(ttl, 30);
  }

  #[test]
  fn mandatory_lists_later_keys_and_rejects_key_zero() {
    let _clear = Clear("https://mandatory.invalid/", "mandatory.invalid");
    install_test(
      "mandatory.invalid",
      SERVICE_HTTPS,
      vec![
        binding(
          1,
          "zero.invalid",
          30,
          vec![
            ServiceParam::Mandatory(vec![0]),
            ServiceParam::Alpn(vec!["h3".to_string()]),
          ],
        ),
        binding(
          2,
          "listed.invalid",
          40,
          vec![
            ServiceParam::Mandatory(vec![1, 3]),
            ServiceParam::Alpn(vec!["h3".to_string()]),
            ServiceParam::Port(8443),
          ],
        ),
      ],
    );
    let Found::Ready(target, ttl) =
      discover("mandatory.invalid", SERVICE_HTTPS, 443)
    else {
      panic!("mandatory alpn");
    };
    assert_eq!(target.host, "listed.invalid");
    assert_eq!(target.port, 8443);
    assert_eq!(ttl, 30);
  }

  #[test]
  fn alias_is_followed_and_a_loop_is_absent() {
    let _alias = Clear("https://alias.invalid/", "alias.invalid");
    let _next = Clear("https://next.invalid/", "next.invalid");
    let _loop = Clear("https://loop.invalid/", "loop.invalid");
    let _other = Clear("https://other.invalid/", "other.invalid");
    install_test(
      "alias.invalid",
      SERVICE_HTTPS,
      vec![binding(0, "next.invalid", 40, Vec::new())],
    );
    install_test(
      "next.invalid",
      SERVICE_HTTPS,
      vec![binding(
        1,
        "next.invalid",
        80,
        vec![
          ServiceParam::Alpn(vec!["h3".to_string()]),
          ServiceParam::Ipv6(vec![Ipv6Addr::LOCALHOST]),
        ],
      )],
    );
    let Found::Ready(target, ttl) =
      discover("alias.invalid", SERVICE_HTTPS, 443)
    else {
      panic!("alias");
    };
    assert_eq!(target.host, "next.invalid");
    assert_eq!(target.port, 443);
    assert_eq!(
      target.hints,
      vec![SocketAddr::from((Ipv6Addr::LOCALHOST, 443))]
    );
    assert_eq!(ttl, 40);

    install_test(
      "loop.invalid",
      SERVICE_HTTPS,
      vec![binding(0, "other.invalid", 15, Vec::new())],
    );
    install_test(
      "other.invalid",
      SERVICE_HTTPS,
      vec![binding(0, "loop.invalid", 15, Vec::new())],
    );
    let Found::Miss { ttl } = discover("loop.invalid", SERVICE_HTTPS, 443)
    else {
      panic!("loop");
    };
    assert_eq!(ttl, 15);
  }

  #[test]
  fn an_h2_record_is_remembered_as_absent() {
    let url = "https://h2.invalid/";
    let _clear = Clear(url, "h2.invalid");
    install_test(
      "h2.invalid",
      SERVICE_HTTPS,
      vec![binding(
        1,
        "h2.invalid",
        25,
        vec![ServiceParam::Alpn(vec!["h2".to_string()])],
      )],
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("runtime");
    runtime.block_on(prepare(url));
    assert!(lookup(url).is_none());
    install_test(
      "h2.invalid",
      SERVICE_HTTPS,
      vec![binding(
        1,
        "h2.invalid",
        25,
        vec![ServiceParam::Alpn(vec!["h3".to_string()])],
      )],
    );
    // The absent entry is still fresh, so a later HTTPS record is not read.
    runtime.block_on(prepare(url));
    assert!(lookup(url).is_none());
  }

  #[test]
  fn a_broken_endpoint_stays_down_until_it_expires() {
    let url = "https://broken.invalid/";
    let _clear = Clear(url, "broken.invalid");
    install_test(
      "broken.invalid",
      SERVICE_HTTPS,
      vec![binding(
        1,
        "broken.invalid",
        60,
        vec![
          ServiceParam::Alpn(vec!["h3".to_string()]),
          ServiceParam::Ipv4(vec![Ipv4Addr::LOCALHOST]),
        ],
      )],
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("runtime");
    runtime.block_on(prepare(url));
    let target = lookup(url).expect("endpoint");
    assert_eq!(target.port, 443);
    super::break_endpoint(url);
    assert!(lookup(url).is_none());
    runtime.block_on(prepare(url));
    assert!(lookup(url).is_none());
  }
}
