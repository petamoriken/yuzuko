//! WebM and Matroska samples for `Yuzuko.demux`.
//!
//! The subset is unlaced `V_AV1`, `A_OPUS`, and `A_VORBIS`. An unknown-size
//! `Segment` runs to the end of the buffer. An unknown-size `Cluster` ends
//! at the next segment-level element. Clusters are parsed after the segment
//! walk so a later `TimestampScale` still applies.

use crate::media::{Media, Track};
use crate::mp4::Sample;
use crate::video::av1::codec_string;

const MAX_SAMPLES: u32 = 2_000_000;
const DEFAULT_SCALE: u64 = 1_000_000;

const EBML: u64 = 0x1A45DFA3;
const DOCTYPE: u64 = 0x4282;
const SEGMENT: u64 = 0x18538067;
const INFO: u64 = 0x1549A966;
const TIMESTAMP_SCALE: u64 = 0x2AD7B1;
const TRACKS: u64 = 0x1654AE6B;
const TRACK_ENTRY: u64 = 0xAE;
const TRACK_NUMBER: u64 = 0xD7;
const TRACK_TYPE: u64 = 0x83;
const CODEC_ID: u64 = 0x86;
const CODEC_PRIVATE: u64 = 0x63A2;
const VIDEO: u64 = 0xE0;
const PIXEL_WIDTH: u64 = 0xB0;
const PIXEL_HEIGHT: u64 = 0xBA;
const AUDIO: u64 = 0xE1;
const SAMPLING_FREQUENCY: u64 = 0xB5;
const CHANNELS: u64 = 0x9F;
const CLUSTER: u64 = 0x1F43B675;
const TIMESTAMP: u64 = 0xE7;
const SIMPLE_BLOCK: u64 = 0xA3;
const BLOCK_GROUP: u64 = 0xA0;
const BLOCK: u64 = 0xA1;
const BLOCK_DURATION: u64 = 0x9B;
const REFERENCE_BLOCK: u64 = 0xFB;

/// Segment-level IDs. An unknown-size cluster stops before the next one.
const SEGMENT_LEVEL: [u64; 8] = [
  0x114D9B74, // SeekHead
  INFO, TRACKS, 0x1043A770, // Chapters
  CLUSTER, 0x1C53BB6B, // Cues
  0x1941A469, // Attachments
  0x1254C367, // Tags
];

const INVALID: Error = Error {
  message: "The WebM file is not a valid container",
};
const NO_TRACK: Error = Error {
  message: "The WebM file has no AV1, Opus, or Vorbis track",
};
const NO_AV1C: Error = Error {
  message: "The WebM AV1 track has no av1C",
};
const NO_OPUS: Error = Error {
  message: "The WebM Opus track has no CodecPrivate",
};
const NO_VORBIS: Error = Error {
  message: "The WebM Vorbis track has no CodecPrivate",
};
const LACED: Error = Error {
  message: "Laced WebM blocks are not supported",
};
const TOO_MANY: Error = Error {
  message: "The WebM track has too many samples",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Error {
  message: &'static str,
}

impl Error {
  pub(crate) fn message(self) -> &'static str {
    self.message
  }
}

struct Element {
  id: u64,
  data: usize,
  end: Option<usize>,
}

struct RawSample {
  key: bool,
  timestamp: i64,
  duration: Option<i64>,
  offset: usize,
  size: usize,
}

struct ParsedTrack {
  number: u64,
  video: bool,
  codec: String,
  description: Vec<u8>,
  coded_width: u32,
  coded_height: u32,
  sample_rate: u32,
  channels: u32,
}

struct Entry {
  number: Option<u64>,
  track: Option<ParsedTrack>,
}

struct BuiltTrack {
  number: u64,
  keep: bool,
  video: bool,
  codec: String,
  description: Vec<u8>,
  coded_width: u32,
  coded_height: u32,
  sample_rate: u32,
  channels: u32,
  count: u32,
  samples: Vec<RawSample>,
}

pub(crate) fn is_ebml(bytes: &[u8]) -> bool {
  bytes.len() >= 4
    && bytes[0] == 0x1A
    && bytes[1] == 0x45
    && bytes[2] == 0xDF
    && bytes[3] == 0xA3
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Media, Error> {
  if !is_ebml(bytes) {
    return Err(INVALID);
  }
  let header = read_element(bytes, 0, bytes.len())?;
  if header.id != EBML {
    return Err(INVALID);
  }
  let header_end = header.end.ok_or(INVALID)?;
  let mut doctype = None;
  let mut at = header.data;
  while at < header_end {
    let child = read_element(bytes, at, header_end)?;
    if child.id == DOCTYPE {
      doctype = Some(read_string(payload(bytes, &child)?)?.to_string());
    }
    at = advance(at, child.end)?;
  }
  match doctype.as_deref() {
    Some("webm" | "matroska") => {}
    _ => return Err(INVALID),
  }
  let mut at = header_end;
  while at < bytes.len() {
    let element = read_element(bytes, at, bytes.len())?;
    if element.id == SEGMENT {
      return parse_segment(bytes, &element);
    }
    at = advance(at, element.end)?;
  }
  Err(INVALID)
}

fn parse_segment(bytes: &[u8], segment: &Element) -> Result<Media, Error> {
  let limit = segment.end.unwrap_or(bytes.len());
  let mut at = segment.data;
  let mut scale = None;
  let mut tracks = Vec::new();
  let mut numbers = Vec::new();
  let mut have_video = false;
  let mut have_audio = false;
  let mut clusters = Vec::new();
  while at < limit {
    let element = read_element(bytes, at, limit)?;
    match element.id {
      INFO => {
        if scale.is_none() {
          scale = timestamp_scale(bytes, &element)?;
        }
        at = advance(at, element.end)?;
      }
      TRACKS => {
        read_tracks(
          bytes,
          &element,
          &mut tracks,
          &mut numbers,
          &mut have_video,
          &mut have_audio,
        )?;
        at = advance(at, element.end)?;
      }
      CLUSTER => {
        let end = match element.end {
          Some(end) => end,
          None => measure_cluster(bytes, element.data, limit)?,
        };
        if end < element.data {
          return Err(INVALID);
        }
        clusters.push((element.data, end));
        at = advance(at, Some(end))?;
      }
      _ => at = advance(at, element.end)?,
    }
  }
  if tracks.iter().all(|track| !track.keep) {
    return Err(NO_TRACK);
  }
  let scale = scale.unwrap_or(DEFAULT_SCALE);
  for (start, end) in clusters {
    parse_cluster(bytes, start, end, scale, &mut tracks)?;
  }
  let mut video = None;
  let mut audio = None;
  for track in tracks {
    if !track.keep {
      continue;
    }
    let samples = finish_samples(track.samples)?;
    let built = Track {
      codec: track.codec,
      description: track.description,
      coded_width: track.coded_width,
      coded_height: track.coded_height,
      sample_rate: track.sample_rate,
      channels: track.channels,
      samples,
    };
    if track.video {
      video = Some(built);
    } else {
      audio = Some(built);
    }
  }
  Ok(Media { video, audio })
}

fn read_tracks(
  bytes: &[u8],
  tracks_element: &Element,
  tracks: &mut Vec<BuiltTrack>,
  numbers: &mut Vec<u64>,
  have_video: &mut bool,
  have_audio: &mut bool,
) -> Result<(), Error> {
  let end = tracks_element.end.ok_or(INVALID)?;
  let mut at = tracks_element.data;
  while at < end {
    let element = read_element(bytes, at, end)?;
    if element.id == TRACK_ENTRY {
      let entry = parse_entry(bytes, &element)?;
      if let Some(number) = entry.number {
        if numbers.contains(&number) {
          return Err(INVALID);
        }
        numbers.push(number);
      }
      if let Some(parsed) = entry.track {
        let keep = if parsed.video {
          !*have_video
        } else {
          !*have_audio
        };
        if parsed.video {
          *have_video = true;
        } else {
          *have_audio = true;
        }
        tracks.push(BuiltTrack {
          number: parsed.number,
          keep,
          video: parsed.video,
          codec: parsed.codec,
          description: parsed.description,
          coded_width: parsed.coded_width,
          coded_height: parsed.coded_height,
          sample_rate: parsed.sample_rate,
          channels: parsed.channels,
          count: 0,
          samples: Vec::new(),
        });
      }
    }
    at = advance(at, element.end)?;
  }
  Ok(())
}

fn parse_entry(bytes: &[u8], entry: &Element) -> Result<Entry, Error> {
  let end = entry.end.ok_or(INVALID)?;
  let mut at = entry.data;
  let mut number = None;
  let mut track_type = None;
  let mut codec_id = None;
  let mut private = None;
  let mut width = None;
  let mut height = None;
  let mut rate = None;
  let mut channels = None;
  while at < end {
    let child = read_element(bytes, at, end)?;
    match child.id {
      TRACK_NUMBER => number = Some(read_uint(payload(bytes, &child)?)?),
      TRACK_TYPE => track_type = Some(read_uint(payload(bytes, &child)?)?),
      CODEC_ID => {
        codec_id = Some(read_string(payload(bytes, &child)?)?.to_string());
      }
      CODEC_PRIVATE => private = Some(payload(bytes, &child)?.to_vec()),
      VIDEO => {
        let (parsed_width, parsed_height) = video_size(bytes, &child)?;
        if parsed_width.is_some() {
          width = parsed_width;
        }
        if parsed_height.is_some() {
          height = parsed_height;
        }
      }
      AUDIO => {
        let (parsed_rate, parsed_channels) = audio_fields(bytes, &child)?;
        if parsed_rate.is_some() {
          rate = parsed_rate;
        }
        if parsed_channels.is_some() {
          channels = parsed_channels;
        }
      }
      _ => {}
    }
    at = advance(at, child.end)?;
  }
  let Some(number) = number else {
    return Ok(Entry {
      number: None,
      track: None,
    });
  };
  let Some(codec_id) = codec_id else {
    return Ok(Entry {
      number: Some(number),
      track: None,
    });
  };
  let private = private.unwrap_or_default();
  let track = match (codec_id.as_str(), track_type) {
    ("V_AV1", Some(1)) => Some(av1_track(number, private, width, height)?),
    ("A_OPUS", Some(2)) => Some(opus_track(number, private, rate, channels)?),
    ("A_VORBIS", Some(2)) => {
      Some(vorbis_track(number, private, rate, channels)?)
    }
    ("V_AV1" | "A_OPUS" | "A_VORBIS", _) => return Err(INVALID),
    _ => None,
  };
  Ok(Entry {
    number: Some(number),
    track,
  })
}

fn av1_track(
  number: u64,
  private: Vec<u8>,
  width: Option<u32>,
  height: Option<u32>,
) -> Result<ParsedTrack, Error> {
  let Some(codec) = codec_string(&private) else {
    return Err(NO_AV1C);
  };
  let (Some(coded_width), Some(coded_height)) = (width, height) else {
    return Err(INVALID);
  };
  if coded_width == 0 || coded_height == 0 {
    return Err(INVALID);
  }
  Ok(ParsedTrack {
    number,
    video: true,
    codec,
    description: private,
    coded_width,
    coded_height,
    sample_rate: 0,
    channels: 0,
  })
}

fn opus_track(
  number: u64,
  private: Vec<u8>,
  rate: Option<f64>,
  channels: Option<u32>,
) -> Result<ParsedTrack, Error> {
  if private.is_empty() {
    return Err(NO_OPUS);
  }
  Ok(ParsedTrack {
    number,
    video: false,
    codec: "opus".to_string(),
    description: private,
    coded_width: 0,
    coded_height: 0,
    sample_rate: sample_rate(rate, 48_000)?,
    channels: channel_count(channels)?,
  })
}

fn vorbis_track(
  number: u64,
  private: Vec<u8>,
  rate: Option<f64>,
  channels: Option<u32>,
) -> Result<ParsedTrack, Error> {
  if private.is_empty() {
    return Err(NO_VORBIS);
  }
  Ok(ParsedTrack {
    number,
    video: false,
    codec: "vorbis".to_string(),
    description: private,
    coded_width: 0,
    coded_height: 0,
    sample_rate: sample_rate(rate, 8_000)?,
    channels: channel_count(channels)?,
  })
}

fn sample_rate(rate: Option<f64>, default: u32) -> Result<u32, Error> {
  let Some(rate) = rate else {
    return Ok(default);
  };
  if !rate.is_finite() || rate <= 0.0 {
    return Err(INVALID);
  }
  let rounded = rate.round();
  if !(1.0..4_294_967_296.0).contains(&rounded) {
    return Err(INVALID);
  }
  Ok(rounded as u32)
}

fn channel_count(channels: Option<u32>) -> Result<u32, Error> {
  match channels {
    None => Ok(1),
    Some(channels) if (1..=255).contains(&channels) => Ok(channels),
    Some(_) => Err(INVALID),
  }
}

fn video_size(
  bytes: &[u8],
  video: &Element,
) -> Result<(Option<u32>, Option<u32>), Error> {
  let end = video.end.ok_or(INVALID)?;
  let mut at = video.data;
  let mut width = None;
  let mut height = None;
  while at < end {
    let child = read_element(bytes, at, end)?;
    match child.id {
      PIXEL_WIDTH => width = Some(pixel(payload(bytes, &child)?)?),
      PIXEL_HEIGHT => height = Some(pixel(payload(bytes, &child)?)?),
      _ => {}
    }
    at = advance(at, child.end)?;
  }
  Ok((width, height))
}

fn pixel(bytes: &[u8]) -> Result<u32, Error> {
  u32::try_from(read_uint(bytes)?).map_err(|_| INVALID)
}

fn audio_fields(
  bytes: &[u8],
  audio: &Element,
) -> Result<(Option<f64>, Option<u32>), Error> {
  let end = audio.end.ok_or(INVALID)?;
  let mut at = audio.data;
  let mut rate = None;
  let mut channels = None;
  while at < end {
    let child = read_element(bytes, at, end)?;
    match child.id {
      SAMPLING_FREQUENCY => rate = Some(read_float(payload(bytes, &child)?)?),
      CHANNELS => {
        channels = Some(
          u32::try_from(read_uint(payload(bytes, &child)?)?)
            .unwrap_or(u32::MAX),
        );
      }
      _ => {}
    }
    at = advance(at, child.end)?;
  }
  Ok((rate, channels))
}

fn timestamp_scale(bytes: &[u8], info: &Element) -> Result<Option<u64>, Error> {
  let end = info.end.ok_or(INVALID)?;
  let mut at = info.data;
  while at < end {
    let child = read_element(bytes, at, end)?;
    if child.id == TIMESTAMP_SCALE {
      let scale = read_uint(payload(bytes, &child)?)?;
      if scale == 0 {
        return Err(INVALID);
      }
      return Ok(Some(scale));
    }
    at = advance(at, child.end)?;
  }
  Ok(None)
}

fn measure_cluster(
  bytes: &[u8],
  start: usize,
  limit: usize,
) -> Result<usize, Error> {
  let mut at = start;
  while at < limit {
    let (id, _) = read_id(bytes, at, limit)?;
    if SEGMENT_LEVEL.contains(&id) {
      return Ok(at);
    }
    let element = read_element(bytes, at, limit)?;
    at = advance(at, element.end)?;
  }
  Ok(limit)
}

fn parse_cluster(
  bytes: &[u8],
  start: usize,
  end: usize,
  scale: u64,
  tracks: &mut [BuiltTrack],
) -> Result<(), Error> {
  let mut at = start;
  let mut cluster_ticks = 0u64;
  let mut saw_timestamp = false;
  while at < end {
    let element = read_element(bytes, at, end)?;
    match element.id {
      TIMESTAMP if !saw_timestamp => {
        cluster_ticks = read_uint(payload(bytes, &element)?)?;
        saw_timestamp = true;
      }
      SIMPLE_BLOCK => {
        let body = payload(bytes, &element)?;
        let (track, relative, flags, header) = split_block(body)?;
        push_sample(
          tracks,
          Clock {
            cluster_ticks,
            scale,
          },
          Piece {
            number: track,
            relative,
            key: flags & 0x80 != 0,
            duration: None,
            offset: element.data + header,
            size: body.len() - header,
          },
        )?;
      }
      BLOCK_GROUP => {
        parse_block_group(bytes, &element, cluster_ticks, scale, tracks)?
      }
      _ => {}
    }
    at = advance(at, element.end)?;
  }
  Ok(())
}

fn parse_block_group(
  bytes: &[u8],
  group: &Element,
  cluster_ticks: u64,
  scale: u64,
  tracks: &mut [BuiltTrack],
) -> Result<(), Error> {
  let end = group.end.ok_or(INVALID)?;
  let mut at = group.data;
  let mut block = None;
  let mut duration = None;
  let mut reference = false;
  while at < end {
    let child = read_element(bytes, at, end)?;
    let next = child.end;
    match child.id {
      BLOCK if block.is_none() => block = Some(child),
      BLOCK_DURATION if duration.is_none() => {
        duration = Some(read_uint(payload(bytes, &child)?)?);
      }
      REFERENCE_BLOCK => reference = true,
      _ => {}
    }
    at = advance(at, next)?;
  }
  let Some(block) = block else {
    return Ok(());
  };
  let body = payload(bytes, &block)?;
  let (track, relative, _, header) = split_block(body)?;
  let duration = match duration {
    Some(ticks) => Some(scale_ticks(i128::from(ticks), scale)?),
    None => None,
  };
  push_sample(
    tracks,
    Clock {
      cluster_ticks,
      scale,
    },
    Piece {
      number: track,
      relative,
      key: !reference,
      duration,
      offset: block.data + header,
      size: body.len() - header,
    },
  )
}

struct Clock {
  cluster_ticks: u64,
  scale: u64,
}

struct Piece {
  number: u64,
  relative: i16,
  key: bool,
  duration: Option<i64>,
  offset: usize,
  size: usize,
}

fn push_sample(
  tracks: &mut [BuiltTrack],
  clock: Clock,
  piece: Piece,
) -> Result<(), Error> {
  let Some(track) =
    tracks.iter_mut().find(|track| track.number == piece.number)
  else {
    return Ok(());
  };
  track.count = track.count.checked_add(1).ok_or(TOO_MANY)?;
  if track.count > MAX_SAMPLES {
    return Err(TOO_MANY);
  }
  if !track.keep {
    return Ok(());
  }
  let ticks = i128::from(clock.cluster_ticks) + i128::from(piece.relative);
  track.samples.push(RawSample {
    key: piece.key,
    timestamp: scale_ticks(ticks, clock.scale)?,
    duration: piece.duration,
    offset: piece.offset,
    size: piece.size,
  });
  Ok(())
}

fn finish_samples(mut samples: Vec<RawSample>) -> Result<Vec<Sample>, Error> {
  for index in 0..samples.len() {
    if samples[index].duration.is_some() {
      continue;
    }
    let duration = if let Some(next) = samples.get(index + 1) {
      next
        .timestamp
        .saturating_sub(samples[index].timestamp)
        .max(0)
    } else if index > 0 {
      samples[index - 1].duration.unwrap_or(0).max(0)
    } else {
      0
    };
    samples[index].duration = Some(duration);
  }
  Ok(
    samples
      .into_iter()
      .map(|sample| Sample {
        key: sample.key,
        timestamp: sample.timestamp,
        duration: sample.duration.unwrap_or(0),
        offset: sample.offset,
        size: sample.size,
      })
      .collect(),
  )
}

fn scale_ticks(ticks: i128, scale: u64) -> Result<i64, Error> {
  let product = ticks.checked_mul(i128::from(scale)).ok_or(INVALID)?;
  i64::try_from(product / 1_000).map_err(|_| INVALID)
}

fn split_block(body: &[u8]) -> Result<(u64, i16, u8, usize), Error> {
  let (number, width) = read_size(body, 0, body.len())?;
  let Some(number) = number else {
    return Err(INVALID);
  };
  let header = width.checked_add(3).ok_or(INVALID)?;
  if body.len() < header {
    return Err(INVALID);
  }
  let relative = i16::from_be_bytes([body[width], body[width + 1]]);
  let flags = body[width + 2];
  if flags & 0x06 != 0 {
    return Err(LACED);
  }
  Ok((number, relative, flags, header))
}

fn payload<'a>(bytes: &'a [u8], element: &Element) -> Result<&'a [u8], Error> {
  let end = element.end.ok_or(INVALID)?;
  bytes.get(element.data..end).ok_or(INVALID)
}

fn advance(at: usize, end: Option<usize>) -> Result<usize, Error> {
  let end = end.ok_or(INVALID)?;
  if end <= at {
    return Err(INVALID);
  }
  Ok(end)
}

fn read_element(
  bytes: &[u8],
  at: usize,
  limit: usize,
) -> Result<Element, Error> {
  if at >= limit {
    return Err(INVALID);
  }
  let (id, id_len) = read_id(bytes, at, limit)?;
  let size_at = at + id_len;
  let (size, size_len) = read_size(bytes, size_at, limit)?;
  let data = size_at + size_len;
  if data > limit {
    return Err(INVALID);
  }
  let end = match size {
    Some(size) => {
      let size = usize::try_from(size).map_err(|_| INVALID)?;
      let end = data.checked_add(size).ok_or(INVALID)?;
      if end > limit {
        return Err(INVALID);
      }
      Some(end)
    }
    None => None,
  };
  Ok(Element { id, data, end })
}

fn read_id(
  bytes: &[u8],
  at: usize,
  limit: usize,
) -> Result<(u64, usize), Error> {
  let (width, raw) = read_vint_bytes(bytes, at, limit)?;
  if width > 4 {
    return Err(INVALID);
  }
  Ok((raw, width))
}

fn read_size(
  bytes: &[u8],
  at: usize,
  limit: usize,
) -> Result<(Option<u64>, usize), Error> {
  let (width, raw) = read_vint_bytes(bytes, at, limit)?;
  let bits = 7 * width;
  let mask = (1u64 << bits) - 1;
  let value = raw & mask;
  let unknown = value == mask;
  Ok((if unknown { None } else { Some(value) }, width))
}

/// The element ID keeps its marker bits. [`read_size`] strips them.
fn read_vint_bytes(
  bytes: &[u8],
  at: usize,
  limit: usize,
) -> Result<(usize, u64), Error> {
  if at >= limit {
    return Err(INVALID);
  }
  let first = *bytes.get(at).ok_or(INVALID)?;
  if first == 0 {
    return Err(INVALID);
  }
  let width = first.leading_zeros() as usize + 1;
  if width > 8 {
    return Err(INVALID);
  }
  let end = at.checked_add(width).ok_or(INVALID)?;
  if end > limit {
    return Err(INVALID);
  }
  let mut raw = 0u64;
  for &byte in &bytes[at..end] {
    raw = (raw << 8) | u64::from(byte);
  }
  Ok((width, raw))
}

fn read_uint(bytes: &[u8]) -> Result<u64, Error> {
  if bytes.len() > 8 {
    return Err(INVALID);
  }
  let mut value = 0u64;
  for &byte in bytes {
    value = (value << 8) | u64::from(byte);
  }
  Ok(value)
}

fn read_float(bytes: &[u8]) -> Result<f64, Error> {
  match bytes.len() {
    4 => {
      let bytes: [u8; 4] = bytes.try_into().map_err(|_| INVALID)?;
      Ok(f64::from(f32::from_be_bytes(bytes)))
    }
    8 => {
      let bytes: [u8; 8] = bytes.try_into().map_err(|_| INVALID)?;
      Ok(f64::from_be_bytes(bytes))
    }
    _ => Err(INVALID),
  }
}

fn read_string(bytes: &[u8]) -> Result<&str, Error> {
  std::str::from_utf8(bytes).map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn message(bytes: &[u8]) -> &'static str {
    match parse(bytes) {
      Ok(_) => panic!("expected an error"),
      Err(error) => error.message(),
    }
  }

  fn vint(value: u64) -> Vec<u8> {
    for width in 1..=8 {
      let max = (1u64 << (7 * width)) - 1;
      if value >= max {
        continue;
      }
      let mut out = vec![0u8; width];
      let mut rest = value;
      for index in (1..width).rev() {
        out[index] = rest as u8;
        rest >>= 8;
      }
      out[0] = (rest as u8) | (1u8 << (8 - width));
      return out;
    }
    panic!("vint {value}");
  }

  fn element(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(id);
    out.extend(vint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
  }

  fn master(id: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut payload = Vec::new();
    for child in children {
      payload.extend(child);
    }
    element(id, &payload)
  }

  fn uint(id: &[u8], value: u64) -> Vec<u8> {
    let mut payload = Vec::new();
    if value > 0 {
      let bytes = value.to_be_bytes();
      let start = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
      payload.extend_from_slice(&bytes[start..]);
    } else {
      payload.push(0);
    }
    element(id, &payload)
  }

  fn text(id: &[u8], value: &str) -> Vec<u8> {
    element(id, value.as_bytes())
  }

  fn header(doctype: &str) -> Vec<u8> {
    master(&[0x1A, 0x45, 0xDF, 0xA3], &[text(&[0x42, 0x82], doctype)])
  }

  fn av1_track(width: u32, number: u64) -> Vec<u8> {
    master(
      &[0xAE],
      &[
        uint(&[0xD7], number),
        uint(&[0x83], 1),
        text(&[0x86], "V_AV1"),
        element(&[0x63, 0xA2], &[0x81, 0x00, 0x00, 0x00]),
        master(
          &[0xE0],
          &[uint(&[0xB0], u64::from(width)), uint(&[0xBA], 16)],
        ),
      ],
    )
  }

  fn simple_block(
    track: u8,
    timecode: i16,
    flags: u8,
    payload: &[u8],
  ) -> Vec<u8> {
    let mut body =
      vec![0x80 | track, (timecode >> 8) as u8, timecode as u8, flags];
    body.extend_from_slice(payload);
    element(&[0xA3], &body)
  }

  fn webm(children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = header("webm");
    out.extend(master(&[0x18, 0x53, 0x80, 0x67], children));
    out
  }

  #[test]
  fn vint_round_trip_skips_the_unknown_marker() {
    for value in [0u64, 4, 126, 127, 128, 16_382, 16_383] {
      let encoded = vint(value);
      let (decoded, width) =
        read_size(&encoded, 0, encoded.len()).expect("size");
      assert_eq!(decoded, Some(value));
      assert_eq!(width, encoded.len());
    }
  }

  #[test]
  fn reads_av1_and_opus() {
    let opus = master(
      &[0xAE],
      &[
        uint(&[0xD7], 2),
        uint(&[0x83], 2),
        text(&[0x86], "A_OPUS"),
        element(&[0x63, 0xA2], &[0x4F, 0x70]),
      ],
    );
    let file = webm(&[
      master(&[0x16, 0x54, 0xAE, 0x6B], &[av1_track(16, 1), opus]),
      master(
        &[0x15, 0x49, 0xA9, 0x66],
        &[uint(&[0x2A, 0xD7, 0xB1], 1_000_000)],
      ),
      master(
        &[0x1F, 0x43, 0xB6, 0x75],
        &[
          uint(&[0xE7], 0),
          simple_block(1, 0, 0x80, &[1, 2]),
          simple_block(1, 40, 0x00, &[3]),
        ],
      ),
    ]);
    let media = parse(&file).expect("webm");
    let video = media.video.expect("video");
    assert_eq!(video.codec, "av01.0.00M.08");
    assert_eq!(video.coded_width, 16);
    assert_eq!(video.coded_height, 16);
    assert_eq!(video.description, [0x81, 0x00, 0x00, 0x00]);
    assert_eq!(video.samples.len(), 2);
    assert!(video.samples[0].key);
    assert!(!video.samples[1].key);
    assert_eq!(video.samples[0].timestamp, 0);
    assert_eq!(video.samples[1].timestamp, 40_000);
    assert_eq!(video.samples[0].duration, 40_000);
    assert_eq!(video.samples[1].duration, 40_000);
    assert_eq!(video.samples[0].bytes(&file), [1, 2]);
    assert_eq!(video.samples[1].bytes(&file), [3]);
    let audio = media.audio.expect("audio");
    assert_eq!(audio.codec, "opus");
    assert_eq!(audio.sample_rate, 48_000);
    assert_eq!(audio.channels, 1);
    assert_eq!(audio.description, [0x4F, 0x70]);
  }

  #[test]
  fn scale_after_an_unknown_size_segment_still_applies() {
    let mut body = Vec::new();
    body.extend(master(
      &[0x1F, 0x43, 0xB6, 0x75],
      &[simple_block(1, 40, 0x80, &[9])],
    ));
    body.extend(master(&[0x16, 0x54, 0xAE, 0x6B], &[av1_track(32, 1)]));
    body.extend(master(
      &[0x15, 0x49, 0xA9, 0x66],
      &[uint(&[0x2A, 0xD7, 0xB1], 500_000)],
    ));
    let mut file = header("matroska");
    file.extend_from_slice(&[0x18, 0x53, 0x80, 0x67]);
    file.extend_from_slice(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    file.extend(body);
    let media = parse(&file).expect("matroska");
    let video = media.video.expect("video");
    assert_eq!(video.coded_width, 32);
    assert_eq!(video.samples.len(), 1);
    assert_eq!(video.samples[0].timestamp, 20_000);
    assert_eq!(video.samples[0].duration, 0);
    assert!(video.samples[0].key);
  }

  #[test]
  fn block_group_duration_and_reference() {
    let block = element(&[0xA1], &[0x81, 0x00, 0x00, 0x80, 0x11]);
    let group = master(
      &[0xA0],
      &[block, uint(&[0x9B], 30), element(&[0xFB], &[0xFF])],
    );
    let file = webm(&[
      master(&[0x16, 0x54, 0xAE, 0x6B], &[av1_track(16, 1)]),
      master(
        &[0x15, 0x49, 0xA9, 0x66],
        &[uint(&[0x2A, 0xD7, 0xB1], 1_000_000)],
      ),
      master(&[0x1F, 0x43, 0xB6, 0x75], &[group]),
    ]);
    let video = parse(&file).expect("webm").video.expect("video");
    assert!(!video.samples[0].key);
    assert_eq!(video.samples[0].duration, 30_000);
    assert_eq!(video.samples[0].bytes(&file), [0x11]);
  }

  #[test]
  fn skips_vp9_and_keeps_the_later_av1_track() {
    let vp9 = master(
      &[0xAE],
      &[uint(&[0xD7], 7), uint(&[0x83], 1), text(&[0x86], "V_VP9")],
    );
    let file = webm(&[
      master(&[0x16, 0x54, 0xAE, 0x6B], &[vp9, av1_track(8, 3)]),
      master(
        &[0x1F, 0x43, 0xB6, 0x75],
        &[
          simple_block(7, 0, 0x80, &[4]),
          simple_block(3, 0, 0x80, &[5]),
        ],
      ),
    ]);
    let video = parse(&file).expect("webm").video.expect("video");
    assert_eq!(video.coded_width, 8);
    assert_eq!(video.samples.len(), 1);
    assert_eq!(video.samples[0].bytes(&file), [5]);
  }

  #[test]
  fn rejects_a_laced_block_and_a_vp9_only_file() {
    let laced = webm(&[
      master(&[0x16, 0x54, 0xAE, 0x6B], &[av1_track(16, 1)]),
      master(&[0x1F, 0x43, 0xB6, 0x75], &[simple_block(1, 0, 0x02, &[1])]),
    ]);
    assert_eq!(message(&laced), LACED.message);
    let vp9 = master(
      &[0xAE],
      &[uint(&[0xD7], 1), uint(&[0x83], 1), text(&[0x86], "V_VP9")],
    );
    let only = webm(&[master(&[0x16, 0x54, 0xAE, 0x6B], &[vp9])]);
    assert_eq!(message(&only), NO_TRACK.message);
    let wrong = {
      let mut file = header("WebM");
      file.extend(master(&[0x18, 0x53, 0x80, 0x67], &[]));
      file
    };
    assert_eq!(message(&wrong), INVALID.message);
  }

  #[test]
  fn av1_without_a_private_record_names_av1c() {
    let track = master(
      &[0xAE],
      &[
        uint(&[0xD7], 1),
        uint(&[0x83], 1),
        text(&[0x86], "V_AV1"),
        master(&[0xE0], &[uint(&[0xB0], 16), uint(&[0xBA], 16)]),
      ],
    );
    let file = webm(&[master(&[0x16, 0x54, 0xAE, 0x6B], &[track])]);
    assert_eq!(message(&file), NO_AV1C.message);
  }
}
