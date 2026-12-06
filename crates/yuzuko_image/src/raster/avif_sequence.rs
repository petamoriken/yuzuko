//! Progressive AVIF image sequences (`avis`).
//!
//! A major brand of `avif` stays on `avif-parse`. A major brand of `avis`
//! is read here. The still primary item and the `av01` sequence are separate
//! tracks when both exist. Sample bytes stay in the file until a frame is
//! decoded. A `moof` is not a frame: a fragmented sequence is not read.
//!
//! Frame duration is the sample's delta divided by the media timescale.
//! The movie header is a different clock. `four-colors-flip.avif` is 128
//! ticks at timescale 12800, which is 10000 microseconds.
//!
//! Samples of one sequence are fed to one rav1d session in table order.
//! Later samples are inter frames and do not decode alone.

use super::animation::{FrameBudget, ImageFrame, ImageFrames};
use super::{DecodeError, Decoded};
use crate::rav1d::Av1Picture;

const MAX_SAMPLES: u32 = 100_000;

pub(super) fn is_avis(bytes: &[u8]) -> bool {
  bytes.len() >= 12 && &bytes[4..8] == b"ftyp" && &bytes[8..12] == b"avis"
}

pub(super) fn decode_primary(
  bytes: &[u8],
  to_srgb: bool,
) -> Result<Decoded, DecodeError> {
  let parsed = parse(bytes)?;
  let sample = if let Some(still) = parsed.still.as_ref() {
    still_bytes(bytes, still)?
  } else {
    let sample = parsed.samples.first().ok_or(DecodeError::Corrupt)?;
    sample_bytes(bytes, sample)?
  };
  let mut pictures = decode_chunks(&[sample], bytes)?;
  let picture = pictures.pop().ok_or(DecodeError::Corrupt)?;
  if !pictures.is_empty() {
    return Err(DecodeError::Corrupt);
  }
  picture_decoded(picture, to_srgb)
}

pub(super) fn decode_avis(
  bytes: &[u8],
  to_srgb: bool,
) -> Result<ImageFrames, DecodeError> {
  let parsed = parse(bytes)?;
  let mut budget = FrameBudget::new();
  let sequence = if parsed.samples.is_empty() {
    None
  } else {
    Some(decode_sequence(bytes, &parsed, to_srgb, &mut budget)?)
  };
  let still = match parsed.still.as_ref() {
    Some(extent) => match decode_still(bytes, extent, to_srgb, &mut budget) {
      Ok(frame) => Some(frame),
      Err(_) if sequence.is_some() => None,
      Err(error) => return Err(error),
    },
    None => None,
  };
  match (still, sequence) {
    (Some(frame), Some(sequence)) => Ok(ImageFrames {
      frames: vec![frame],
      animated: false,
      repetition_count: 0.0,
      sequence: Some(Box::new(sequence)),
    }),
    (Some(frame), None) => Ok(ImageFrames {
      frames: vec![frame],
      animated: false,
      repetition_count: 0.0,
      sequence: None,
    }),
    (None, Some(sequence)) => Ok(sequence),
    (None, None) => Err(DecodeError::Corrupt),
  }
}

fn decode_still(
  bytes: &[u8],
  extent: &Still,
  to_srgb: bool,
  budget: &mut FrameBudget,
) -> Result<ImageFrame, DecodeError> {
  let sample = still_bytes(bytes, extent)?;
  let mut pictures = decode_chunks(&[sample], bytes)?;
  let picture = pictures.pop().ok_or(DecodeError::Corrupt)?;
  if !pictures.is_empty() {
    return Err(DecodeError::Corrupt);
  }
  budget.charge(picture.width, picture.height)?;
  frame_from_picture(picture, None, to_srgb)
}

fn decode_sequence(
  bytes: &[u8],
  parsed: &Parsed,
  to_srgb: bool,
  budget: &mut FrameBudget,
) -> Result<ImageFrames, DecodeError> {
  let slices = parsed
    .samples
    .iter()
    .map(|sample| sample_bytes(bytes, sample))
    .collect::<Result<Vec<_>, _>>()?;
  let pictures = decode_chunks(&slices, bytes)?;
  if pictures.len() != parsed.samples.len() {
    return Err(DecodeError::Corrupt);
  }
  let mut frames = Vec::with_capacity(pictures.len());
  for (picture, sample) in pictures.into_iter().zip(&parsed.samples) {
    budget.charge(picture.width, picture.height)?;
    let duration = ticks_to_us(sample.duration_ticks, parsed.timescale)?;
    frames.push(frame_from_picture(picture, Some(duration), to_srgb)?);
  }
  let animated = frames.len() >= 2;
  let repetition_count = if animated {
    repetition(&parsed.edit, frames.len())?
  } else {
    0.0
  };
  Ok(ImageFrames {
    frames,
    animated,
    repetition_count,
    sequence: None,
  })
}

fn decode_chunks(
  chunks: &[&[u8]],
  container: &[u8],
) -> Result<Vec<Av1Picture>, DecodeError> {
  crate::rav1d::decode_sample_sequence(chunks, container)
    .map_err(super::av1_error)
}

fn picture_decoded(
  mut picture: Av1Picture,
  to_srgb: bool,
) -> Result<Decoded, DecodeError> {
  let mut display = picture.display.clone();
  let mut decoded = super::finish(&mut display, None, None, to_srgb, 1)?;
  picture.display = decoded.raster.clone();
  decoded.yuv = Some(picture);
  Ok(decoded)
}

fn frame_from_picture(
  picture: Av1Picture,
  duration_us: Option<f64>,
  to_srgb: bool,
) -> Result<ImageFrame, DecodeError> {
  let decoded = picture_decoded(picture, to_srgb)?;
  Ok(ImageFrame {
    raster: decoded.raster,
    yuv: decoded.yuv,
    orientation: decoded.orientation,
    duration_us,
  })
}

fn ticks_to_us(ticks: u32, timescale: u32) -> Result<f64, DecodeError> {
  if timescale == 0 {
    return Err(DecodeError::Corrupt);
  }
  let microseconds = u128::from(ticks) * 1_000_000 / u128::from(timescale);
  Ok(microseconds as f64)
}

/// Edit-list repetition from ISO/IEC 23008-12 §9.6.1.
///
/// No edit list on a multi-frame sequence is unknown, which this runtime
/// reports as `Infinity`. A count that does not fit in `i32` is `Infinity`.
fn repetition(edit: &Edit, frames: usize) -> Result<f64, DecodeError> {
  if frames < 2 {
    return Ok(0.0);
  }
  if !edit.present {
    return Ok(f64::INFINITY);
  }
  if !edit.repeating {
    return Ok(0.0);
  }
  if edit.indefinite {
    return Ok(f64::INFINITY);
  }
  if edit.segment_duration == 0 || edit.track_duration == 0 {
    return Err(DecodeError::Corrupt);
  }
  let mut count = edit.track_duration / edit.segment_duration;
  if !edit.track_duration.is_multiple_of(edit.segment_duration) {
    count += 1;
  }
  count = count.saturating_sub(1);
  if count > i32::MAX as u64 {
    Ok(f64::INFINITY)
  } else {
    Ok(count as f64)
  }
}

struct Parsed {
  still: Option<Still>,
  samples: Vec<Sample>,
  timescale: u32,
  edit: Edit,
}

struct Sample {
  offset: usize,
  size: usize,
  duration_ticks: u32,
}

enum Still {
  Range { offset: usize, size: usize },
  Bytes(Vec<u8>),
}

struct Edit {
  present: bool,
  repeating: bool,
  indefinite: bool,
  track_duration: u64,
  segment_duration: u64,
}

impl Edit {
  fn absent() -> Self {
    Self {
      present: false,
      repeating: false,
      indefinite: false,
      track_duration: 0,
      segment_duration: 0,
    }
  }
}

fn still_bytes<'a>(
  file: &'a [u8],
  still: &'a Still,
) -> Result<&'a [u8], DecodeError> {
  match still {
    Still::Range { offset, size } => {
      let end = offset.checked_add(*size).ok_or(DecodeError::Corrupt)?;
      file.get(*offset..end).ok_or(DecodeError::Corrupt)
    }
    Still::Bytes(owned) => Ok(owned.as_slice()),
  }
}

fn sample_bytes<'a>(
  bytes: &'a [u8],
  sample: &Sample,
) -> Result<&'a [u8], DecodeError> {
  let end = sample
    .offset
    .checked_add(sample.size)
    .ok_or(DecodeError::Corrupt)?;
  bytes.get(sample.offset..end).ok_or(DecodeError::Corrupt)
}

fn parse(bytes: &[u8]) -> Result<Parsed, DecodeError> {
  let mut rest = bytes;
  let mut meta = None;
  let mut moov = None;
  while let Some(box_) = next_box(&mut rest)? {
    if box_.name == *b"meta" && meta.is_none() {
      meta = Some(box_.payload);
    } else if box_.name == *b"moov" && moov.is_none() {
      moov = Some(box_.payload);
    }
  }
  let still = match meta {
    Some(payload) => parse_primary(bytes, payload)?,
    None => None,
  };
  let (samples, timescale, edit) = match moov {
    Some(payload) => parse_moov(bytes.len(), payload)?,
    None => (Vec::new(), 1, Edit::absent()),
  };
  Ok(Parsed {
    still,
    samples,
    timescale,
    edit,
  })
}

fn parse_primary(
  file: &[u8],
  meta: &[u8],
) -> Result<Option<Still>, DecodeError> {
  let mut body = meta.get(4..).ok_or(DecodeError::Corrupt)?;
  let mut primary = None;
  let mut iloc = None;
  while let Some(box_) = next_box(&mut body)? {
    if box_.name == *b"pitm" && primary.is_none() {
      primary = Some(pitm_id(box_.payload)?);
    } else if box_.name == *b"iloc" && iloc.is_none() {
      iloc = Some(box_.payload);
    }
  }
  let Some(primary) = primary else {
    return Ok(None);
  };
  let Some(iloc) = iloc else {
    return Ok(None);
  };
  let items = parse_iloc(iloc)?;
  let Some(item) = items.into_iter().find(|item| item.id == primary) else {
    return Ok(None);
  };
  if item.method != 0 || item.data_ref != 0 || item.parts.is_empty() {
    return Ok(None);
  }
  if item.parts.len() == 1 {
    let (offset, size) = item.parts[0];
    let offset = usize::try_from(offset).map_err(|_| DecodeError::Corrupt)?;
    let size = usize::try_from(size).map_err(|_| DecodeError::Corrupt)?;
    if size == 0 || offset.checked_add(size).is_none_or(|end| end > file.len())
    {
      return Err(DecodeError::Corrupt);
    }
    return Ok(Some(Still::Range { offset, size }));
  }
  let mut owned = Vec::new();
  for (offset, size) in item.parts {
    let offset = usize::try_from(offset).map_err(|_| DecodeError::Corrupt)?;
    let size = usize::try_from(size).map_err(|_| DecodeError::Corrupt)?;
    let end = offset.checked_add(size).ok_or(DecodeError::Corrupt)?;
    let slice = file.get(offset..end).ok_or(DecodeError::Corrupt)?;
    owned.extend_from_slice(slice);
  }
  if owned.is_empty() {
    return Err(DecodeError::Corrupt);
  }
  Ok(Some(Still::Bytes(owned)))
}

struct ItemLoc {
  id: u32,
  method: u16,
  data_ref: u16,
  parts: Vec<(u64, u64)>,
}

fn pitm_id(payload: &[u8]) -> Result<u32, DecodeError> {
  let version = *payload.first().ok_or(DecodeError::Corrupt)?;
  if version == 0 {
    let bytes = payload.get(4..6).ok_or(DecodeError::Corrupt)?;
    Ok(u32::from(u16::from_be_bytes([bytes[0], bytes[1]])))
  } else if version == 1 {
    Ok(u32_at(payload, 4)?)
  } else {
    Err(DecodeError::Corrupt)
  }
}

fn parse_iloc(payload: &[u8]) -> Result<Vec<ItemLoc>, DecodeError> {
  let version = *payload.first().ok_or(DecodeError::Corrupt)?;
  if version > 2 {
    return Err(DecodeError::Corrupt);
  }
  let sizes = *payload.get(4).ok_or(DecodeError::Corrupt)?;
  let offset_size = usize::from(sizes >> 4);
  let length_size = usize::from(sizes & 0x0f);
  let base_index = *payload.get(5).ok_or(DecodeError::Corrupt)?;
  let base_size = usize::from(base_index >> 4);
  let index_size = if version == 0 {
    0
  } else {
    usize::from(base_index & 0x0f)
  };
  for size in [offset_size, length_size, base_size, index_size] {
    if !matches!(size, 0 | 4 | 8) {
      return Err(DecodeError::Corrupt);
    }
  }
  let mut rest = payload.get(6..).ok_or(DecodeError::Corrupt)?;
  let count = if version < 2 {
    u32::from(take_u16(&mut rest)?)
  } else {
    take_u32(&mut rest)?
  };
  if count > 64 {
    return Err(DecodeError::Corrupt);
  }
  let mut items = Vec::new();
  for _ in 0..count {
    let id = if version < 2 {
      u32::from(take_u16(&mut rest)?)
    } else {
      take_u32(&mut rest)?
    };
    let method = if version == 0 {
      0
    } else {
      take_u16(&mut rest)? & 0x000f
    };
    let data_ref = take_u16(&mut rest)?;
    let base = take_sized(&mut rest, base_size)?;
    let extents = usize::from(take_u16(&mut rest)?);
    if extents > 64 {
      return Err(DecodeError::Corrupt);
    }
    let mut parts = Vec::with_capacity(extents);
    for _ in 0..extents {
      if index_size > 0 {
        let _ = take_sized(&mut rest, index_size)?;
      }
      let offset = take_sized(&mut rest, offset_size)?.saturating_add(base);
      let length = take_sized(&mut rest, length_size)?;
      parts.push((offset, length));
    }
    items.push(ItemLoc {
      id,
      method,
      data_ref,
      parts,
    });
  }
  Ok(items)
}

fn parse_moov(
  file_len: usize,
  payload: &[u8],
) -> Result<(Vec<Sample>, u32, Edit), DecodeError> {
  let mut rest = payload;
  let mut sequence = None;
  while let Some(box_) = next_box(&mut rest)? {
    if box_.name != *b"trak" || sequence.is_some() {
      continue;
    }
    if let Some(track) = parse_trak(file_len, box_.payload)? {
      sequence = Some(track);
    }
  }
  match sequence {
    Some(track) => Ok((track.samples, track.timescale, track.edit)),
    None => Ok((Vec::new(), 1, Edit::absent())),
  }
}

struct ImageSequence {
  samples: Vec<Sample>,
  timescale: u32,
  edit: Edit,
}

fn parse_trak(
  file_len: usize,
  payload: &[u8],
) -> Result<Option<ImageSequence>, DecodeError> {
  let mut rest = payload;
  let mut handler = None;
  let mut tkhd = None;
  let mut edit = None;
  let mut media = None;
  while let Some(box_) = next_box(&mut rest)? {
    match &box_.name {
      b"tkhd" if tkhd.is_none() => tkhd = Some(parse_tkhd(box_.payload)?),
      b"edts" if edit.is_none() => edit = Some(parse_edts(box_.payload)?),
      b"mdia" if media.is_none() => media = Some(box_.payload),
      _ => {}
    }
  }
  let Some(media) = media else {
    return Ok(None);
  };
  let mut media_rest = media;
  let mut mdhd = None;
  let mut stbl = None;
  while let Some(box_) = next_box(&mut media_rest)? {
    if box_.name == *b"hdlr" && handler.is_none() {
      handler = Some(handler_type(box_.payload)?);
    } else if box_.name == *b"mdhd" && mdhd.is_none() {
      mdhd = Some(parse_mdhd(box_.payload)?);
    } else if box_.name == *b"minf" && stbl.is_none() {
      stbl = find_child(box_.payload, *b"stbl")?;
    }
  }
  let handler = handler.unwrap_or([0; 4]);
  if handler != *b"pict" && handler != *b"vide" {
    return Ok(None);
  }
  let header = tkhd.ok_or(DecodeError::Corrupt)?;
  if header.width == 0 || header.height == 0 {
    return Err(DecodeError::Corrupt);
  }
  let timescale = mdhd.ok_or(DecodeError::Corrupt)?;
  if timescale == 0 {
    return Err(DecodeError::Corrupt);
  }
  let Some(stbl) = stbl else {
    return Err(DecodeError::Corrupt);
  };
  let samples = match parse_stbl(file_len, stbl) {
    Ok(samples) => samples,
    Err(DecodeError::Unsupported) => return Ok(None),
    Err(error) => return Err(error),
  };
  if samples.is_empty() {
    return Ok(None);
  }
  let edit = match edit {
    Some(edit) => Edit {
      present: true,
      indefinite: header.duration == u64::MAX,
      track_duration: header.duration,
      ..edit
    },
    None => Edit {
      present: false,
      indefinite: header.duration == u64::MAX,
      track_duration: header.duration,
      ..Edit::absent()
    },
  };
  Ok(Some(ImageSequence {
    samples,
    timescale,
    edit,
  }))
}

struct Tkhd {
  duration: u64,
  width: u32,
  height: u32,
}

fn parse_tkhd(payload: &[u8]) -> Result<Tkhd, DecodeError> {
  let version = *payload.first().ok_or(DecodeError::Corrupt)?;
  let (duration, width_at) = if version == 0 {
    let duration = u32_at(payload, 20)?;
    let duration = if duration == u32::MAX {
      u64::MAX
    } else {
      u64::from(duration)
    };
    (duration, 76)
  } else if version == 1 {
    (u64_at(payload, 28)?, 88)
  } else {
    return Err(DecodeError::Corrupt);
  };
  Ok(Tkhd {
    duration,
    width: u32_at(payload, width_at)? >> 16,
    height: u32_at(payload, width_at + 4)? >> 16,
  })
}

fn parse_mdhd(payload: &[u8]) -> Result<u32, DecodeError> {
  let version = *payload.first().ok_or(DecodeError::Corrupt)?;
  if version == 0 {
    u32_at(payload, 12)
  } else if version == 1 {
    u32_at(payload, 20)
  } else {
    Err(DecodeError::Corrupt)
  }
}

fn handler_type(payload: &[u8]) -> Result<[u8; 4], DecodeError> {
  let bytes = payload.get(8..12).ok_or(DecodeError::Corrupt)?;
  Ok([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// The repeat flag is `elst` flags bit 0. Any other flag leaves the sequence
/// at zero repetitions. A repeating list must name one entry.
fn parse_edts(payload: &[u8]) -> Result<Edit, DecodeError> {
  let mut rest = payload;
  let mut list = None;
  while let Some(box_) = next_box(&mut rest)? {
    if box_.name == *b"elst" && list.is_none() {
      list = Some(box_.payload);
    }
  }
  let Some(list) = list else {
    return Err(DecodeError::Corrupt);
  };
  if list.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let version = list[0];
  let flags =
    u32::from_be_bytes([list[0], list[1], list[2], list[3]]) & 0x00ff_ffff;
  if flags & 1 == 0 {
    return Ok(Edit {
      repeating: false,
      ..Edit::absent()
    });
  }
  if version > 1 {
    return Err(DecodeError::Corrupt);
  }
  let count = u32_at(list, 4)?;
  if count != 1 {
    return Err(DecodeError::Corrupt);
  }
  let mut body = list.get(8..).ok_or(DecodeError::Corrupt)?;
  let segment = if version == 0 {
    u64::from(take_u32(&mut body)?)
  } else {
    take_u64(&mut body)?
  };
  if segment == 0 {
    return Err(DecodeError::Corrupt);
  }
  Ok(Edit {
    present: false,
    repeating: true,
    indefinite: false,
    track_duration: 0,
    segment_duration: segment,
  })
}

fn parse_stbl(
  file_len: usize,
  payload: &[u8],
) -> Result<Vec<Sample>, DecodeError> {
  let mut rest = payload;
  let mut stsd = None;
  let mut stts = None;
  let mut stsc = None;
  let mut stsz = None;
  let mut offsets = None;
  while let Some(box_) = next_box(&mut rest)? {
    match &box_.name {
      b"stsd" if stsd.is_none() => stsd = Some(parse_stsd(box_.payload)?),
      b"stts" if stts.is_none() => stts = Some(parse_stts(box_.payload)?),
      b"stsc" if stsc.is_none() => stsc = Some(parse_stsc(box_.payload)?),
      b"stsz" if stsz.is_none() => stsz = Some(parse_stsz(box_.payload)?),
      b"stco" if offsets.is_none() => {
        offsets = Some(parse_offsets(box_.payload, false)?)
      }
      b"co64" if offsets.is_none() => {
        offsets = Some(parse_offsets(box_.payload, true)?)
      }
      _ => {}
    }
  }
  let types = stsd.ok_or(DecodeError::Corrupt)?;
  let durations = stts.ok_or(DecodeError::Corrupt)?;
  let chunks = stsc.ok_or(DecodeError::Corrupt)?;
  let sizes = stsz.ok_or(DecodeError::Corrupt)?;
  let offsets = offsets.ok_or(DecodeError::Corrupt)?;
  if sizes.is_empty() {
    return Ok(Vec::new());
  }
  if chunks.is_empty() || offsets.is_empty() {
    return Err(DecodeError::Corrupt);
  }
  let mut samples = Vec::with_capacity(sizes.len());
  let mut index = 0usize;
  for (chunk_index, chunk_offset) in offsets.iter().enumerate() {
    let chunk_number =
      u32::try_from(chunk_index + 1).map_err(|_| DecodeError::Corrupt)?;
    let entry = stsc_entry(&chunks, chunk_number)?;
    if entry.samples_per_chunk == 0 || entry.desc == 0 {
      return Err(DecodeError::Corrupt);
    }
    let fourcc = types
      .get(entry.desc as usize - 1)
      .ok_or(DecodeError::Corrupt)?;
    if fourcc != b"av01" {
      return Err(DecodeError::Corrupt);
    }
    let mut offset = *chunk_offset;
    for _ in 0..entry.samples_per_chunk {
      let size = u64::from(*sizes.get(index).ok_or(DecodeError::Corrupt)?);
      if size == 0 {
        return Err(DecodeError::Corrupt);
      }
      let end = offset.checked_add(size).ok_or(DecodeError::Corrupt)?;
      let start = usize::try_from(offset).map_err(|_| DecodeError::Corrupt)?;
      let end = usize::try_from(end).map_err(|_| DecodeError::Corrupt)?;
      if end > file_len {
        return Err(DecodeError::Corrupt);
      }
      let duration_ticks = *durations.get(index).ok_or(DecodeError::Corrupt)?;
      samples.push(Sample {
        offset: start,
        size: end - start,
        duration_ticks,
      });
      offset = u64::try_from(end).map_err(|_| DecodeError::Corrupt)?;
      index += 1;
      if index == sizes.len() {
        return Ok(samples);
      }
    }
  }
  if index != sizes.len() {
    return Err(DecodeError::Corrupt);
  }
  Ok(samples)
}

struct Stsc {
  first_chunk: u32,
  samples_per_chunk: u32,
  desc: u32,
}

fn stsc_entry(entries: &[Stsc], chunk: u32) -> Result<&Stsc, DecodeError> {
  let mut chosen = None;
  for entry in entries {
    if entry.first_chunk == 0 {
      return Err(DecodeError::Corrupt);
    }
    if entry.first_chunk <= chunk {
      chosen = Some(entry);
    } else {
      break;
    }
  }
  chosen.ok_or(DecodeError::Corrupt)
}

fn parse_stsd(payload: &[u8]) -> Result<Vec<[u8; 4]>, DecodeError> {
  if payload.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let count = u32_at(payload, 4)?;
  if count > 16 {
    return Err(DecodeError::Corrupt);
  }
  let mut rest = &payload[8..];
  let mut types = Vec::new();
  for _ in 0..count {
    let Some(entry) = next_box(&mut rest)? else {
      return Err(DecodeError::Corrupt);
    };
    types.push(entry.name);
  }
  if !types.iter().any(|name| name == b"av01") {
    return Err(DecodeError::Unsupported);
  }
  Ok(types)
}

fn parse_stts(payload: &[u8]) -> Result<Vec<u32>, DecodeError> {
  if payload.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let count = u32_at(payload, 4)?;
  if count > MAX_SAMPLES {
    return Err(DecodeError::TooLarge);
  }
  let mut rest = &payload[8..];
  let mut durations = Vec::new();
  for _ in 0..count {
    let samples = take_u32(&mut rest)?;
    let delta = take_u32(&mut rest)?;
    let next = (durations.len() as u32)
      .checked_add(samples)
      .ok_or(DecodeError::TooLarge)?;
    if next > MAX_SAMPLES {
      return Err(DecodeError::TooLarge);
    }
    durations.extend(std::iter::repeat_n(delta, samples as usize));
  }
  Ok(durations)
}

fn parse_stsc(payload: &[u8]) -> Result<Vec<Stsc>, DecodeError> {
  if payload.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let count = u32_at(payload, 4)?;
  if count > MAX_SAMPLES {
    return Err(DecodeError::TooLarge);
  }
  let mut rest = &payload[8..];
  let mut entries = Vec::new();
  for _ in 0..count {
    entries.push(Stsc {
      first_chunk: take_u32(&mut rest)?,
      samples_per_chunk: take_u32(&mut rest)?,
      desc: take_u32(&mut rest)?,
    });
  }
  Ok(entries)
}

fn parse_stsz(payload: &[u8]) -> Result<Vec<u32>, DecodeError> {
  if payload.len() < 12 {
    return Err(DecodeError::Corrupt);
  }
  let sample_size = u32_at(payload, 4)?;
  let count = u32_at(payload, 8)?;
  if count > MAX_SAMPLES {
    return Err(DecodeError::TooLarge);
  }
  if sample_size != 0 {
    return Ok(vec![sample_size; count as usize]);
  }
  let mut rest = &payload[12..];
  let mut sizes = Vec::with_capacity(count as usize);
  for _ in 0..count {
    sizes.push(take_u32(&mut rest)?);
  }
  Ok(sizes)
}

fn parse_offsets(payload: &[u8], wide: bool) -> Result<Vec<u64>, DecodeError> {
  if payload.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let count = u32_at(payload, 4)?;
  if count > MAX_SAMPLES {
    return Err(DecodeError::TooLarge);
  }
  let mut rest = &payload[8..];
  let mut offsets = Vec::with_capacity(count as usize);
  for _ in 0..count {
    let offset = if wide {
      take_u64(&mut rest)?
    } else {
      u64::from(take_u32(&mut rest)?)
    };
    offsets.push(offset);
  }
  Ok(offsets)
}

fn find_child(
  mut payload: &[u8],
  name: [u8; 4],
) -> Result<Option<&[u8]>, DecodeError> {
  while let Some(box_) = next_box(&mut payload)? {
    if box_.name == name {
      return Ok(Some(box_.payload));
    }
  }
  Ok(None)
}

struct IsoBox<'a> {
  name: [u8; 4],
  payload: &'a [u8],
}

fn next_box<'a>(
  rest: &mut &'a [u8],
) -> Result<Option<IsoBox<'a>>, DecodeError> {
  if rest.is_empty() {
    return Ok(None);
  }
  if rest.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let mut size = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
  let mut header = 8usize;
  if size == 1 {
    if rest.len() < 16 {
      return Err(DecodeError::Corrupt);
    }
    let large = u64::from_be_bytes(rest[8..16].try_into().unwrap());
    size = usize::try_from(large).map_err(|_| DecodeError::Corrupt)?;
    header = 16;
  } else if size == 0 {
    size = rest.len();
  }
  if size < header || size > rest.len() {
    return Err(DecodeError::Corrupt);
  }
  let name = rest[4..8].try_into().unwrap();
  let payload = &rest[header..size];
  *rest = &rest[size..];
  Ok(Some(IsoBox { name, payload }))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, DecodeError> {
  let slice = bytes.get(offset..offset + 4).ok_or(DecodeError::Corrupt)?;
  Ok(u32::from_be_bytes(slice.try_into().unwrap()))
}

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, DecodeError> {
  let slice = bytes.get(offset..offset + 8).ok_or(DecodeError::Corrupt)?;
  Ok(u64::from_be_bytes(slice.try_into().unwrap()))
}

fn take_u16(rest: &mut &[u8]) -> Result<u16, DecodeError> {
  if rest.len() < 2 {
    return Err(DecodeError::Corrupt);
  }
  let value = u16::from_be_bytes(rest[..2].try_into().unwrap());
  *rest = &rest[2..];
  Ok(value)
}

fn take_u32(rest: &mut &[u8]) -> Result<u32, DecodeError> {
  if rest.len() < 4 {
    return Err(DecodeError::Corrupt);
  }
  let value = u32::from_be_bytes(rest[..4].try_into().unwrap());
  *rest = &rest[4..];
  Ok(value)
}

fn take_u64(rest: &mut &[u8]) -> Result<u64, DecodeError> {
  if rest.len() < 8 {
    return Err(DecodeError::Corrupt);
  }
  let value = u64::from_be_bytes(rest[..8].try_into().unwrap());
  *rest = &rest[8..];
  Ok(value)
}

fn take_sized(rest: &mut &[u8], size: usize) -> Result<u64, DecodeError> {
  match size {
    0 => Ok(0),
    4 => Ok(u64::from(take_u32(rest)?)),
    8 => take_u64(rest),
    _ => Err(DecodeError::Corrupt),
  }
}

#[cfg(test)]
mod tests {
  use super::super::{decode, decode_frames};
  use crate::rav1d::Av1PixelFormat;

  fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests")
      .join(name);
    std::fs::read(&path)
      .unwrap_or_else(|_| panic!("missing {}", path.display()))
  }

  fn near(pixel: [u8; 4], expected: [u8; 4]) -> bool {
    pixel
      .iter()
      .zip(expected)
      .all(|(got, want)| got.abs_diff(want) <= 3)
  }

  #[test]
  fn avis_sequence_uses_the_media_timescale() {
    let bytes = fixture("wpt/suite/webcodecs/four-colors-flip.avif");
    let still = decode(&bytes, true).unwrap();
    assert_eq!(still.raster.width, 320);
    assert_eq!(still.raster.height, 240);
    assert!(near(still.raster.pixel_u8(0, 0), [255, 255, 0, 255]));
    assert!(near(still.raster.pixel_u8(319, 0), [255, 0, 0, 255]));
    assert!(near(still.raster.pixel_u8(0, 239), [0, 0, 255, 255]));
    assert!(near(still.raster.pixel_u8(319, 239), [0, 255, 0, 255]));

    let frames = decode_frames(&bytes, true).unwrap();
    assert!(!frames.animated);
    assert_eq!(frames.repetition_count, 0.0);
    assert_eq!(frames.frames.len(), 1);
    assert_eq!(frames.frames[0].duration_us, None);
    assert_eq!(
      frames.frames[0].yuv.as_ref().map(|picture| picture.format),
      Some(Av1PixelFormat::I444)
    );
    let sequence = frames.sequence.expect("sequence track");
    assert!(sequence.animated);
    assert!(sequence.repetition_count.is_infinite());
    assert_eq!(sequence.frames.len(), 7);
    assert!(sequence.sequence.is_none());
    for frame in &sequence.frames {
      assert_eq!(frame.duration_us, Some(10_000.0));
      assert_eq!(frame.raster.width, 320);
      assert_eq!(frame.raster.height, 240);
      assert_eq!(
        frame.yuv.as_ref().map(|picture| picture.format),
        Some(Av1PixelFormat::I444)
      );
    }
    assert!(near(
      sequence.frames[0].raster.pixel_u8(0, 0),
      [255, 255, 0, 255]
    ));
    assert!(near(
      sequence.frames[1].raster.pixel_u8(319, 239),
      [0, 255, 0, 255]
    ));

    let red = fixture("fixtures/images/red.avif");
    let still = decode_frames(&red, true).unwrap();
    assert_eq!(still.frames.len(), 1);
    assert!(!still.animated);
    assert!(still.sequence.is_none());
  }
}
