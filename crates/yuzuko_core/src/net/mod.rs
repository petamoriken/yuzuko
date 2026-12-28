//! Sockets, DNS, TLS, and the HTTP server on `Yuzuko`.

#[cfg(any(feature = "tcp", feature = "udp", feature = "http"))]
pub(crate) mod bind;
#[cfg(any(feature = "tcp", feature = "udp"))]
pub(crate) mod dns;
#[cfg(any(feature = "tcp", feature = "udp", feature = "dns"))]
pub(crate) mod dns_query;
#[cfg(any(feature = "tcp", feature = "udp", feature = "http"))]
pub(crate) mod endpoint;
pub(crate) mod error;
#[cfg(feature = "http")]
pub(crate) mod http_server;
#[cfg(feature = "http")]
pub(crate) mod http_tunnel;
#[cfg(feature = "tcp")]
pub(crate) mod tcp;
#[cfg(feature = "tcp")]
pub(crate) mod tls;
#[cfg(feature = "udp")]
pub(crate) mod udp;

/// The TCP listener that `options` names, after the net check.
#[cfg(feature = "http")]
pub fn bind_server(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<std::net::TcpListener, crate::op::OpError> {
  let addr = endpoint::read_endpoint(
    scope,
    options,
    "0.0.0.0",
    0,
    "The port must be an integer from 0 through 65535.",
    "Options must be an object.",
    "The options could not be read.",
  )?;
  let reuse =
    endpoint::reuse_flag(scope, options, "The options could not be read.")?;
  let bound = if reuse {
    bind::tcp_listener(addr)
  } else if addr.is_ipv6() {
    bind::tcp_listener_ipv6(addr)
  } else {
    std::net::TcpListener::bind(addr)
  };
  bound.map_err(|error| {
    crate::errors::io_exception(scope, &error, "The socket could not bind.")
  })
}
