//! DualShock 4 and DualSense report layout, and a device-frame orientation.
//!
//! Offsets follow the Linux `hid-playstation` input reports. The first byte is
//! the report id. Position is never produced: these sensors have no origin.

use std::time::Instant;

const GYRO_LSB_PER_DEG: f32 = 1024.0;
const ACCEL_LSB_PER_G: f32 = 8192.0;
const GRAVITY: f32 = 9.80665;
/// Mode `0x26` is the DualSense vibration-after-resistance effect.
const TRIGGER_VIBRATE: u8 = 0x26;
/// Both trigger blocks are valid. Rumble flags stay clear.
const TRIGGER_FLAGS: u8 = 0x0c;
const OUTPUT_CRC_SEED: u8 = 0xA2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
  Plain,
  DualShock4,
  DualSense,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bus {
  Usb,
  Bluetooth,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Motion {
  pub gyro: [f32; 3],
  pub accel: [f32; 3],
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Touch {
  pub touch_id: u32,
  pub surface_id: u32,
  pub x: f32,
  pub y: f32,
  pub width: f32,
  pub height: f32,
  pub has_surface: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Pose {
  pub has_orientation: bool,
  pub has_position: bool,
  pub orientation: Option<[f32; 4]>,
  pub position: Option<[f32; 3]>,
  pub angular_velocity: Option<[f32; 3]>,
  pub linear_velocity: Option<[f32; 3]>,
  pub angular_acceleration: Option<[f32; 3]>,
  pub linear_acceleration: Option<[f32; 3]>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Report {
  pub motion: Motion,
  pub touches: Vec<Touch>,
}

pub(crate) fn kind(vendor: u16, product: u16) -> Kind {
  match (vendor, product) {
    (0x054c, 0x0ce6 | 0x0df2) => Kind::DualSense,
    (0x054c, 0x05c4 | 0x09cc) => Kind::DualShock4,
    _ => Kind::Plain,
  }
}

pub(crate) fn reads_hid(kind: Kind) -> bool {
  matches!(kind, Kind::DualShock4 | Kind::DualSense)
}

/// Joy-Con Grip is not a side. Every other id stays empty.
pub(crate) fn hand(vendor: u16, product: u16) -> &'static str {
  match (vendor, product) {
    (0x057e, 0x2006) => "left",
    (0x057e, 0x2007) => "right",
    _ => "",
  }
}

pub(crate) fn parse(kind: Kind, report: &[u8]) -> Option<Report> {
  let body = body(kind, report)?;
  let motion = motion(kind, body)?;
  let touches = touches(kind, body);
  Some(Report { motion, touches })
}

/// USB output report `0x02`, or Bluetooth `0x31` with the CRC the pad checks.
/// Trigger magnitudes are not copied onto the rumble motors.
pub(crate) fn trigger_report(
  bus: Bus,
  left: f32,
  right: f32,
  seq: u8,
) -> Vec<u8> {
  let mut common = [0u8; 47];
  common[0] = TRIGGER_FLAGS;
  write_trigger(&mut common[10..21], right);
  write_trigger(&mut common[21..32], left);
  match bus {
    Bus::Usb => {
      let mut out = vec![0u8; 63];
      out[0] = 0x02;
      out[1..48].copy_from_slice(&common);
      out
    }
    Bus::Bluetooth => {
      let mut out = vec![0u8; 78];
      out[0] = 0x31;
      out[1] = (seq & 0x0f) << 4;
      out[2] = 0x10;
      out[3..50].copy_from_slice(&common);
      let crc = crc32_seed(OUTPUT_CRC_SEED, &out[..74]);
      out[74..78].copy_from_slice(&crc.to_le_bytes());
      out
    }
  }
}

pub(crate) struct Filter {
  quat: [f32; 4],
  seeded: bool,
  prev_gyro: Option<[f32; 3]>,
  last: Option<Instant>,
}

impl Filter {
  pub(crate) fn new() -> Self {
    Self {
      quat: [0.0, 0.0, 0.0, 1.0],
      seeded: false,
      prev_gyro: None,
      last: None,
    }
  }

  pub(crate) fn push(&mut self, motion: Motion, now: Instant) -> Pose {
    let dt = match self.last.replace(now) {
      Some(prev) => now.saturating_duration_since(prev).as_secs_f32().min(0.1),
      None => 0.0,
    };
    self.step(motion, dt)
  }

  fn step(&mut self, motion: Motion, dt: f32) -> Pose {
    if !self.seeded {
      self.quat = tilt_from_accel(motion.accel);
      self.seeded = true;
    } else if dt > 0.0 {
      self.quat = integrate(self.quat, motion.gyro, dt);
    }
    let angular_acceleration = match self.prev_gyro {
      Some(prev) if dt >= 1.0e-4 => {
        Some(scale(sub(motion.gyro, prev), 1.0 / dt))
      }
      _ => None,
    };
    self.prev_gyro = Some(motion.gyro);
    Pose {
      has_orientation: true,
      has_position: false,
      orientation: Some(self.quat),
      position: None,
      angular_velocity: Some(motion.gyro),
      linear_velocity: None,
      angular_acceleration,
      linear_acceleration: Some(motion.accel),
    }
  }
}

fn body(kind: Kind, report: &[u8]) -> Option<&[u8]> {
  match kind {
    Kind::DualSense if report.len() >= 64 && report[0] == 0x01 => {
      Some(&report[1..])
    }
    Kind::DualSense if report.len() >= 78 && report[0] == 0x31 => {
      Some(&report[2..])
    }
    Kind::DualShock4 if report.len() >= 64 && report[0] == 0x01 => {
      Some(&report[1..])
    }
    Kind::DualShock4 if report.len() >= 78 && report[0] == 0x11 => {
      Some(&report[3..])
    }
    _ => None,
  }
}

fn motion(kind: Kind, body: &[u8]) -> Option<Motion> {
  let gyro_at = match kind {
    Kind::DualSense => 15,
    Kind::DualShock4 => 12,
    Kind::Plain => return None,
  };
  let accel_at = gyro_at + 6;
  Some(Motion {
    gyro: [
      gyro(i16_at(body, gyro_at)?),
      gyro(i16_at(body, gyro_at + 2)?),
      gyro(i16_at(body, gyro_at + 4)?),
    ],
    accel: [
      accel(i16_at(body, accel_at)?),
      accel(i16_at(body, accel_at + 2)?),
      accel(i16_at(body, accel_at + 4)?),
    ],
  })
}

fn touches(kind: Kind, body: &[u8]) -> Vec<Touch> {
  match kind {
    Kind::DualShock4 => {
      if body.len() < 43 || body[32] == 0 {
        return Vec::new();
      }
      points(&body[34..43], 1920.0, 942.0)
    }
    Kind::DualSense => {
      if body.len() < 40 {
        return Vec::new();
      }
      points(&body[32..40], 1920.0, 1080.0)
    }
    Kind::Plain => Vec::new(),
  }
}

fn points(bytes: &[u8], width: f32, height: f32) -> Vec<Touch> {
  let mut found = Vec::new();
  let mut offset = 0;
  while offset + 4 <= bytes.len() {
    if let Some(touch) = point(&bytes[offset..offset + 4], width, height) {
      found.push(touch);
    }
    offset += 4;
  }
  found
}

fn point(bytes: &[u8], width: f32, height: f32) -> Option<Touch> {
  if bytes[0] & 0x80 != 0 {
    return None;
  }
  let x = u16::from(bytes[1]) | (u16::from(bytes[2] & 0x0f) << 8);
  let y = u16::from(bytes[2] >> 4) | (u16::from(bytes[3]) << 4);
  Some(Touch {
    touch_id: u32::from(bytes[0] & 0x7f),
    surface_id: 0,
    x: unit(x, width),
    y: unit(y, height),
    width,
    height,
    has_surface: true,
  })
}

fn unit(value: u16, span: f32) -> f32 {
  if span <= 0.0 {
    return 0.0;
  }
  (f32::from(value) / span) * 2.0 - 1.0
}

fn i16_at(bytes: &[u8], offset: usize) -> Option<i16> {
  let end = offset.checked_add(2)?;
  let raw: [u8; 2] = bytes.get(offset..end)?.try_into().ok()?;
  Some(i16::from_le_bytes(raw))
}

fn gyro(raw: i16) -> f32 {
  (f32::from(raw) / GYRO_LSB_PER_DEG) * (std::f32::consts::PI / 180.0)
}

fn accel(raw: i16) -> f32 {
  (f32::from(raw) / ACCEL_LSB_PER_G) * GRAVITY
}

fn write_trigger(block: &mut [u8], magnitude: f32) {
  let magnitude = magnitude.clamp(0.0, 1.0);
  if magnitude <= 0.0 {
    return;
  }
  let amplitude = ((magnitude * 8.0).round() as u8).clamp(1, 8);
  block[0] = TRIGGER_VIBRATE;
  block[1] = 40;
  block[2] = amplitude;
}

fn tilt_from_accel(accel: [f32; 3]) -> [f32; 4] {
  let [x, y, z] = accel;
  let norm = (x * x + y * y + z * z).sqrt();
  if norm < 1.0 || z <= 0.0 {
    return [0.0, 0.0, 0.0, 1.0];
  }
  // Rotate measured gravity onto +Z. A resting pad whose Z axis reads +1 g
  // stays at the identity.
  let gx = x / norm;
  let gy = y / norm;
  let gz = z / norm;
  let dot = gz.clamp(-1.0, 1.0);
  if dot > 0.9999 {
    return [0.0, 0.0, 0.0, 1.0];
  }
  let axis_x = gy;
  let axis_y = -gx;
  let axis_norm = (axis_x * axis_x + axis_y * axis_y).sqrt();
  if axis_norm < 1.0e-6 {
    return [0.0, 0.0, 0.0, 1.0];
  }
  let angle = dot.acos();
  let half = angle * 0.5;
  let scale = half.sin() / axis_norm;
  normalize([axis_x * scale, axis_y * scale, 0.0, half.cos()])
}

fn integrate(quat: [f32; 4], gyro: [f32; 3], dt: f32) -> [f32; 4] {
  let [x, y, z, w] = quat;
  let [gx, gy, gz] = gyro;
  let half = 0.5 * dt;
  normalize([
    x + half * (w * gx + y * gz - z * gy),
    y + half * (w * gy + z * gx - x * gz),
    z + half * (w * gz + x * gy - y * gx),
    w + half * (-x * gx - y * gy - z * gz),
  ])
}

fn sub(left: [f32; 3], right: [f32; 3]) -> [f32; 3] {
  [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

fn scale(value: [f32; 3], factor: f32) -> [f32; 3] {
  [value[0] * factor, value[1] * factor, value[2] * factor]
}

fn normalize(quat: [f32; 4]) -> [f32; 4] {
  let [x, y, z, w] = quat;
  let norm = (x * x + y * y + z * z + w * w).sqrt();
  if norm < 1.0e-8 {
    return [0.0, 0.0, 0.0, 1.0];
  }
  [x / norm, y / norm, z / norm, w / norm]
}

/// `crc32_le` from `0xFFFFFFFF` over `seed` then `data`, then bitwise not.
fn crc32_seed(seed: u8, data: &[u8]) -> u32 {
  let crc = crc32_le(0xFFFF_FFFF, &[seed]);
  !crc32_le(crc, data)
}

fn crc32_le(mut crc: u32, data: &[u8]) -> u32 {
  for &byte in data {
    crc ^= u32::from(byte);
    for _ in 0..8 {
      let mask = (crc & 1).wrapping_neg();
      crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
    }
  }
  crc
}

#[cfg(test)]
mod tests {
  use super::{Bus, Kind, crc32_seed, gyro, hand, kind, parse, trigger_report};

  fn put_i16(bytes: &mut [u8], offset: usize, value: i16) {
    let raw = value.to_le_bytes();
    bytes[offset] = raw[0];
    bytes[offset + 1] = raw[1];
  }

  #[test]
  fn ids_select_hand_and_report_kind() {
    assert_eq!(kind(0x054c, 0x0ce6), Kind::DualSense);
    assert_eq!(kind(0x054c, 0x0df2), Kind::DualSense);
    assert_eq!(kind(0x054c, 0x05c4), Kind::DualShock4);
    assert_eq!(kind(0x054c, 0x09cc), Kind::DualShock4);
    assert_eq!(kind(0x045e, 0x02fd), Kind::Plain);
    assert_eq!(hand(0x057e, 0x2006), "left");
    assert_eq!(hand(0x057e, 0x2007), "right");
    assert_eq!(hand(0x054c, 0x0ce6), "");
  }

  #[test]
  fn dualsense_usb_scales_motion_and_touch() {
    let mut report = vec![0u8; 64];
    report[0] = 0x01;
    put_i16(&mut report, 16, 1024);
    put_i16(&mut report, 22, 8192);
    report[33] = 2;
    report[34] = 0xc0;
    report[35] = 0xc3;
    report[36] = 0x21;
    report[37] = 0x80;
    let parsed = parse(Kind::DualSense, &report).unwrap();
    assert!((parsed.motion.gyro[0] - gyro(1024)).abs() < 1.0e-6);
    assert!((parsed.motion.accel[0] - 9.80665).abs() < 1.0e-4);
    assert_eq!(parsed.touches.len(), 1);
    assert_eq!(parsed.touches[0].touch_id, 2);
    assert!(parsed.touches[0].x.abs() < 1.0e-4);
    assert!(parsed.touches[0].y.abs() < 1.0e-3);
    assert_eq!(parsed.touches[0].width, 1920.0);
    assert_eq!(parsed.touches[0].height, 1080.0);
  }

  #[test]
  fn dualshock4_uses_the_latest_touch_packet() {
    let mut report = vec![0u8; 64];
    report[0] = 0x01;
    put_i16(&mut report, 13, 1024);
    report[33] = 2;
    report[35] = 1;
    report[36] = 0xc0;
    report[37] = 0x73;
    report[38] = 0x1d;
    report[39] = 0x80;
    let parsed = parse(Kind::DualShock4, &report).unwrap();
    assert_eq!(parsed.touches.len(), 1);
    assert_eq!(parsed.touches[0].touch_id, 1);
    assert_eq!(parsed.touches[0].height, 942.0);
    assert!(parsed.touches[0].x.abs() < 1.0e-4);
  }

  #[test]
  fn an_unknown_report_id_is_ignored() {
    assert!(parse(Kind::DualSense, &[0x05; 64]).is_none());
    assert!(parse(Kind::Plain, &[0x01; 64]).is_none());
  }

  #[test]
  fn trigger_report_does_not_enable_rumble() {
    let report = trigger_report(Bus::Usb, 0.0, 1.0, 0);
    assert_eq!(report.len(), 63);
    assert_eq!(report[0], 0x02);
    assert_eq!(report[1], 0x0c);
    assert_eq!(report[3], 0);
    assert_eq!(report[4], 0);
    assert_eq!(&report[11..14], &[0x26, 40, 8]);
    assert_eq!(report[22], 0x00);
    let both = trigger_report(Bus::Usb, 0.5, 0.0, 0);
    assert_eq!(&both[22..25], &[0x26, 40, 4]);
    assert_eq!(both[11], 0x00);
    let bluetooth = trigger_report(Bus::Bluetooth, 1.0, 1.0, 1);
    assert_eq!(bluetooth.len(), 78);
    assert_eq!(bluetooth[0], 0x31);
    assert_eq!(bluetooth[1], 0x10);
    assert_eq!(bluetooth[2], 0x10);
    assert_eq!(bluetooth[3], 0x0c);
    assert_eq!(crc32_seed(0xA2, b"abc"), 0x0c43_9642);
  }

  #[test]
  fn orientation_starts_from_accel_and_then_gyro() {
    let mut filter = super::Filter::new();
    let rest = super::Motion {
      gyro: [0.0, 0.0, 0.0],
      accel: [0.0, 0.0, 9.80665],
    };
    let first = filter.step(rest, 0.0);
    let quat = first.orientation.unwrap();
    assert!(quat[3] > 0.999);
    assert!(first.angular_acceleration.is_none());
    assert!(first.position.is_none());
    assert!(!first.has_position);
    let spun = super::Motion {
      gyro: [1.0, 0.0, 0.0],
      accel: rest.accel,
    };
    let second = filter.step(spun, 0.5);
    let alpha = second.angular_acceleration.unwrap();
    assert!((alpha[0] - 2.0).abs() < 1.0e-5);
    assert_eq!(second.angular_velocity.unwrap()[0], 1.0);
  }
}
