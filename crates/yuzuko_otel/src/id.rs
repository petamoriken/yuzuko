//! Trace and span ids, the W3C `traceparent` header, samplers, and the
//! timestamps the exporters write.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::config::Sampler;

static FALLBACK: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceParent {
  pub trace_id: [u8; 16],
  pub span_id: [u8; 8],
  pub sampled: bool,
}

pub fn random_id<const N: usize>() -> [u8; N] {
  let mut bytes = [0; N];
  if getrandom::fill(&mut bytes).is_err() {
    let tick = FALLBACK.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|duration| duration.as_nanos())
      .unwrap_or(0);
    let mixed = nanos ^ ((tick as u128) << 17) ^ 0xA5A5_5A5A_C3C3_3C3C;
    for (index, byte) in bytes.iter_mut().enumerate() {
      *byte = (mixed >> ((index % 16) * 8)) as u8;
    }
  }
  if bytes.iter().all(|byte| *byte == 0) {
    bytes[0] = 1;
  }
  bytes
}

pub fn parse_traceparent(value: &str) -> Option<TraceParent> {
  let value = value.trim();
  if value.len() != 55 {
    return None;
  }
  let bytes = value.as_bytes();
  if bytes[2] != b'-' || bytes[35] != b'-' || bytes[52] != b'-' {
    return None;
  }
  if !value[..2].eq_ignore_ascii_case("00") {
    return None;
  }
  let trace_id = hex_array::<16>(&value[3..35])?;
  let span_id = hex_array::<8>(&value[36..52])?;
  let flags = hex_array::<1>(&value[53..55])?;
  if trace_id == [0; 16] || span_id == [0; 8] {
    return None;
  }
  Some(TraceParent {
    trace_id,
    span_id,
    sampled: flags[0] & 0x01 == 0x01,
  })
}

pub fn format_traceparent(
  trace_id: &[u8; 16],
  span_id: &[u8; 8],
  sampled: bool,
) -> String {
  format!(
    "00-{}-{}-{:02x}",
    hex(trace_id),
    hex(span_id),
    u8::from(sampled)
  )
}

pub fn should_sample(
  sampler: Sampler,
  ratio: f64,
  trace_id: &[u8; 16],
  parent_sampled: Option<bool>,
) -> bool {
  match sampler {
    Sampler::AlwaysOn => true,
    Sampler::AlwaysOff => false,
    Sampler::Ratio => ratio_sample(trace_id, ratio),
    Sampler::ParentAlwaysOn => parent_sampled.unwrap_or(true),
    Sampler::ParentAlwaysOff => parent_sampled.unwrap_or(false),
    Sampler::ParentRatio => match parent_sampled {
      Some(sampled) => sampled,
      None => ratio_sample(trace_id, ratio),
    },
  }
}

pub fn ratio_sample(trace_id: &[u8; 16], ratio: f64) -> bool {
  if ratio >= 1.0 {
    return true;
  }
  if ratio <= 0.0 {
    return false;
  }
  let mut tail = [0; 8];
  tail.copy_from_slice(&trace_id[8..]);
  let value = u64::from_be_bytes(tail);
  let threshold = (ratio * (u64::MAX as f64)) as u64;
  value < threshold
}

pub fn unix_nanos_now() -> u64 {
  std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|duration| duration.as_nanos() as u64)
    .unwrap_or(0)
}

pub fn rfc3339_nanos(nanos: u64) -> String {
  let secs = nanos / 1_000_000_000;
  let nsec = nanos % 1_000_000_000;
  let days = (secs / 86_400) as i64;
  let tod = secs % 86_400;
  let (year, month, day) = civil_from_days(days);
  let hour = tod / 3600;
  let minute = (tod % 3600) / 60;
  let second = tod % 60;
  format!(
    "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{nsec:09}Z"
  )
}

fn civil_from_days(mut z: i64) -> (i32, u32, u32) {
  z += 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = (z - era * 146_097) as u64;
  let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
  let y = yoe as i64 + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let day = doy - (153 * mp + 2) / 5 + 1;
  let month = if mp < 10 { mp + 3 } else { mp - 9 };
  let year = if month <= 2 { y + 1 } else { y };
  (year as i32, month as u32, day as u32)
}

pub fn hex(bytes: &[u8]) -> String {
  const HEX: &[u8; 16] = b"0123456789abcdef";
  let mut out = String::with_capacity(bytes.len() * 2);
  for byte in bytes {
    out.push(HEX[(byte >> 4) as usize] as char);
    out.push(HEX[(byte & 0x0f) as usize] as char);
  }
  out
}

fn hex_array<const N: usize>(text: &str) -> Option<[u8; N]> {
  if text.len() != N * 2 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
    return None;
  }
  let mut out = [0; N];
  for (index, byte) in out.iter_mut().enumerate() {
    *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
  }
  Some(out)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn w3c_traceparent_round_trip() {
    let header = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let parsed = parse_traceparent(header).unwrap();
    assert!(parsed.sampled);
    assert_eq!(hex(&parsed.trace_id), "4bf92f3577b34da6a3ce929d0e0e4736");
    assert_eq!(hex(&parsed.span_id), "00f067aa0ba902b7");
    assert_eq!(
      format_traceparent(&parsed.trace_id, &parsed.span_id, true),
      header
    );
    assert!(parse_traceparent(&header.to_ascii_uppercase()).is_some());
    assert!(parse_traceparent(&format!("{header}ff")).is_none());
    assert!(
      parse_traceparent(
        "00-00000000000000000000000000000000-00f067aa0ba902b7-01"
      )
      .is_none()
    );
  }

  #[test]
  fn epoch_formats_as_rfc3339() {
    assert_eq!(rfc3339_nanos(0), "1970-01-01T00:00:00.000000000Z");
  }

  #[test]
  fn ratio_bounds() {
    let id = [0x11; 16];
    assert!(ratio_sample(&id, 1.0));
    assert!(!ratio_sample(&id, 0.0));
  }
}
