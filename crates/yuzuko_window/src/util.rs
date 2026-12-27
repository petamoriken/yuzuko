//! Value, promise, and path helpers shared by the window modules.

use yuzuko_core::op::Js;

/// A promise already resolved with `value`.
pub(crate) fn resolve(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Js {
  let resolver = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::PromiseResolver::new(scope)
  });
  let promise = resolver.get_promise(scope);
  resolver.resolve(scope, value);
  Js::new(scope, promise)
}

/// A promise already rejected with a `TypeError` when `name` is
/// `"TypeError"`, and with a `DOMException` named `name` otherwise.
pub(crate) fn reject(
  scope: &mut v8::PinScope,
  name: &str,
  message: &str,
) -> Js {
  let resolver = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::PromiseResolver::new(scope)
  });
  let promise = resolver.get_promise(scope);
  let error = if name == "TypeError" {
    let message = v8::String::new(scope, message).unwrap();
    v8::Exception::type_error(scope, message)
  } else {
    yuzuko_core::op::new_dom_exception(scope, name, message)
      .map(v8::Local::<v8::Value>::from)
      .unwrap_or_else(|| {
        let message = v8::String::new(scope, message).unwrap();
        v8::Exception::type_error(scope, message)
      })
  };
  resolver.reject(scope, error);
  Js::new(scope, promise)
}

/// An absolute path for a dropped, hovered, or picked file.
///
/// A relative path is joined to the process current directory. The result is
/// not canonicalized. Non-UTF-8 bytes become U+FFFD.
pub(crate) fn absolute_path(path: std::path::PathBuf) -> String {
  let path = if path.is_absolute() {
    path
  } else {
    match std::env::current_dir() {
      Ok(dir) => dir.join(path),
      Err(_) => path,
    }
  };
  path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
  use super::absolute_path;

  #[test]
  fn dropped_path_is_absolute() {
    let relative = absolute_path("yuzuko-rel.txt".into());
    let relative = std::path::PathBuf::from(relative);
    assert!(relative.is_absolute());
    assert!(relative.ends_with("yuzuko-rel.txt"));
    let kept = std::env::current_dir().unwrap().join("kept.txt");
    let absolute = absolute_path(kept.clone());
    assert_eq!(std::path::PathBuf::from(absolute), kept);
  }
}
