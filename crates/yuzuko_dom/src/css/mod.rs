//! CSS values for DOM geometry.
//!
//! `numeric` resolves math functions and lengths. `transform` parses a
//! `<transform-list>` for `DOMMatrix`. SVG length resolution uses `numeric`.

#[macro_use]
pub(crate) mod numeric;
pub(crate) mod transform;

pub use numeric::{BoxSize, FontMetrics, LengthResolution, resolve_px};
