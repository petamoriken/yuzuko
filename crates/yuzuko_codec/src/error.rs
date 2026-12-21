//! Failures from a codec backend.

#[derive(Debug)]
pub enum DecodeError {
  /// The codec is not supported on this platform.
  Unsupported,
  /// The platform decoder rejected the configuration or the frame.
  Rejected,
  /// VideoToolbox rejected the configuration or a frame. The value is the
  /// OSStatus. Other platforms do not construct this variant.
  #[cfg(target_os = "macos")]
  Hardware(i32),
  /// Media Foundation rejected the configuration or a frame. The first
  /// value is the HRESULT. The second value identifies the call that
  /// returned it. Other platforms do not construct this variant.
  #[cfg(target_os = "windows")]
  Platform(i32, i32),
  /// A decoder panicked on the bytes.
  Panic,
}
