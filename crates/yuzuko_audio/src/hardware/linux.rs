//! ALSA default playback period, in frames.
//!
//! The PCM is a temporary handle. It is configured and dropped, and it is
//! not started. Dropping it closes the handle.

pub fn output_buffer_frames() -> Option<u32> {
  std::panic::catch_unwind(query).ok().flatten()
}

fn query() -> Option<u32> {
  let pcm =
    alsa::pcm::PCM::new("default", alsa::Direction::Playback, true).ok()?;
  let params = alsa::pcm::HwParams::any(&pcm).ok()?;
  params.set_access(alsa::pcm::Access::RWInterleaved).ok()?;
  params.set_format(alsa::pcm::Format::s16()).ok()?;
  params.set_rate(48_000, alsa::ValueOr::Nearest).ok()?;
  params.set_channels(2).ok()?;
  pcm.hw_params(&params).ok()?;
  let frames = params.get_period_size().ok()?;
  u32::try_from(frames).ok().filter(|frames| *frames >= 1)
}
