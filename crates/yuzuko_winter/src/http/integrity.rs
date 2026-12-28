//! Subresource Integrity, as `fetch` checks it.

use sha2::{Digest, Sha256, Sha384, Sha512};
use yuzuko_core::base64::decode_forgiving;

/// Whether `bytes` satisfy `metadata`.
///
/// Only the digests of the strongest algorithm named count. Metadata that
/// names none of `sha256`, `sha384`, and `sha512` asks for nothing.
pub(crate) fn matches(metadata: &str, bytes: &[u8]) -> bool {
  let mut strongest = 0;
  let mut expected = Vec::new();
  for item in metadata.split_ascii_whitespace() {
    let item = item.split('?').next().unwrap_or(item);
    let Some((algorithm, digest)) = item.split_once('-') else {
      continue;
    };
    let bits = match algorithm.to_ascii_lowercase().as_str() {
      "sha256" => 256,
      "sha384" => 384,
      "sha512" => 512,
      _ => continue,
    };
    if bits > strongest {
      strongest = bits;
      expected.clear();
    }
    if bits == strongest {
      expected.push(digest);
    }
  }
  let actual = match strongest {
    256 => Sha256::digest(bytes).to_vec(),
    384 => Sha384::digest(bytes).to_vec(),
    512 => Sha512::digest(bytes).to_vec(),
    _ => return true,
  };
  expected.into_iter().any(|digest| {
    // Both base64 alphabets are accepted.
    let digest = digest.replace('-', "+").replace('_', "/");
    decode_forgiving(&digest).is_ok_and(|digest| digest == actual)
  })
}
