//! WinterTC APIs: URL, encoding, base64, `Blob`, `File`, `FormData`, streams,
//! Web Crypto, `fetch`, Cache Storage, and the WebSocket and WebTransport wire
//! clients.

mod blob;
mod crypto;
mod http;
mod js_buffers;
mod stream;
mod text;
mod url;
mod util;

use std::sync::Once;

pub use blob::{
  Blob, BlobSource, BlobUrlLease, File, binary_string, blob_body, blob_source,
  data_url, decode_blob_text, file_from_path, lease_blob_url, local_url_type,
  new_blob, new_script_blob, path_media_type, snapshot_blob,
};
pub use js_buffers::{array_buffer, buffer_source};

/// Whether `value` is a `Headers` object, by its host brand.
pub fn is_headers(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  #[cfg(feature = "fetch")]
  {
    let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
      return false;
    };
    unsafe { yuzuko_core::op::host_ref::<http::fetch::Headers>(scope, object) }
      .is_some()
  }
  #[cfg(not(feature = "fetch"))]
  {
    let _ = (scope, value);
    false
  }
}
#[cfg(feature = "fetch")]
pub use http::sse::{SseError, SseItem, SseParser};
#[cfg(feature = "socket")]
pub use http::websocket::{
  AddressSpace, Command as WebSocketCommand, Connection as WebSocketConnection,
  Note as WebSocketNote, NoteQueue as WebSocketNoteQueue, PullGate,
  abort_all as abort_web_sockets, connect as connect_web_socket, is_bad_port,
  valid_protocol,
};
#[cfg(feature = "socket")]
pub use http::webtransport::{
  Command as WebTransportCommand, Congestion as WebTransportCongestion,
  Connection as WebTransportConnection, Note as WebTransportNote,
  NoteQueue as WebTransportNoteQueue, Options as WebTransportOptions,
  abort_all as abort_web_transports, connect as connect_web_transport,
  next_stream_id as next_web_transport_stream_id,
};
#[cfg(feature = "fetch")]
pub use http::xhr::{
  XhrBody, XhrOutcome, XhrProgress, XhrRequest, XhrResource, XhrResponseValue,
  XhrSend, XhrState, extract_xhr_body,
};
#[cfg(feature = "fetch")]
pub use http::{BodyNote, HttpBody, HttpFailure, perform, read_get};
pub use stream::{
  ByteWait, StreamKind, StreamStatus, TransferError, byte_controller_enqueue,
  byte_controller_respond, byte_controller_wait, export_readable,
  export_transform, export_writable, prepare_cross_readable,
  prepare_cross_writable, shell_transform, transfer_status,
};
pub use text::mime::{
  is_javascript_mime, is_mime_type, mime_essence, serialized_mime,
};

/// Adds `Yuzuko.serve`. It is separate from [`register`], because it follows
/// the window extension, which replaces the `Yuzuko` object.
#[cfg(feature = "serve")]
pub fn register_serve() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&http::serve::install);
    yuzuko_core::on_realm_drop(http::serve::clear);
  });
}

#[cfg(all(feature = "serve", feature = "socket"))]
pub use http::serve::{UpgradedSocket, upgrade_web_socket};

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&install);
    yuzuko_core::on_realm_drop(blob::clear_jobs);
    yuzuko_core::set_blob_script_loader(blob::read_blob_worker_script);
    #[cfg(feature = "fetch")]
    yuzuko_core::on_realm_drop(http::cache::clear);
    #[cfg(feature = "fetch")]
    yuzuko_core::on_realm_drop(http::fetch::clear_pending_resources);
    yuzuko_core::on_realm_drop(stream::clear);
    blob::register_clone();
    crypto::register_clone();
    stream::register_transfer_hooks();
  });
}

fn install(scope: &mut v8::PinScope) {
  text::base64::install(scope);
  text::encoding::install(scope);
  crypto::install(scope);
  blob::install(scope);
  url::install(scope);
  #[cfg(feature = "fetch")]
  http::fetch::install(scope);
  #[cfg(feature = "fetch")]
  http::cache::install(scope);
  http::form::install(scope);
  stream::install(scope);
  url::pattern::install(scope);
}
