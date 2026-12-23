//! H.264 stays on the platform hardware decoder. There is no software
//! fallback. AV1 uses that hardware decoder for profile 0 at 8-bit or
//! 10-bit 4:2:0 when the session opens, and rav1d otherwise.
//! `prefer-software` keeps AV1 on rav1d. VP9 uses that hardware decoder
//! for profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0 when the
//! session opens, and rusty_vp9 otherwise. `prefer-software` keeps VP9
//! on rusty_vp9.

use std::borrow::Cow;

use yuzuko_image::Raster;

use crate::error::DecodeError;

pub enum Picture {
  Raster(Raster),
  Rav1d(yuzuko_image::rav1d::Av1Picture),
  Vp9(crate::video::vp9::Vp9Picture),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
  Avc,
  Av1,
  Vp9,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceleration {
  NoPreference,
  PreferHardware,
  PreferSoftware,
}

pub struct VideoConfig {
  pub codec: Codec,
  pub description: Vec<u8>,
  pub width: u32,
  pub height: u32,
  pub acceleration: Acceleration,
  /// Codec string. Hardware VP9 reads it to build a `vpcC` when
  /// `description` is empty. H.264 and AV1 leave it empty.
  pub codec_string: String,
}

pub struct VideoBackend {
  inner: VideoInner,
  /// Empty `description`: samples are Annex B until rewritten.
  annex_b: bool,
  width: u32,
  height: u32,
}

// The Linux VA-API session owns the AV1 OBU parser. It stays unboxed on the
// decode path.
#[allow(clippy::large_enum_variant)]
enum VideoInner {
  #[cfg(target_os = "macos")]
  Hardware(crate::platform::Session),
  #[cfg(target_os = "windows")]
  Hardware(crate::platform::Session),
  #[cfg(target_os = "linux")]
  Hardware(crate::platform::Session),
  /// Annex B, waiting for an access unit that contains SPS and PPS.
  Deferred,
  Rav1d(yuzuko_image::rav1d::Rav1dSession),
  Vp9(crate::video::vp9::Vp9Session),
  #[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux"
  )))]
  Missing,
}

impl VideoBackend {
  #[cfg(any(not(target_os = "macos"), test))]
  pub fn open(config: VideoConfig) -> Result<Self, DecodeError> {
    match Self::open_platform(&config)? {
      Some(backend) => Ok(backend),
      None => Self::open_software(&config),
    }
  }

  /// The platform decoder of `config`, or nothing when a software decoder
  /// takes it.
  pub fn open_platform(
    config: &VideoConfig,
  ) -> Result<Option<Self>, DecodeError> {
    if config.codec == Codec::Av1 {
      return open_hardware_av1(config);
    }
    if config.codec == Codec::Vp9 {
      return open_hardware_vp9(config);
    }
    if config.codec != Codec::Avc {
      return Err(DecodeError::Unsupported);
    }
    let width = config.width;
    let height = config.height;
    // Annex B configures before a hardware decoder exists. The session
    // opens from the first access unit that contains SPS and PPS, and
    // that decode fails when the platform has no H.264 decoder.
    if config.description.is_empty() {
      return Ok(Some(Self {
        inner: VideoInner::Deferred,
        annex_b: true,
        width,
        height,
      }));
    }
    if !supports_hardware_avc() {
      return Err(DecodeError::Unsupported);
    }
    Ok(Some(Self {
      inner: hardware_avc_session(&config.description, width, height)?,
      annex_b: false,
      width,
      height,
    }))
  }

  /// The software decoder of a configuration [`Self::open_platform`] left.
  pub fn open_software(config: &VideoConfig) -> Result<Self, DecodeError> {
    let inner = if config.codec == Codec::Av1 {
      let mut session =
        yuzuko_image::rav1d::Rav1dSession::open().map_err(map_av1)?;
      if let Some(obus) = crate::video::av1::config_obus(&config.description)
        && !obus.is_empty()
      {
        session.send(obus).map_err(map_av1)?;
      }
      VideoInner::Rav1d(session)
    } else {
      VideoInner::Vp9(crate::video::vp9::Vp9Session::open())
    };
    Ok(Self {
      inner,
      annex_b: false,
      width: config.width,
      height: config.height,
    })
  }

  /// The sample the session takes for `bytes`. An Annex B stream is converted,
  /// and its first parameter sets open a deferred session.
  fn sample<'a>(
    &mut self,
    bytes: &'a [u8],
  ) -> Result<Cow<'a, [u8]>, DecodeError> {
    if !self.annex_b {
      return Ok(Cow::Borrowed(bytes));
    }
    let unit = crate::video::h264::annex_b_access_unit(bytes)?;
    if matches!(self.inner, VideoInner::Deferred) {
      let avcc = unit.avcc.as_deref().ok_or(DecodeError::Rejected)?;
      self.inner = hardware_avc_session(avcc, self.width, self.height)?;
    }
    Ok(Cow::Owned(unit.sample))
  }

  pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Picture>, DecodeError> {
    let sample = self.sample(bytes)?;
    let sample: &[u8] = &sample;
    match &mut self.inner {
      #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
      ))]
      VideoInner::Hardware(session) => session
        .decode(sample)
        .map(|frames| frames.into_iter().map(Picture::Raster).collect()),
      VideoInner::Rav1d(session) => session
        .send(sample)
        .map(|frames| frames.into_iter().map(Picture::Rav1d).collect())
        .map_err(map_av1),
      VideoInner::Vp9(session) => session
        .send(sample)
        .map(|frames| frames.into_iter().map(Picture::Vp9).collect()),
      VideoInner::Deferred => Err(DecodeError::Rejected),
      #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
      )))]
      VideoInner::Missing => Err(DecodeError::Unsupported),
    }
  }

  /// Like [`Self::decode`], reporting to `done`. A VideoToolbox session
  /// reports from its own thread, possibly after this returns. Every other
  /// decoder reports before it returns.
  pub fn submit(
    &mut self,
    bytes: &[u8],
    done: impl FnOnce(Result<Vec<Picture>, DecodeError>) + Send + 'static,
  ) {
    #[cfg(target_os = "macos")]
    if matches!(self.inner, VideoInner::Hardware(_)) {
      let sample = match self.sample(bytes) {
        Ok(sample) => sample,
        Err(error) => return done(Err(error)),
      };
      if let VideoInner::Hardware(session) = &mut self.inner {
        session.submit(
          &sample,
          Box::new(move |result| {
            done(
              result.map(|frames| {
                frames.into_iter().map(Picture::Raster).collect()
              }),
            );
          }),
        );
      }
      return;
    }
    done(self.decode(bytes));
  }

  pub fn flush(&mut self) -> Result<Vec<Picture>, DecodeError> {
    match &mut self.inner {
      #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
      ))]
      VideoInner::Hardware(session) => session
        .flush()
        .map(|frames| frames.into_iter().map(Picture::Raster).collect()),
      VideoInner::Rav1d(session) => session
        .flush()
        .map(|frames| frames.into_iter().map(Picture::Rav1d).collect())
        .map_err(map_av1),
      VideoInner::Vp9(session) => session
        .flush()
        .map(|frames| frames.into_iter().map(Picture::Vp9).collect()),
      VideoInner::Deferred => Ok(Vec::new()),
      #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
      )))]
      VideoInner::Missing => Err(DecodeError::Unsupported),
    }
  }
}

fn open_hardware_av1(
  config: &VideoConfig,
) -> Result<Option<VideoBackend>, DecodeError> {
  if !crate::video::av1::description_supported(
    (!config.description.is_empty()).then_some(config.description.as_slice()),
  ) {
    return Err(DecodeError::Unsupported);
  }
  if config.acceleration == Acceleration::PreferSoftware {
    return Ok(None);
  }
  Ok(hardware_av1(config).map(|inner| VideoBackend {
    inner,
    annex_b: false,
    width: config.width,
    height: config.height,
  }))
}

/// A hardware session, or nothing when this target cannot decode the
/// configuration. A missing decoder selects rav1d.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn hardware_av1(config: &VideoConfig) -> Option<VideoInner> {
  if !crate::platform::supports_av1()
    || config.width == 0
    || config.height == 0
    || !crate::video::av1::hardware_description(&config.description)
  {
    return None;
  }
  let obus = crate::video::av1::config_obus(&config.description)?;
  if obus.is_empty() {
    return None;
  }
  crate::platform::open_av1(&config.description, config.width, config.height)
    .ok()
    .map(VideoInner::Hardware)
}

#[cfg(not(any(
  target_os = "macos",
  target_os = "windows",
  target_os = "linux"
)))]
fn hardware_av1(_config: &VideoConfig) -> Option<VideoInner> {
  None
}

fn open_hardware_vp9(
  config: &VideoConfig,
) -> Result<Option<VideoBackend>, DecodeError> {
  if !config.description.is_empty()
    && !crate::video::vp9::record_supported(&config.description)
  {
    return Err(DecodeError::Unsupported);
  }
  if config.acceleration == Acceleration::PreferSoftware {
    return Ok(None);
  }
  Ok(hardware_vp9(config).map(|inner| VideoBackend {
    inner,
    annex_b: false,
    width: config.width,
    height: config.height,
  }))
}

/// A hardware session, or nothing when this target cannot decode the
/// configuration. A missing decoder selects rusty_vp9.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn hardware_vp9(config: &VideoConfig) -> Option<VideoInner> {
  if config.width == 0 || config.height == 0 {
    return None;
  }
  let record =
    crate::video::vp9::hardware_vpc(&config.codec_string, &config.description)?;
  if !crate::platform::supports_vp9() {
    return None;
  }
  crate::platform::open_vp9(&record, config.width, config.height)
    .ok()
    .map(VideoInner::Hardware)
}

#[cfg(not(any(
  target_os = "macos",
  target_os = "windows",
  target_os = "linux"
)))]
fn hardware_vp9(_config: &VideoConfig) -> Option<VideoInner> {
  None
}

fn map_av1(error: yuzuko_image::rav1d::Av1Error) -> DecodeError {
  match error {
    yuzuko_image::rav1d::Av1Error::Unsupported
    | yuzuko_image::rav1d::Av1Error::TooLarge => DecodeError::Unsupported,
    yuzuko_image::rav1d::Av1Error::Corrupt => DecodeError::Rejected,
  }
}

#[cfg(target_os = "macos")]
fn supports_hardware_avc() -> bool {
  crate::platform::supports_avc()
}

#[cfg(target_os = "macos")]
fn hardware_avc_session(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<VideoInner, DecodeError> {
  let _ = (width, height);
  Ok(VideoInner::Hardware(crate::platform::open_avc(
    description,
  )?))
}

#[cfg(target_os = "windows")]
fn supports_hardware_avc() -> bool {
  crate::platform::supports_avc()
}

#[cfg(target_os = "windows")]
fn hardware_avc_session(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<VideoInner, DecodeError> {
  Ok(VideoInner::Hardware(crate::platform::open_avc(
    description,
    width,
    height,
  )?))
}

#[cfg(target_os = "linux")]
fn supports_hardware_avc() -> bool {
  crate::platform::supports_avc()
}

#[cfg(target_os = "linux")]
fn hardware_avc_session(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<VideoInner, DecodeError> {
  Ok(VideoInner::Hardware(crate::platform::open_avc(
    description,
    width,
    height,
  )?))
}

#[cfg(not(any(
  target_os = "macos",
  target_os = "windows",
  target_os = "linux"
)))]
fn supports_hardware_avc() -> bool {
  false
}

#[cfg(not(any(
  target_os = "macos",
  target_os = "windows",
  target_os = "linux"
)))]
fn hardware_avc_session(
  _description: &[u8],
  _width: u32,
  _height: u32,
) -> Result<VideoInner, DecodeError> {
  Err(DecodeError::Unsupported)
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
  use super::{
    Acceleration, Codec, Picture, VideoBackend, VideoConfig, VideoInner,
  };
  use crate::mp4::{Sample, parse};
  use yuzuko_image::Raster;

  #[cfg(target_os = "macos")]
  #[test]
  fn every_submitted_sample_reports_before_the_session_is_gone() {
    let (mut backend, bytes, samples, _) =
      open_track("red-av1-256.mp4", Acceleration::NoPreference);
    let (sender, receiver) = std::sync::mpsc::channel();
    for _ in 0..16 {
      let sender = sender.clone();
      backend.submit(samples[0].bytes(&bytes), move |result| {
        let _ = sender.send(result.map(|frames| frames.len()));
      });
    }
    drop(backend);
    drop(sender);
    assert_eq!(receiver.iter().count(), 16);
  }

  fn open_track(
    name: &str,
    acceleration: Acceleration,
  ) -> (VideoBackend, Vec<u8>, Vec<Sample>, bool) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/media")
      .join(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    let movie =
      parse(&bytes).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let track = movie.video.into_iter().next().expect("video");
    let description = track.description.clone();
    let width = track.coded_width;
    let height = track.coded_height;
    // Probe before the backend opens its own session. `supports_av1` can
    // be true when this `av1C` is still rejected, and that rejection is
    // the rav1d path.
    let opened = acceleration != Acceleration::PreferSoftware
      && crate::platform::open_av1(&description, width, height).is_ok();
    let backend = VideoBackend::open(VideoConfig {
      codec: Codec::Av1,
      description,
      width,
      height,
      acceleration,
      codec_string: String::new(),
    })
    .expect("configure");
    (backend, bytes, track.samples, opened)
  }

  fn assert_red(backend: &mut VideoBackend, file: &[u8], samples: &[Sample]) {
    let mut frames = Vec::new();
    for sample in samples {
      frames.extend(backend.decode(sample.bytes(file)).expect("decode"));
    }
    frames.extend(backend.flush().expect("flush"));
    let frame = frames.first().expect("frame");
    let raster = displayed(frame);
    let pixel = center(raster);
    assert!(
      pixel[0] > 180 && pixel[1] < 80 && pixel[2] < 80 && pixel[3] == 255,
      "{pixel:?} {}x{}",
      raster.width,
      raster.height
    );
  }

  fn displayed(picture: &Picture) -> &Raster {
    match picture {
      Picture::Raster(raster) => raster,
      Picture::Rav1d(picture) => &picture.display,
      Picture::Vp9(picture) => &picture.raster,
    }
  }

  fn center(frame: &Raster) -> [u8; 4] {
    let x = (frame.width / 2) as usize;
    let y = (frame.height / 2) as usize;
    let index = (y * frame.width as usize + x) * 4;
    frame.bytes[index..index + 4].try_into().expect("pixel")
  }

  fn assert_selected(backend: &VideoBackend, hardware: bool) {
    if hardware {
      assert!(matches!(backend.inner, VideoInner::Hardware(_)));
    } else {
      assert!(matches!(backend.inner, VideoInner::Rav1d(_)));
    }
  }

  #[test]
  fn av1_uses_hardware_when_the_session_opens() {
    let (mut software, file, samples, _) =
      open_track("red-av1-256.mp4", Acceleration::PreferSoftware);
    assert!(matches!(software.inner, VideoInner::Rav1d(_)));
    assert_red(&mut software, &file, &samples);

    let (mut hardware, file, samples, opened) =
      open_track("red-av1-256.mp4", Acceleration::PreferHardware);
    let (omitted, _, _, omitted_opened) =
      open_track("red-av1-256.mp4", Acceleration::NoPreference);
    assert_eq!(opened, omitted_opened);
    assert_selected(&hardware, opened);
    assert_selected(&omitted, opened);
    assert_red(&mut hardware, &file, &samples);

    // VideoToolbox rejects this 16×16 session on an M3. macOS 15 can
    // report an `av01` hardware decoder and still reject the 256×256
    // session. A VA-API driver may accept 16×16. The opened session is
    // the hardware path; a rejected one stays on rav1d.
    let (mut small, file, samples, opened) =
      open_track("red-av1.mp4", Acceleration::PreferHardware);
    assert_selected(&small, opened);
    assert_red(&mut small, &file, &samples);
  }

  #[test]
  fn av1_software_reports_chrome_formats() {
    for (file, format) in [
      ("av1-420p10.mp4", "I420P10"),
      ("av1-420p12.mp4", "I420P12"),
      ("av1-422.mp4", "I422"),
      ("av1-422p10.mp4", "I422P10"),
      ("av1-444.mp4", "I444"),
      ("av1-444p10.mp4", "I444P10"),
      ("av1-mono.mp4", "I420"),
    ] {
      let (mut backend, bytes, samples, _) =
        open_track(file, Acceleration::PreferSoftware);
      assert!(matches!(backend.inner, VideoInner::Rav1d(_)));
      let mut frames = Vec::new();
      for sample in &samples {
        frames.extend(backend.decode(sample.bytes(&bytes)).expect(file));
      }
      frames.extend(backend.flush().expect(file));
      let picture = frames.first().unwrap_or_else(|| panic!("{file} frame"));
      let Picture::Rav1d(picture) = picture else {
        panic!("{file} used hardware");
      };
      assert_eq!(picture.format.name(), format, "{file}");
      assert_eq!((picture.width, picture.height), (16, 16), "{file}");
      if file == "av1-mono.mp4" {
        assert!(
          picture.planes[1].iter().all(|sample| *sample == 128),
          "neutral chroma"
        );
      }
    }
  }
}

#[cfg(test)]
mod vp9_route {
  use super::{
    Acceleration, Codec, Picture, VideoBackend, VideoConfig, VideoInner,
  };

  fn config(
    acceleration: Acceleration,
    codec: &str,
    description: Vec<u8>,
    width: u32,
    height: u32,
  ) -> VideoConfig {
    VideoConfig {
      codec: Codec::Vp9,
      description,
      width,
      height,
      acceleration,
      codec_string: codec.to_string(),
    }
  }

  #[test]
  fn profile0_uses_hardware_when_the_session_opens() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/webcodecs/vp9.frame");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    let record =
      crate::video::vp9::hardware_vpc("vp09.00.10.08", &[]).expect("vpcC");
    let opened = probe_hardware(&record, 64, 64);
    for acceleration in [
      Acceleration::NoPreference,
      Acceleration::PreferHardware,
      Acceleration::PreferSoftware,
    ] {
      let mut backend = VideoBackend::open(config(
        acceleration,
        "vp09.00.10.08",
        Vec::new(),
        64,
        64,
      ))
      .expect("configure");
      let hardware = opened && acceleration != Acceleration::PreferSoftware;
      if hardware {
        assert!(matches!(backend.inner, VideoInner::Hardware(_)));
      } else {
        assert!(matches!(backend.inner, VideoInner::Vp9(_)));
      }
      let mut frames = backend.decode(&bytes).expect("decode");
      frames.extend(backend.flush().expect("flush"));
      assert_eq!(frames.len(), 1);
      match &frames[0] {
        Picture::Vp9(picture) => {
          assert!(!hardware);
          assert_eq!((picture.width, picture.height), (64, 64));
        }
        Picture::Raster(raster) => {
          assert!(hardware);
          assert_eq!((raster.width, raster.height), (64, 64));
        }
        Picture::Rav1d(_) => panic!("vp9 used rav1d"),
      }
    }
    let rejected = VideoBackend::open(config(
      Acceleration::PreferSoftware,
      "vp09.00.10.08",
      vec![1, 2, 3, 4],
      64,
      64,
    ));
    assert!(rejected.is_err());
  }

  #[test]
  fn wpt_clip_decodes_with_no_preference() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/wpt/suite/webcodecs/vp9.mp4");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    const CHUNKS: &[(usize, usize)] = &[
      (44, 3315),
      (3359, 203),
      (3562, 245),
      (3807, 172),
      (3979, 312),
      (4291, 170),
      (4461, 195),
      (4656, 181),
      (4837, 356),
      (5193, 159),
    ];
    let record =
      crate::video::vp9::hardware_vpc("vp09.00.10.08", &[]).expect("vpcC");
    let hardware = probe_hardware(&record, 320, 240);
    let mut backend = VideoBackend::open(config(
      Acceleration::NoPreference,
      "vp09.00.10.08",
      Vec::new(),
      320,
      240,
    ))
    .expect("configure");
    if hardware {
      assert!(matches!(backend.inner, VideoInner::Hardware(_)));
    } else {
      assert!(matches!(backend.inner, VideoInner::Vp9(_)));
    }
    let mut frames = Vec::new();
    for (offset, size) in CHUNKS {
      let sample = &bytes[*offset..*offset + *size];
      let decoded = backend.decode(sample).unwrap_or_else(|error| {
        panic!("decode {error:?} hardware={hardware}");
      });
      frames.extend(decoded);
    }
    frames.extend(backend.flush().unwrap_or_else(|error| {
      panic!("flush {error:?} hardware={hardware}");
    }));
    assert_eq!(frames.len(), 10, "hardware={hardware}");
    for frame in &frames {
      match frame {
        Picture::Vp9(picture) => {
          assert!(!hardware);
          assert_eq!((picture.width, picture.height), (320, 240));
        }
        Picture::Raster(raster) => {
          assert!(hardware);
          assert_eq!((raster.width, raster.height), (320, 240));
        }
        Picture::Rav1d(_) => panic!("vp9 used rav1d"),
      }
    }
  }

  #[test]
  fn profile2_ten_bit_decodes() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/webcodecs/vp9-profile2.frame");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    let record =
      crate::video::vp9::hardware_vpc("vp09.02.10.10", &[]).expect("vpcC");
    assert_eq!(record, vec![2, 10, 0xA0, 1, 1, 1, 0, 0]);
    let opened = probe_hardware(&record, 64, 64);
    let mut software = VideoBackend::open(config(
      Acceleration::PreferSoftware,
      "vp09.02.10.10",
      Vec::new(),
      64,
      64,
    ))
    .expect("software");
    assert!(matches!(software.inner, VideoInner::Vp9(_)));
    let mut frames = software.decode(&bytes).expect("software decode");
    frames.extend(software.flush().expect("software flush"));
    assert_eq!(frames.len(), 1);
    let Picture::Vp9(picture) = &frames[0] else {
      panic!("prefer-software left rusty_vp9");
    };
    assert_eq!(picture.bit_depth, 10);
    assert_reddish(&picture.raster);

    let mut hardware = VideoBackend::open(config(
      Acceleration::PreferHardware,
      "vp09.02.10.10",
      Vec::new(),
      64,
      64,
    ))
    .expect("hardware preference");
    if opened {
      assert!(matches!(hardware.inner, VideoInner::Hardware(_)));
    } else {
      assert!(matches!(hardware.inner, VideoInner::Vp9(_)));
    }
    let mut frames = hardware.decode(&bytes).expect("decode");
    frames.extend(hardware.flush().expect("flush"));
    assert_eq!(frames.len(), 1);
    match &frames[0] {
      Picture::Vp9(picture) => {
        assert!(!opened);
        assert_eq!(picture.bit_depth, 10);
        assert_reddish(&picture.raster);
      }
      Picture::Raster(raster) => {
        assert!(opened);
        assert_reddish(raster);
      }
      Picture::Rav1d(_) => panic!("vp9 used rav1d"),
    }
  }

  fn assert_reddish(raster: &yuzuko_image::Raster) {
    let pixel = raster.pixel_u8(raster.width / 2, raster.height / 2);
    assert!(
      pixel[0] > 150 && pixel[0] > pixel[1] && pixel[0] > pixel[2],
      "{pixel:?}"
    );
  }

  #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
  fn probe_hardware(record: &[u8], width: u32, height: u32) -> bool {
    crate::platform::supports_vp9()
      && crate::platform::open_vp9(record, width, height).is_ok()
  }

  #[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux"
  )))]
  fn probe_hardware(_record: &[u8], _width: u32, _height: u32) -> bool {
    false
  }
}

#[cfg(test)]
mod av1_ten_bit {
  use super::{
    Acceleration, Codec, Picture, VideoBackend, VideoConfig, VideoInner,
  };
  use crate::mp4::{Sample, parse};

  fn open(
    acceleration: Acceleration,
  ) -> (VideoBackend, Vec<u8>, Vec<Sample>, bool) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/media/green-av1-10.mp4");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    let movie = parse(&bytes).expect("mp4");
    let track = movie.video.into_iter().next().expect("video");
    let description = track.description.clone();
    let width = track.coded_width;
    let height = track.coded_height;
    let opened = acceleration != Acceleration::PreferSoftware
      && probe(&description, width, height);
    let backend = VideoBackend::open(VideoConfig {
      codec: Codec::Av1,
      description,
      width,
      height,
      acceleration,
      codec_string: String::new(),
    })
    .expect("configure");
    (backend, bytes, track.samples, opened)
  }

  #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
  fn probe(description: &[u8], width: u32, height: u32) -> bool {
    crate::platform::supports_av1()
      && crate::video::av1::hardware_description(description)
      && crate::video::av1::config_obus(description)
        .is_some_and(|obus| !obus.is_empty())
      && crate::platform::open_av1(description, width, height).is_ok()
  }

  #[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux"
  )))]
  fn probe(_description: &[u8], _width: u32, _height: u32) -> bool {
    false
  }

  fn assert_green(picture: &Picture) {
    let raster = match picture {
      Picture::Raster(raster) => raster,
      Picture::Rav1d(picture) => &picture.display,
      Picture::Vp9(_) => panic!("av1 used vp9"),
    };
    let pixel = raster.pixel_u8(raster.width / 2, raster.height / 2);
    assert!(
      pixel[1] > 150 && pixel[1] > pixel[0] && pixel[1] > pixel[2],
      "{pixel:?} {}x{}",
      raster.width,
      raster.height
    );
  }

  #[test]
  fn profile0_ten_bit_decodes() {
    let (mut software, file, samples, _) = open(Acceleration::PreferSoftware);
    assert!(matches!(software.inner, VideoInner::Rav1d(_)));
    let mut frames = Vec::new();
    for sample in &samples {
      frames.extend(software.decode(sample.bytes(&file)).expect("decode"));
    }
    frames.extend(software.flush().expect("flush"));
    let Picture::Rav1d(picture) = &frames[0] else {
      panic!("prefer-software left rav1d");
    };
    assert_eq!(picture.format.name(), "I420P10");
    assert_eq!((picture.width, picture.height), (64, 64));
    assert_green(&frames[0]);

    let (mut chosen, file, samples, opened) =
      open(Acceleration::PreferHardware);
    let (neutral, _, _, neutral_opened) = open(Acceleration::NoPreference);
    assert_eq!(opened, neutral_opened);
    if opened {
      assert!(matches!(chosen.inner, VideoInner::Hardware(_)));
      assert!(matches!(neutral.inner, VideoInner::Hardware(_)));
    } else {
      assert!(matches!(chosen.inner, VideoInner::Rav1d(_)));
      assert!(matches!(neutral.inner, VideoInner::Rav1d(_)));
    }
    let mut frames = Vec::new();
    for sample in &samples {
      frames.extend(chosen.decode(sample.bytes(&file)).expect("decode"));
    }
    frames.extend(chosen.flush().expect("flush"));
    assert_eq!(frames.len(), 1);
    if !opened {
      let Picture::Rav1d(picture) = &frames[0] else {
        panic!("software format");
      };
      assert_eq!(picture.format.name(), "I420P10");
    }
    assert_green(&frames[0]);
  }
}
