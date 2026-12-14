//! Path construction for Canvas 2D.

pub(crate) mod path;

use kurbo::Affine;

pub(crate) fn matrix_from_affine(affine: Affine) -> yuzuko_dom::Matrix {
  let [a, b, c, d, e, f] = affine.as_coeffs();
  yuzuko_dom::Matrix { a, b, c, d, e, f }
}

pub(crate) fn affine_from_matrix(matrix: yuzuko_dom::Matrix) -> Affine {
  Affine::new([matrix.a, matrix.b, matrix.c, matrix.d, matrix.e, matrix.f])
}
