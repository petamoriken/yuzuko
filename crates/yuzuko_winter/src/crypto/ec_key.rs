//! NIST P-256, P-384, and P-521 keys for ECDSA and ECDH.
//!
//! Private keys are PKCS#8. Public keys are SPKI. `raw` is the uncompressed
//! SEC1 point, `04 || x || y`.

use p256::elliptic_curve::Generate;
use p256::elliptic_curve::rand_core::TryCryptoRng;
use p256::elliptic_curve::rand_core::TryRng;
use p256::pkcs8::DecodePrivateKey;
use p256::pkcs8::DecodePublicKey;
use p256::pkcs8::EncodePrivateKey;
use p256::pkcs8::EncodePublicKey;

#[derive(Debug)]
pub enum EcError {
  Data,
  Operation,
  Unsupported,
}

pub struct EcJwk {
  pub crv: String,
  pub x: String,
  pub y: String,
  pub d: Option<String>,
}

struct SysRng;

impl TryRng for SysRng {
  type Error = getrandom::Error;

  fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
    let mut bytes = [0u8; 4];
    self.try_fill_bytes(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
  }

  fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
    let mut bytes = [0u8; 8];
    self.try_fill_bytes(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
  }

  fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
    getrandom::fill(dest)
  }
}

impl TryCryptoRng for SysRng {}

pub fn coordinate_len(curve: &str) -> Option<usize> {
  Some(match curve {
    "P-256" => 32,
    "P-384" => 48,
    "P-521" => 66,
    _ => return None,
  })
}

pub fn generate(curve: &str) -> Result<(Vec<u8>, Vec<u8>), EcError> {
  match curve {
    "P-256" => generate_p256(),
    "P-384" => generate_p384(),
    "P-521" => generate_p521(),
    _ => Err(EcError::Unsupported),
  }
}

pub fn raw_public(curve: &str, spki: &[u8]) -> Result<Vec<u8>, EcError> {
  match curve {
    "P-256" => raw_p256(spki),
    "P-384" => raw_p384(spki),
    "P-521" => raw_p521(spki),
    _ => Err(EcError::Unsupported),
  }
}

pub fn import_raw(curve: &str, raw: &[u8]) -> Result<Vec<u8>, EcError> {
  let len = coordinate_len(curve).ok_or(EcError::Unsupported)?;
  if raw.len() != 1 + len * 2 || raw.first() != Some(&0x04) {
    return Err(EcError::Data);
  }
  match curve {
    "P-256" => import_raw_p256(raw),
    "P-384" => import_raw_p384(raw),
    "P-521" => import_raw_p521(raw),
    _ => Err(EcError::Unsupported),
  }
}

pub fn private_ok(curve: &str, pkcs8: &[u8]) -> Result<(), EcError> {
  // Parsing also checks that the curve OID matches.
  let _ = raw_from_private(curve, pkcs8)?;
  Ok(())
}

/// SPKI with the public point in uncompressed form.
///
/// A compressed point is re-encoded. An uncompressed point is kept as the
/// original bytes so export stays byte-identical.
pub fn normalize_spki(curve: &str, spki: &[u8]) -> Result<Vec<u8>, EcError> {
  match curve {
    "P-256" => normalize_spki_curve::<p256::NistP256>(spki),
    "P-384" => normalize_spki_curve::<p384::NistP384>(spki),
    "P-521" => normalize_spki_curve::<p521::NistP521>(spki),
    _ => Err(EcError::Unsupported),
  }
}

fn normalize_spki_curve<C>(spki: &[u8]) -> Result<Vec<u8>, EcError>
where
  C: p256::elliptic_curve::CurveArithmetic + p256::pkcs8::AssociatedOid,
  p256::elliptic_curve::AffinePoint<C>:
    p256::elliptic_curve::sec1::FromSec1Point<C>
      + p256::elliptic_curve::sec1::ToSec1Point<C>,
  p256::elliptic_curve::FieldBytesSize<C>:
    p256::elliptic_curve::sec1::ModulusSize,
{
  use p256::elliptic_curve::sec1::ToSec1Point;
  let key = p256::elliptic_curve::PublicKey::<C>::from_public_key_der(spki)
    .map_err(|_| EcError::Data)?;
  let point = key.to_sec1_point(false);
  let point = point.as_bytes();
  if spki.windows(point.len()).any(|window| window == point) {
    return Ok(spki.to_vec());
  }
  Ok(
    key
      .to_public_key_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

pub fn public_jwk(curve: &str, spki: &[u8]) -> Result<EcJwk, EcError> {
  let raw = raw_public(curve, spki)?;
  let (x, y) = split_point(&raw, coordinate_len(curve).unwrap_or(0))?;
  Ok(EcJwk {
    crv: curve.to_string(),
    x: crate::text::base64::encode_url(x),
    y: crate::text::base64::encode_url(y),
    d: None,
  })
}

pub fn private_jwk(curve: &str, pkcs8: &[u8]) -> Result<EcJwk, EcError> {
  let (raw, d) = raw_from_private(curve, pkcs8)?;
  let (x, y) = split_point(&raw, coordinate_len(curve).unwrap_or(0))?;
  Ok(EcJwk {
    crv: curve.to_string(),
    x: crate::text::base64::encode_url(x),
    y: crate::text::base64::encode_url(y),
    d: Some(crate::text::base64::encode_url(&d)),
  })
}

pub fn import_public_jwk(
  curve: &str,
  x: &[u8],
  y: &[u8],
) -> Result<Vec<u8>, EcError> {
  let point = uncompressed(curve, x, y)?;
  import_raw(curve, &point)
}

pub fn import_private_jwk(
  curve: &str,
  x: &[u8],
  y: &[u8],
  d: &[u8],
) -> Result<Vec<u8>, EcError> {
  let point = uncompressed(curve, x, y)?;
  match curve {
    "P-256" => import_private_p256(&point, d),
    "P-384" => import_private_p384(&point, d),
    "P-521" => import_private_p521(&point, d),
    _ => Err(EcError::Unsupported),
  }
}

pub fn sign(
  curve: &str,
  pkcs8: &[u8],
  digest: &[u8],
) -> Result<Vec<u8>, EcError> {
  let digest = fit_digest(curve, digest)?;
  match curve {
    "P-256" => sign_p256(pkcs8, &digest),
    "P-384" => sign_p384(pkcs8, &digest),
    "P-521" => sign_p521(pkcs8, &digest),
    _ => Err(EcError::Unsupported),
  }
}

pub fn verify(
  curve: &str,
  spki: &[u8],
  digest: &[u8],
  signature: &[u8],
) -> Result<bool, EcError> {
  let digest = fit_digest(curve, digest)?;
  match curve {
    "P-256" => verify_p256(spki, &digest, signature),
    "P-384" => verify_p384(spki, &digest, signature),
    "P-521" => verify_p521(spki, &digest, signature),
    _ => Err(EcError::Unsupported),
  }
}

/// ECDSA reads the digest as an integer. P-256 and P-384 orders are a whole
/// number of bytes, so a short hash is left-padded to the field and a long
/// hash keeps its leftmost field bytes. P-521's order is 521 bits. `ecdsa`
/// 0.17.1 shifts a 66-byte prehash right by 7 bits, which drops the low bits
/// of a left-padded hash, so that digest is passed through.
fn fit_digest(curve: &str, digest: &[u8]) -> Result<Vec<u8>, EcError> {
  let len = coordinate_len(curve).ok_or(EcError::Unsupported)?;
  if curve == "P-521" {
    return Ok(digest.to_vec());
  }
  let mut fitted = vec![0u8; len];
  if digest.len() >= len {
    fitted.copy_from_slice(&digest[..len]);
  } else {
    fitted[len - digest.len()..].copy_from_slice(digest);
  }
  Ok(fitted)
}

pub fn agree(
  curve: &str,
  pkcs8: &[u8],
  peer_spki: &[u8],
) -> Result<Vec<u8>, EcError> {
  match curve {
    "P-256" => agree_p256(pkcs8, peer_spki),
    "P-384" => agree_p384(pkcs8, peer_spki),
    "P-521" => agree_p521(pkcs8, peer_spki),
    _ => Err(EcError::Unsupported),
  }
}

fn uncompressed(curve: &str, x: &[u8], y: &[u8]) -> Result<Vec<u8>, EcError> {
  let len = coordinate_len(curve).ok_or(EcError::Unsupported)?;
  let x = pad(x, len)?;
  let y = pad(y, len)?;
  let mut point = Vec::with_capacity(1 + len * 2);
  point.push(0x04);
  point.extend(x);
  point.extend(y);
  Ok(point)
}

fn pad(bytes: &[u8], len: usize) -> Result<Vec<u8>, EcError> {
  if bytes.is_empty() || bytes.len() > len {
    return Err(EcError::Data);
  }
  let mut out = vec![0u8; len];
  out[len - bytes.len()..].copy_from_slice(bytes);
  Ok(out)
}

fn split_point(raw: &[u8], len: usize) -> Result<(&[u8], &[u8]), EcError> {
  if raw.len() != 1 + len * 2 || raw.first() != Some(&0x04) {
    return Err(EcError::Data);
  }
  Ok((&raw[1..1 + len], &raw[1 + len..]))
}

fn generate_p256() -> Result<(Vec<u8>, Vec<u8>), EcError> {
  let secret = p256::SecretKey::try_generate_from_rng(&mut SysRng)
    .map_err(|_| EcError::Operation)?;
  let private = secret.to_pkcs8_der().map_err(|_| EcError::Operation)?;
  let public = secret
    .public_key()
    .to_public_key_der()
    .map_err(|_| EcError::Operation)?;
  Ok((private.as_bytes().to_vec(), public.as_bytes().to_vec()))
}

fn generate_p384() -> Result<(Vec<u8>, Vec<u8>), EcError> {
  let secret = p384::SecretKey::try_generate_from_rng(&mut SysRng)
    .map_err(|_| EcError::Operation)?;
  let private = secret.to_pkcs8_der().map_err(|_| EcError::Operation)?;
  let public = secret
    .public_key()
    .to_public_key_der()
    .map_err(|_| EcError::Operation)?;
  Ok((private.as_bytes().to_vec(), public.as_bytes().to_vec()))
}

fn generate_p521() -> Result<(Vec<u8>, Vec<u8>), EcError> {
  let secret = p521::SecretKey::try_generate_from_rng(&mut SysRng)
    .map_err(|_| EcError::Operation)?;
  let private = secret.to_pkcs8_der().map_err(|_| EcError::Operation)?;
  let public = secret
    .public_key()
    .to_public_key_der()
    .map_err(|_| EcError::Operation)?;
  Ok((private.as_bytes().to_vec(), public.as_bytes().to_vec()))
}

fn raw_p256(spki: &[u8]) -> Result<Vec<u8>, EcError> {
  let key =
    p256::PublicKey::from_public_key_der(spki).map_err(|_| EcError::Data)?;
  Ok(key.to_sec1_bytes().into_vec())
}

fn raw_p384(spki: &[u8]) -> Result<Vec<u8>, EcError> {
  let key =
    p384::PublicKey::from_public_key_der(spki).map_err(|_| EcError::Data)?;
  Ok(key.to_sec1_bytes().into_vec())
}

fn raw_p521(spki: &[u8]) -> Result<Vec<u8>, EcError> {
  let key =
    p521::PublicKey::from_public_key_der(spki).map_err(|_| EcError::Data)?;
  Ok(key.to_sec1_bytes().into_vec())
}

fn import_raw_p256(raw: &[u8]) -> Result<Vec<u8>, EcError> {
  let key = p256::PublicKey::from_sec1_bytes(raw).map_err(|_| EcError::Data)?;
  Ok(
    key
      .to_public_key_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

fn import_raw_p384(raw: &[u8]) -> Result<Vec<u8>, EcError> {
  let key = p384::PublicKey::from_sec1_bytes(raw).map_err(|_| EcError::Data)?;
  Ok(
    key
      .to_public_key_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

fn import_raw_p521(raw: &[u8]) -> Result<Vec<u8>, EcError> {
  let key = p521::PublicKey::from_sec1_bytes(raw).map_err(|_| EcError::Data)?;
  Ok(
    key
      .to_public_key_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

fn raw_from_private(
  curve: &str,
  pkcs8: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), EcError> {
  match curve {
    "P-256" => {
      let secret =
        p256::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
      Ok((
        secret.public_key().to_sec1_bytes().into_vec(),
        secret.to_bytes().to_vec(),
      ))
    }
    "P-384" => {
      let secret =
        p384::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
      Ok((
        secret.public_key().to_sec1_bytes().into_vec(),
        secret.to_bytes().to_vec(),
      ))
    }
    "P-521" => {
      let secret =
        p521::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
      Ok((
        secret.public_key().to_sec1_bytes().into_vec(),
        secret.to_bytes().to_vec(),
      ))
    }
    _ => Err(EcError::Unsupported),
  }
}

fn import_private_p256(point: &[u8], d: &[u8]) -> Result<Vec<u8>, EcError> {
  let len = 32;
  let d = pad(d, len)?;
  let secret = p256::SecretKey::from_slice(&d).map_err(|_| EcError::Data)?;
  if secret.public_key().to_sec1_bytes().as_ref() != point {
    return Err(EcError::Data);
  }
  Ok(
    secret
      .to_pkcs8_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

fn import_private_p384(point: &[u8], d: &[u8]) -> Result<Vec<u8>, EcError> {
  let d = pad(d, 48)?;
  let secret = p384::SecretKey::from_slice(&d).map_err(|_| EcError::Data)?;
  if secret.public_key().to_sec1_bytes().as_ref() != point {
    return Err(EcError::Data);
  }
  Ok(
    secret
      .to_pkcs8_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

fn import_private_p521(point: &[u8], d: &[u8]) -> Result<Vec<u8>, EcError> {
  let d = pad(d, 66)?;
  let secret = p521::SecretKey::from_slice(&d).map_err(|_| EcError::Data)?;
  if secret.public_key().to_sec1_bytes().as_ref() != point {
    return Err(EcError::Data);
  }
  Ok(
    secret
      .to_pkcs8_der()
      .map_err(|_| EcError::Data)?
      .as_bytes()
      .to_vec(),
  )
}

fn sign_p256(pkcs8: &[u8], digest: &[u8]) -> Result<Vec<u8>, EcError> {
  use p256::ecdsa::signature::hazmat::RandomizedPrehashSigner;
  let secret =
    p256::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
  let signing =
    p256::ecdsa::SigningKey::from_slice(secret.to_bytes().as_slice())
      .map_err(|_| EcError::Data)?;
  let signature: p256::ecdsa::Signature =
    RandomizedPrehashSigner::sign_prehash_with_rng(
      &signing,
      &mut SysRng,
      digest,
    )
    .map_err(|_| EcError::Operation)?;
  Ok(signature.to_bytes().as_slice().to_vec())
}

fn sign_p384(pkcs8: &[u8], digest: &[u8]) -> Result<Vec<u8>, EcError> {
  use p384::ecdsa::signature::hazmat::RandomizedPrehashSigner;
  let secret =
    p384::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
  let signing =
    p384::ecdsa::SigningKey::from_slice(secret.to_bytes().as_slice())
      .map_err(|_| EcError::Data)?;
  let signature: p384::ecdsa::Signature =
    RandomizedPrehashSigner::sign_prehash_with_rng(
      &signing,
      &mut SysRng,
      digest,
    )
    .map_err(|_| EcError::Operation)?;
  Ok(signature.to_bytes().as_slice().to_vec())
}

fn sign_p521(pkcs8: &[u8], digest: &[u8]) -> Result<Vec<u8>, EcError> {
  use p521::ecdsa::signature::hazmat::RandomizedPrehashSigner;
  let secret =
    p521::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
  let signing =
    p521::ecdsa::SigningKey::from_slice(secret.to_bytes().as_slice())
      .map_err(|_| EcError::Data)?;
  let signature: p521::ecdsa::Signature =
    RandomizedPrehashSigner::sign_prehash_with_rng(
      &signing,
      &mut SysRng,
      digest,
    )
    .map_err(|_| EcError::Operation)?;
  Ok(signature.to_bytes().as_slice().to_vec())
}

fn verify_p256(
  spki: &[u8],
  digest: &[u8],
  signature: &[u8],
) -> Result<bool, EcError> {
  use p256::ecdsa::signature::hazmat::PrehashVerifier;
  let key =
    p256::PublicKey::from_public_key_der(spki).map_err(|_| EcError::Data)?;
  let verifying =
    p256::ecdsa::VerifyingKey::from_sec1_bytes(&key.to_sec1_bytes())
      .map_err(|_| EcError::Data)?;
  let Ok(signature) = p256::ecdsa::Signature::from_slice(signature) else {
    return Ok(false);
  };
  Ok(verifying.verify_prehash(digest, &signature).is_ok())
}

fn verify_p384(
  spki: &[u8],
  digest: &[u8],
  signature: &[u8],
) -> Result<bool, EcError> {
  use p384::ecdsa::signature::hazmat::PrehashVerifier;
  let key =
    p384::PublicKey::from_public_key_der(spki).map_err(|_| EcError::Data)?;
  let verifying =
    p384::ecdsa::VerifyingKey::from_sec1_bytes(&key.to_sec1_bytes())
      .map_err(|_| EcError::Data)?;
  let Ok(signature) = p384::ecdsa::Signature::from_slice(signature) else {
    return Ok(false);
  };
  Ok(verifying.verify_prehash(digest, &signature).is_ok())
}

fn verify_p521(
  spki: &[u8],
  digest: &[u8],
  signature: &[u8],
) -> Result<bool, EcError> {
  use p521::ecdsa::signature::hazmat::PrehashVerifier;
  let key =
    p521::PublicKey::from_public_key_der(spki).map_err(|_| EcError::Data)?;
  let verifying =
    p521::ecdsa::VerifyingKey::from_sec1_bytes(&key.to_sec1_bytes())
      .map_err(|_| EcError::Data)?;
  let Ok(signature) = p521::ecdsa::Signature::from_slice(signature) else {
    return Ok(false);
  };
  Ok(verifying.verify_prehash(digest, &signature).is_ok())
}

fn agree_p256(pkcs8: &[u8], peer: &[u8]) -> Result<Vec<u8>, EcError> {
  let secret =
    p256::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
  let public =
    p256::PublicKey::from_public_key_der(peer).map_err(|_| EcError::Data)?;
  let shared = p256::elliptic_curve::ecdh::diffie_hellman(
    secret.to_nonzero_scalar(),
    public.as_affine(),
  );
  Ok(shared.raw_secret_bytes().to_vec())
}

fn agree_p384(pkcs8: &[u8], peer: &[u8]) -> Result<Vec<u8>, EcError> {
  let secret =
    p384::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
  let public =
    p384::PublicKey::from_public_key_der(peer).map_err(|_| EcError::Data)?;
  let shared = p384::elliptic_curve::ecdh::diffie_hellman(
    secret.to_nonzero_scalar(),
    public.as_affine(),
  );
  Ok(shared.raw_secret_bytes().to_vec())
}

fn agree_p521(pkcs8: &[u8], peer: &[u8]) -> Result<Vec<u8>, EcError> {
  let secret =
    p521::SecretKey::from_pkcs8_der(pkcs8).map_err(|_| EcError::Data)?;
  let public =
    p521::PublicKey::from_public_key_der(peer).map_err(|_| EcError::Data)?;
  let shared = p521::elliptic_curve::ecdh::diffie_hellman(
    secret.to_nonzero_scalar(),
    public.as_affine(),
  );
  Ok(shared.raw_secret_bytes().to_vec())
}

#[cfg(test)]
mod tests {
  use super::agree;
  use super::generate;
  use super::sign;
  use super::verify;
  use sha2::Digest;
  use sha2::Sha256;

  #[test]
  fn p256_sign_and_agree() {
    let (private, public) = generate("P-256").unwrap();
    let (other_private, other_public) = generate("P-256").unwrap();
    let digest = Sha256::digest(b"hello").to_vec();
    let signature = sign("P-256", &private, &digest).unwrap();
    assert!(verify("P-256", &public, &digest, &signature).unwrap());
    assert!(
      !verify("P-256", &public, &Sha256::digest(b"nope"), &signature).unwrap()
    );
    let left = agree("P-256", &private, &other_public).unwrap();
    let right = agree("P-256", &other_private, &public).unwrap();
    assert_eq!(left, right);
    assert_eq!(left.len(), 32);
  }

  #[test]
  fn short_digest_round_trip() {
    // SHA-1 is 20 bytes. SHA-256 is 32 bytes, still short of the P-521 field.
    let cases = [("P-384", 20usize), ("P-521", 20), ("P-521", 32)];
    for (curve, len) in cases {
      let (private, public) = generate(curve).unwrap();
      let digest = vec![0xabu8; len];
      let signature = sign(curve, &private, &digest).unwrap();
      assert!(verify(curve, &public, &digest, &signature).unwrap());
      let mut other = digest.clone();
      other[0] ^= 0xff;
      assert!(!verify(curve, &public, &other, &signature).unwrap());
    }
  }

  #[test]
  fn p521_verifies_webcrypto_signatures() {
    // Vectors from WebCryptoAPI/sign_verify/ecdsa_vectors.js. The hash is
    // shorter than the 66-byte field, and verification has to use that hash.
    let spki: &[u8] = &[
      48, 129, 155, 48, 16, 6, 7, 42, 134, 72, 206, 61, 2, 1, 6, 5, 43, 129, 4,
      0, 35, 3, 129, 134, 0, 4, 0, 166, 222, 236, 251, 72, 145, 23, 241, 228,
      28, 196, 160, 100, 7, 61, 134, 115, 8, 110, 81, 219, 37, 8, 110, 141,
      183, 100, 212, 239, 246, 10, 173, 99, 88, 253, 207, 150, 122, 198, 132,
      89, 39, 94, 42, 128, 79, 142, 238, 183, 228, 196, 40, 75, 20, 81, 192,
      165, 234, 118, 254, 112, 7, 172, 5, 71, 1, 197, 237, 218, 249, 168, 158,
      124, 79, 220, 201, 36, 199, 55, 216, 245, 133, 218, 151, 3, 169, 84, 194,
      59, 231, 193, 74, 175, 166, 102, 84, 178, 86, 119, 10, 147, 142, 127, 38,
      231, 0, 198, 3, 147, 28, 123, 208, 189, 181, 208, 99, 44, 125, 30, 171,
      70, 111, 9, 217, 118, 194, 74, 50, 62, 27, 124,
    ];
    let plaintext: &[u8] = &[
      95, 77, 186, 79, 50, 12, 12, 232, 118, 114, 90, 252, 229, 251, 210, 91,
      248, 62, 90, 113, 37, 160, 140, 175, 231, 60, 62, 186, 196, 33, 119, 157,
      249, 213, 93, 24, 12, 58, 233, 148, 38, 69, 225, 216, 47, 238, 140, 157,
      41, 75, 60, 177, 160, 138, 153, 49, 32, 27, 60, 14, 129, 252, 71, 202,
      207, 131, 21, 162, 175, 102, 50, 65, 19, 195, 182, 98, 48, 195, 70, 8,
      196, 244, 89, 54, 52, 206, 2, 178, 103, 54, 34, 119, 240, 168, 64, 202,
      116, 188, 61, 26, 98, 54, 149, 44, 94, 215, 170, 248, 168, 254, 203, 221,
      250, 117, 132, 230, 151, 140, 234, 93, 42, 91, 159, 183, 241, 180, 140,
      139, 11, 229, 138, 48, 82, 2, 117, 77, 131, 118, 16, 115, 116, 121, 60,
      240, 38, 170, 238, 83, 0, 114, 125, 131, 108, 215, 30, 113, 179, 69, 221,
      178, 228, 68, 70, 255, 197, 185, 1, 99, 84, 19, 137, 13, 145, 14, 163,
      128, 152, 74, 144, 25, 16, 49, 50, 63, 22, 219, 204, 157, 107, 225, 104,
      184, 72, 133, 56, 76, 160, 62, 18, 96, 10, 193, 194, 72, 2, 138, 243,
      114, 108, 201, 52, 99, 136, 46, 168, 192, 42, 171,
    ];
    let sha1_sig: &[u8] = &[
      1, 120, 26, 23, 166, 14, 67, 18, 105, 96, 253, 57, 110, 18, 16, 145, 108,
      33, 21, 202, 68, 40, 217, 104, 56, 156, 75, 70, 193, 85, 54, 116, 206,
      147, 123, 142, 33, 112, 12, 230, 9, 50, 174, 15, 87, 92, 161, 135, 221,
      89, 119, 32, 219, 131, 158, 177, 242, 12, 126, 51, 148, 120, 117, 89,
      220, 213, 0, 32, 126, 87, 13, 245, 199, 228, 173, 159, 192, 165, 247, 32,
      101, 233, 206, 28, 158, 61, 18, 202, 94, 109, 217, 244, 79, 225, 40, 86,
      27, 117, 244, 34, 108, 79, 173, 242, 61, 131, 83, 108, 198, 105, 234, 64,
      152, 227, 115, 182, 203, 145, 156, 139, 92, 252, 5, 5, 166, 125, 150,
      178, 118, 164, 106, 61,
    ];
    let sha256_sig: &[u8] = &[
      1, 116, 219, 167, 123, 20, 215, 63, 102, 245, 113, 103, 134, 163, 229,
      168, 215, 201, 49, 68, 94, 109, 50, 10, 146, 41, 217, 97, 216, 161, 179,
      239, 209, 26, 94, 163, 60, 121, 73, 90, 197, 153, 187, 182, 138, 100, 26,
      132, 157, 88, 216, 62, 248, 84, 204, 38, 95, 166, 201, 23, 223, 246, 238,
      67, 90, 103, 1, 179, 213, 82, 125, 172, 32, 251, 10, 112, 51, 195, 254,
      121, 116, 78, 172, 239, 123, 63, 252, 39, 182, 77, 200, 99, 248, 111, 66,
      152, 44, 178, 34, 146, 69, 254, 157, 228, 138, 165, 158, 182, 83, 212,
      73, 112, 134, 217, 17, 165, 189, 39, 14, 149, 197, 30, 126, 152, 247,
      165, 134, 63, 199, 251, 6, 92,
    ];
    let sha384_sig: &[u8] = &[
      1, 247, 125, 177, 229, 19, 120, 225, 23, 197, 184, 190, 200, 160, 63,
      150, 87, 210, 68, 197, 78, 131, 121, 8, 191, 113, 1, 37, 95, 65, 81, 82,
      93, 158, 137, 207, 127, 84, 99, 27, 51, 104, 145, 157, 56, 36, 255, 159,
      127, 120, 254, 129, 35, 154, 26, 159, 222, 43, 122, 131, 233, 92, 166,
      160, 202, 17, 1, 185, 139, 29, 164, 237, 0, 236, 118, 147, 103, 233, 149,
      139, 128, 71, 212, 127, 146, 171, 139, 255, 150, 241, 51, 11, 249, 72,
      201, 34, 9, 1, 27, 140, 219, 180, 150, 212, 100, 219, 185, 22, 114, 14,
      183, 2, 189, 173, 146, 140, 153, 185, 128, 183, 101, 4, 224, 173, 28, 18,
      180, 168, 87, 49, 199, 12,
    ];
    let sha512_sig: &[u8] = &[
      0, 178, 202, 175, 103, 152, 81, 154, 157, 54, 219, 250, 254, 120, 107,
      47, 186, 28, 194, 172, 185, 149, 147, 193, 119, 179, 110, 58, 28, 238,
      183, 2, 39, 90, 226, 60, 252, 202, 10, 173, 120, 246, 182, 222, 230, 180,
      113, 139, 149, 208, 209, 167, 21, 170, 51, 120, 71, 14, 80, 181, 22, 193,
      142, 15, 51, 5, 1, 240, 7, 30, 106, 50, 134, 127, 167, 15, 105, 92, 211,
      156, 78, 135, 225, 66, 185, 228, 19, 77, 56, 116, 11, 214, 254, 227, 84,
      165, 117, 22, 126, 19, 82, 78, 148, 131, 38, 55, 145, 15, 225, 30, 83,
      168, 95, 178, 27, 145, 173, 184, 27, 177, 119, 156, 78, 43, 139, 200,
      124, 113, 125, 195, 80, 132,
    ];
    let sha1 = sha1::Sha1::digest(plaintext);
    let sha256 = Sha256::digest(plaintext);
    let sha384 = sha2::Sha384::digest(plaintext);
    let sha512 = sha2::Sha512::digest(plaintext);
    assert!(verify("P-521", spki, &sha1, sha1_sig).unwrap());
    assert!(verify("P-521", spki, &sha256, sha256_sig).unwrap());
    assert!(verify("P-521", spki, &sha384, sha384_sig).unwrap());
    assert!(verify("P-521", spki, &sha512, sha512_sig).unwrap());
    assert!(!verify("P-521", spki, &sha256, sha1_sig).unwrap());
  }
}
