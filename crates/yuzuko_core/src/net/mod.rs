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
