//! Host marks on a realm, kept as private properties of its global object.
//!
//! Do not keep them in `v8::Context` embedder data or slots. rusty_v8 then
//! gives the context an annex that owns a `v8::Weak<v8::Context>`. Disposing
//! the isolate drops that handle without resetting it, and a collection in the
//! teardown calls back into freed memory.

fn key<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
) -> Option<v8::Local<'s, v8::Private>> {
  let name = v8::String::new(scope, name)?;
  let unit: &v8::PinScope<'s, '_, ()> = scope;
  Some(v8::Private::for_api(unit, Some(name)))
}

/// Marks the realm of the current context.
pub(crate) fn set(scope: &mut v8::PinScope, name: &str) {
  let global = crate::js::global(scope);
  if let Some(key) = key(scope, name) {
    let value: v8::Local<v8::Value> = v8::Boolean::new(scope, true).into();
    let _ = global.set_private(scope, key, value);
  }
}

/// Whether [`set`] marked the realm of the current context with `name`.
pub(crate) fn has(scope: &mut v8::PinScope, name: &str) -> bool {
  let global = crate::js::global(scope);
  key(scope, name)
    .is_some_and(|key| global.has_private(scope, key) == Some(true))
}
