//! CSS values shared by canvas geometry and SVG.
//!
//! `numeric` resolves math functions and lengths. `transform` parses a
//! `<transform-list>` for `DOMMatrix`.

#[macro_use]
pub(crate) mod numeric;
pub(crate) mod transform;
