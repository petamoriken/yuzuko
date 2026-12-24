//! cSHAKE (NIST SP 800-185), and TurboSHAKE and KangarooTwelve (RFC 9861).

use super::modern::bytepad;
use super::modern::encode_string;
use super::modern::sponge;

/// Rounds of Keccak-p[1600] that TurboSHAKE and KangarooTwelve run.
const TURBO_ROUNDS: usize = 12;

/// Bytes in one KangarooTwelve chunk.
const CHUNK: usize = 8192;

/// The sponge rate in bytes for a 128-bit or a 256-bit security level.
fn rate(bits: u32) -> usize {
  if bits == 128 { 168 } else { 136 }
}

/// cSHAKE128 or cSHAKE256. It is SHAKE when both strings are empty.
pub(crate) fn cshake(
  bits: u32,
  data: &[u8],
  function_name: &[u8],
  customization: &[u8],
  out_len: usize,
) -> Vec<u8> {
  let rate = rate(bits);
  if function_name.is_empty() && customization.is_empty() {
    return sponge::<24>(rate, 0x1f, data, out_len);
  }
  let mut prefix = encode_string(function_name);
  prefix.extend(encode_string(customization));
  let mut input = bytepad(&prefix, rate);
  input.extend_from_slice(data);
  sponge::<24>(rate, 0x04, &input, out_len)
}

/// TurboSHAKE128 or TurboSHAKE256. `domain` is from 0x01 through 0x7F.
pub(crate) fn turboshake(
  bits: u32,
  data: &[u8],
  domain: u8,
  out_len: usize,
) -> Vec<u8> {
  sponge::<TURBO_ROUNDS>(rate(bits), domain, data, out_len)
}

/// `value` in big-endian bytes without leading zeros, then their count.
fn length_encode(value: usize) -> Vec<u8> {
  let bytes = value.to_be_bytes();
  let skip = bytes.iter().take_while(|byte| **byte == 0).count();
  let mut out = bytes[skip..].to_vec();
  out.push((bytes.len() - skip) as u8);
  out
}

/// KT128 or KT256.
pub(crate) fn kangaroo_twelve(
  bits: u32,
  data: &[u8],
  customization: &[u8],
  out_len: usize,
) -> Vec<u8> {
  let mut input = data.to_vec();
  input.extend_from_slice(customization);
  input.extend(length_encode(customization.len()));
  if input.len() <= CHUNK {
    return turboshake(bits, &input, 0x07, out_len);
  }
  // The first chunk goes into the final node as it is, and each later chunk
  // as its chaining value.
  let (first, rest) = input.split_at(CHUNK);
  let mut node = first.to_vec();
  node.extend_from_slice(&[0x03, 0, 0, 0, 0, 0, 0, 0]);
  let mut chunks = 0;
  for chunk in rest.chunks(CHUNK) {
    node.extend(turboshake(bits, chunk, 0x0b, bits as usize / 4));
    chunks += 1;
  }
  node.extend(length_encode(chunks));
  node.extend_from_slice(&[0xff, 0xff]);
  turboshake(bits, &node, 0x06, out_len)
}
