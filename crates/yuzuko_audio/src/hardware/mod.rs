//! Default output buffer size. No playback stream is opened.

/// Current output callback size in frames, when the OS reports one.
pub fn output_buffer_frames() -> Option<u32> {
  platform::output_buffer_frames()
}

#[cfg(target_os = "macos")]
mod core_audio;
#[cfg(target_os = "macos")]
use self::core_audio as platform;

#[cfg(windows)]
mod wasapi;
#[cfg(windows)]
use self::wasapi as platform;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use self::linux as platform;

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod fallback;
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
use self::fallback as platform;

#[cfg(test)]
mod tests {
  use super::output_buffer_frames;

  #[test]
  fn output_buffer_query_matches_the_platform() {
    let frames = output_buffer_frames();
    if cfg!(target_os = "macos") {
      let frames = frames.expect("Core Audio default output buffer");
      assert!(frames >= 1, "{frames}");
    } else if let Some(frames) = frames {
      assert!(frames >= 1, "{frames}");
    }
  }
}
