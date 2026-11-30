//! The one fontique scan of installed fonts.
//!
//! Canvas text and SVG both read generic families from this collection. A
//! later `FontContext::new()` can report an empty generic map, so the scan
//! happens once per process.

use std::sync::OnceLock;

use parley::FontContext;
use parley::GenericFamily;

/// An installed face fontique selected for a generic family.
#[derive(Clone)]
pub(crate) struct PlatformFace {
  pub(crate) name: String,
  pub(crate) bytes: Vec<u8>,
}

const GENERICS: [GenericFamily; 5] = [
  GenericFamily::SansSerif,
  GenericFamily::Serif,
  GenericFamily::Monospace,
  GenericFamily::Cursive,
  GenericFamily::Fantasy,
];

/// A clone of the process-wide system scan.
///
/// Document faces and `FontFace` bytes are registered on the clone. They do
/// not change this scan.
pub(crate) fn system_context() -> FontContext {
  static FONTS: OnceLock<FontContext> = OnceLock::new();
  FONTS.get_or_init(FontContext::new).clone()
}

/// `sans-serif`, `serif`, `monospace`, `cursive`, and `fantasy`, in that order.
pub(crate) fn generic_faces() -> [(GenericFamily, Option<PlatformFace>); 5] {
  let mut fonts = system_context();
  let mut out = GENERICS.map(|generic| (generic, None));
  for (generic, face) in &mut out {
    *face = face_in(&mut fonts, *generic);
  }
  out
}

fn face_in(
  fonts: &mut FontContext,
  generic: GenericFamily,
) -> Option<PlatformFace> {
  let (name, font) = {
    let id = fonts.collection.generic_families(generic).next()?;
    let family = fonts.collection.family(id)?;
    let name = family.name().to_string();
    let font = family.default_font().cloned()?;
    (name, font)
  };
  if name.is_empty() {
    return None;
  }
  let blob = font.load(Some(&mut fonts.source_cache))?;
  let bytes = blob.as_ref().to_vec();
  if bytes.is_empty() {
    return None;
  }
  Some(PlatformFace { name, bytes })
}
