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
  let (addr, reuse) = server_endpoint(scope, options)?;
  bind_stream(addr, reuse).map_err(|error| bind_failed(scope, &error))
}

/// [`bind_server`], and a datagram socket on the port it got, for HTTP/3.
#[cfg(feature = "http")]
pub fn bind_server_with_datagram(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<(std::net::TcpListener, std::net::UdpSocket), crate::op::OpError> {
  let (addr, reuse) = server_endpoint(scope, options)?;
  // A port the system chose for TCP may be taken for UDP.
  let mut attempts = if addr.port() == 0 { 16 } else { 1 };
  loop {
    let bound = bind_stream(addr, reuse).and_then(|listener| {
      let taken = listener.local_addr()?;
      Ok((listener, bind_datagram(taken, reuse)?))
    });
    attempts -= 1;
    match bound {
      Err(error)
        if attempts > 0 && error.kind() == std::io::ErrorKind::AddrInUse => {}
      bound => return bound.map_err(|error| bind_failed(scope, &error)),
    }
  }
}

#[cfg(feature = "http")]
fn server_endpoint(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<(std::net::SocketAddr, bool), crate::op::OpError> {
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
  Ok((addr, reuse))
}

#[cfg(feature = "http")]
fn bind_stream(
  addr: std::net::SocketAddr,
  reuse: bool,
) -> std::io::Result<std::net::TcpListener> {
  if reuse {
    bind::tcp_listener(addr)
  } else if addr.is_ipv6() {
    bind::tcp_listener_ipv6(addr)
  } else {
    std::net::TcpListener::bind(addr)
  }
}

#[cfg(feature = "http")]
fn bind_datagram(
  addr: std::net::SocketAddr,
  reuse: bool,
) -> std::io::Result<std::net::UdpSocket> {
  if reuse {
    bind::udp_socket(addr)
  } else if addr.is_ipv6() {
    bind::udp_socket_ipv6(addr)
  } else {
    std::net::UdpSocket::bind(addr)
  }
}

#[cfg(feature = "http")]
fn bind_failed(
  scope: &mut v8::PinScope,
  error: &std::io::Error,
) -> crate::op::OpError {
  crate::errors::io_exception(scope, error, "The socket could not bind.")
}
