//! Fetch, WebSocket, and WebTransport.
//!
//! `fetch`, `XMLHttpRequest`, `caches`, and `EventSource` belong to the
//! `fetch` feature. WebSocket and WebTransport belong to the `socket`
//! feature. `FormData` is part of the JavaScript runtime.

#[cfg(any(feature = "fetch", feature = "socket"))]
use std::sync::Once;

#[cfg(any(feature = "fetch", feature = "socket"))]
mod resolve;

#[cfg(feature = "fetch")]
mod alt_svc;
#[cfg(feature = "fetch")]
mod client;
#[cfg(feature = "fetch")]
mod content_coding;
#[cfg(feature = "fetch")]
mod h3_pool;
#[cfg(feature = "fetch")]
mod https_rr;
#[cfg(feature = "fetch")]
mod integrity;
#[cfg(feature = "fetch")]
mod request;

#[cfg(feature = "fetch")]
pub(crate) mod cache;
#[cfg(feature = "fetch")]
pub(crate) mod fetch;
#[cfg(feature = "serve")]
pub(crate) mod serve;
#[cfg(feature = "serve")]
pub(crate) use client::forward_body;
#[cfg(feature = "serve")]
pub(crate) use request::{server_request, set_request_signal};
pub(crate) mod form;
#[cfg(feature = "fetch")]
pub(crate) mod sse;
#[cfg(feature = "socket")]
pub(crate) mod websocket;
#[cfg(feature = "socket")]
pub(crate) mod webtransport;
#[cfg(feature = "fetch")]
pub(crate) mod xhr;

#[cfg(all(test, feature = "fetch"))]
mod protocol_tests;

#[cfg(feature = "fetch")]
pub use client::{
  BodyNote, HttpBody, HttpFailure, HttpResponse, perform, read_get,
};

#[cfg(feature = "fetch")]
pub(crate) use client::verified;
#[cfg(feature = "fetch")]
pub(crate) use integrity::matches as integrity_matches;

#[cfg(all(test, feature = "fetch"))]
pub(crate) use client::perform_with_roots;

#[cfg(any(feature = "fetch", feature = "socket"))]
fn install_tls() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
  });
}
