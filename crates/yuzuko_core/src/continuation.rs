//! What V8 carries from a task to the promise continuations it creates.
//!
//! V8 has one continuation slot, and two things share it: the tracing context,
//! and the scheduling state `scheduler.yield()` inherits. The slot holds the
//! context alone, or an array `[context, state]`. An array there is always one
//! made here: a context that is itself an array is wrapped too.

/// The slot's two halves. An absent half is `undefined`.
fn split<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> (v8::Local<'s, v8::Value>, v8::Local<'s, v8::Value>) {
  let value = scope.get_continuation_preserved_embedder_data();
  let undefined: v8::Local<v8::Value> = v8::undefined(scope).into();
  let Ok(pair) = v8::Local::<v8::Array>::try_from(value) else {
    return (value, undefined);
  };
  let context = pair.get_index(scope, 0).unwrap_or(undefined);
  let state = pair.get_index(scope, 1).unwrap_or(undefined);
  (context, state)
}

fn join<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  context: v8::Local<v8::Value>,
  state: v8::Local<v8::Value>,
) -> v8::Local<'s, v8::Value> {
  if state.is_undefined() && !context.is_array() {
    return crate::op::root(scope, context);
  }
  v8::Array::new_with_elements(scope, &[context, state]).into()
}

/// The tracing context.
pub fn context<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Value> {
  split(scope).0
}

/// The scheduling state, or `undefined` outside a scheduled task.
pub fn scheduling_state<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Value> {
  split(scope).1
}

/// A slot value with the current tracing context and no scheduling state.
///
/// A timer captures this: its callback is not part of the task that set it.
pub fn without_scheduling<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Value> {
  let context = context(scope);
  let undefined: v8::Local<v8::Value> = v8::undefined(scope).into();
  join(scope, context, undefined)
}

/// Replaces the tracing context and keeps the scheduling state. Returns the
/// whole previous slot, for [`restore`].
pub fn set_context<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  context: v8::Local<v8::Value>,
) -> v8::Local<'s, v8::Value> {
  let previous = scope.get_continuation_preserved_embedder_data();
  let state = scheduling_state(scope);
  let next = join(scope, context, state);
  scope.set_continuation_preserved_embedder_data(next);
  previous
}

/// Replaces the scheduling state and keeps the tracing context. Returns the
/// whole previous slot, for [`restore`].
pub fn set_scheduling_state<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  state: v8::Local<v8::Value>,
) -> v8::Local<'s, v8::Value> {
  let previous = scope.get_continuation_preserved_embedder_data();
  let context = context(scope);
  let next = join(scope, context, state);
  scope.set_continuation_preserved_embedder_data(next);
  previous
}

/// Puts back a whole slot value.
pub fn restore(scope: &mut v8::PinScope, previous: v8::Local<v8::Value>) {
  scope.set_continuation_preserved_embedder_data(previous);
}
