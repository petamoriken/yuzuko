//! Web IDL conversion of an iterable to a `sequence<T>`.

use crate::js::get_property;
use crate::op::OpError;
use crate::op::caught_exception;
use crate::op::rethrow_exception;
use crate::op::root;

/// `value.@@iterator`. `undefined` and `null` are absent. Any other value that
/// is not callable is a `TypeError`.
pub fn iterator_method<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
) -> Result<Option<v8::Local<'s, v8::Function>>, OpError> {
  let symbol = v8::Symbol::get_iterator(scope);
  let method = get_property(scope, object, symbol.into())?;
  if method.is_null_or_undefined() {
    return Ok(None);
  }
  v8::Local::<v8::Function>::try_from(method)
    .map(Some)
    .map_err(|_| OpError::type_("@@iterator is not callable"))
}

/// `function.call(receiver, ...args)`. An exception is returned, not left
/// pending.
pub fn call_function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  function: v8::Local<'_, v8::Function>,
  receiver: v8::Local<'_, v8::Value>,
  args: &[v8::Local<'_, v8::Value>],
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let captured = {
    v8::tc_scope!(let tc, scope);
    let function = root(tc, function);
    let receiver = root(tc, receiver);
    let args = args
      .iter()
      .map(|value| root(tc, *value))
      .collect::<Vec<_>>();
    match function.call(tc, receiver, &args) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => Err(caught_exception(tc)),
    }
  };
  match captured {
    Ok(value) => Ok(v8::Local::new(scope, value)),
    Err(exception) => Err(rethrow_exception(scope, exception)),
  }
}

/// ECMAScript Iterator Record. `next` is read once, when the iterator opens.
pub struct SequenceIterator<'s> {
  iterator: v8::Local<'s, v8::Object>,
  next: v8::Local<'s, v8::Function>,
  not_iterable: &'static str,
}

impl<'s> SequenceIterator<'s> {
  /// Opens `object` through its `@@iterator` method. `not_iterable` is the
  /// `TypeError` message for a value that does not follow the protocol.
  pub fn open(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'_, v8::Object>,
    not_iterable: &'static str,
  ) -> Result<Self, OpError> {
    let Some(method) = iterator_method(scope, object)? else {
      return Err(OpError::type_(not_iterable));
    };
    Self::from_method(scope, object, method, not_iterable)
  }

  /// Opens `object` with an `@@iterator` method the caller already read.
  pub fn from_method(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'_, v8::Object>,
    method: v8::Local<'_, v8::Function>,
    not_iterable: &'static str,
  ) -> Result<Self, OpError> {
    let invalid = |_| OpError::type_(not_iterable);
    let iterator = call_function(scope, method, object.into(), &[])?;
    let iterator =
      v8::Local::<v8::Object>::try_from(iterator).map_err(invalid)?;
    let next = member(scope, iterator, "next")?;
    let next = v8::Local::<v8::Function>::try_from(next).map_err(invalid)?;
    Ok(Self {
      iterator,
      next,
      not_iterable,
    })
  }

  /// The next item, or `None` once the iterator reports `done`.
  pub fn next(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
  ) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
    let step = call_function(scope, self.next, self.iterator.into(), &[])?;
    let step = v8::Local::<v8::Object>::try_from(step)
      .map_err(|_| OpError::type_(self.not_iterable))?;
    if member(scope, step, "done")?.boolean_value(scope) {
      return Ok(None);
    }
    member(scope, step, "value").map(Some)
  }
}

fn member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let key = v8::String::new(scope, name).unwrap();
  get_property(scope, object, key.into())
}

/// Web IDL sequence conversion. `convert` runs on each item before the next
/// one is read. `not_sequence` is the `TypeError` message.
pub fn convert_sequence<'s, 'i, T>(
  scope: &mut v8::PinScope<'s, 'i>,
  value: v8::Local<v8::Value>,
  not_sequence: &'static str,
  mut convert: impl FnMut(
    &mut v8::PinScope<'s, 'i>,
    v8::Local<'s, v8::Value>,
  ) -> Result<T, OpError>,
) -> Result<Vec<T>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(not_sequence))?;
  let iterator = SequenceIterator::open(scope, object, not_sequence)?;
  let mut items = Vec::new();
  while let Some(item) = iterator.next(scope)? {
    items.push(convert(scope, item)?);
  }
  Ok(items)
}
