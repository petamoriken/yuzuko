//! `DOMPoint`, `DOMRect`, `DOMQuad`, and `DOMMatrix`.

mod geometry;
mod mat4;
mod matrix;

pub use matrix::{DomMatrix, Matrix, read_canvas_transform};

pub fn dom_rect_readonly<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  x: f64,
  y: f64,
  width: f64,
  height: f64,
) -> v8::Local<'s, v8::Object> {
  unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      geometry::DomRectReadOnly::at(x, y, width, height),
    )
  }
}

pub(crate) fn register_clone() {
  geometry::register_clone();
  matrix::register_clone();
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  matrix::DomMatrixReadOnly::install(scope);
  matrix::DomMatrix::install(scope);
  geometry::DomPointReadOnly::install(scope);
  geometry::DomPoint::install(scope);
  geometry::DomRectReadOnly::install(scope);
  geometry::DomRect::install(scope);
  geometry::DomQuad::install(scope);
  geometry::DomRectList::install(scope);
  geometry::install_dom_rect_list_iterator(scope);
  if yuzuko_core::is_dedicated_worker() {
    hide_worker_matrix(scope);
  }
}

/// A dedicated worker has no Window stringifier and no CSS-string constructor.
fn hide_worker_matrix(scope: &mut v8::PinScope) {
  delete_method(scope, "DOMMatrixReadOnly", "toString");
  delete_method(scope, "DOMMatrix", "setMatrixValue");
}

fn delete_method(scope: &mut v8::PinScope, class_name: &str, method: &str) {
  let global = scope.get_current_context().global(scope);
  let Some(class_key) = v8::String::new(scope, class_name) else {
    return;
  };
  let Some(ctor) = global.get(scope, class_key.into()) else {
    return;
  };
  let Ok(ctor) = v8::Local::<v8::Object>::try_from(ctor) else {
    return;
  };
  let Some(proto_key) = v8::String::new(scope, "prototype") else {
    return;
  };
  let Some(proto) = ctor.get(scope, proto_key.into()) else {
    return;
  };
  let Ok(proto) = v8::Local::<v8::Object>::try_from(proto) else {
    return;
  };
  let Some(key) = v8::String::new(scope, method) else {
    return;
  };
  let _ = proto.delete(scope, key.into());
}
