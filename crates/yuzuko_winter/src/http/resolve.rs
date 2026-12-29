//! Resolve a host and keep the addresses the net policy allows.
//!
//! The caller has already checked the host string. After DNS, a loopback,
//! private, link-local, unique-local, shared, multicast, broadcast, or
//! unspecified address is checked again. A denied address is not returned.

use std::net::{IpAddr, SocketAddr};

use yuzuko_core::op::OpError;

pub(super) enum ResolveFailure {
  Type(String),
  Network(String),
  Denied {
    #[cfg(feature = "fetch")]
    /// Read only by `fetch`. WebTransport reports the message alone.
    name: String,
    message: String,
  },
}

pub(super) async fn checked_addrs(
  host: &str,
  port: u16,
) -> Result<Vec<SocketAddr>, ResolveFailure> {
  let addrs = lookup(host, port).await?;
  yuzuko_core::retain_resolved_addresses(addrs).map_err(from_op)
}

#[cfg(feature = "fetch")]
/// `checked_addrs`, then any hints the policy still allows.
///
/// A denied lookup with no hints is `Denied`. When hints exist, a denied or
/// failed lookup does not discard a hint that the policy allows. An empty
/// result after that filter is `Network`.
pub(super) async fn permitted(
  host: &str,
  port: u16,
  hints: &[SocketAddr],
) -> Result<Vec<SocketAddr>, ResolveFailure> {
  let resolved = match checked_addrs(host, port).await {
    Ok(addrs) => addrs,
    Err(ResolveFailure::Type(message)) => {
      return Err(ResolveFailure::Type(message));
    }
    Err(ResolveFailure::Denied { name, message }) if hints.is_empty() => {
      return Err(ResolveFailure::Denied { name, message });
    }
    Err(ResolveFailure::Denied { .. } | ResolveFailure::Network(_)) => {
      Vec::new()
    }
  };
  if hints.is_empty() {
    return Ok(resolved);
  }
  let extra = hints
    .iter()
    .copied()
    .filter(|hint| !resolved.contains(hint))
    .collect::<Vec<_>>();
  let mut addrs = resolved;
  match yuzuko_core::retain_resolved_addresses(extra) {
    Ok(kept) => addrs.extend(kept),
    Err(_) if addrs.is_empty() => {
      return Err(ResolveFailure::Network(
        "The address is not allowed".to_string(),
      ));
    }
    Err(_) => {}
  }
  Ok(addrs)
}

fn from_op(error: OpError) -> ResolveFailure {
  match error {
    OpError::Dom { name, message } => {
      #[cfg(not(feature = "fetch"))]
      let _ = name;
      ResolveFailure::Denied {
        #[cfg(feature = "fetch")]
        name,
        message,
      }
    }
    OpError::Type(message) | OpError::Range(message) => {
      ResolveFailure::Type(message)
    }
    OpError::Thrown(_) => {
      ResolveFailure::Type("The URL is invalid".to_string())
    }
  }
}

fn strip_brackets(host: &str) -> &str {
  host
    .strip_prefix('[')
    .and_then(|rest| rest.strip_suffix(']'))
    .filter(|inner| !inner.is_empty())
    .unwrap_or(host)
}

async fn lookup(
  host: &str,
  port: u16,
) -> Result<Vec<SocketAddr>, ResolveFailure> {
  let bare = strip_brackets(host.trim());
  if bare.is_empty() {
    return Err(ResolveFailure::Type("The URL has no host".to_string()));
  }
  if let Ok(ip) = bare.parse::<IpAddr>() {
    return Ok(vec![SocketAddr::new(ip, port)]);
  }
  if let Some(ip) = yuzuko_core::numeric_ipv4(bare) {
    return Ok(vec![SocketAddr::new(IpAddr::V4(ip), port)]);
  }
  let dial = if bare.contains(':') {
    format!("[{bare}]:{port}")
  } else {
    format!("{bare}:{port}")
  };
  // `getaddrinfo` runs on the blocking pool while `env.set` cannot enter
  // `setenv`. Holding the lock across `lookup_host` would not cover the
  // pool thread that actually calls libc.
  let looked_up = tokio::task::spawn_blocking(move || {
    yuzuko_core::with_env(|| {
      use std::net::ToSocketAddrs;
      dial
        .to_socket_addrs()
        .map(|found| found.collect::<Vec<_>>())
    })
  })
  .await
  .map_err(|error| ResolveFailure::Network(error.to_string()))?
  .map_err(|error| ResolveFailure::Network(error.to_string()))?;
  Ok(looked_up)
}
