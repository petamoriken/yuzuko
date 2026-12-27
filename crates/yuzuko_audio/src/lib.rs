//! Web Audio on `globalThis`.

mod classes;
mod decode;
mod engine;
mod hardware;
mod nodes;
mod playback;
mod process;
mod stream;
mod util;

use std::collections::HashSet;
use std::sync::Once;

use yuzuko_core::op::{OpError, OpException, host_ref};

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&install);
    yuzuko_core::on_realm_drop(shutdown);
    yuzuko_core::on_reload_scope(&reload);
    yuzuko_core::on_reload_settled(&retain);
    yuzuko_core::on_quiesce(&engine::set_quiet);
  });
}

fn install(scope: &mut v8::PinScope) {
  classes::install(scope);
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "audioOutputDevices", 0, audio_output_devices);
}

use yuzuko_core::define_function as define_fn;

/// Lists the outputs on the job pool.
fn audio_output_devices(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let offloaded = yuzuko_core::offload(
    scope,
    playback::output_device_names,
    |scope, resolver, result| {
      let value = match result {
        Ok(Ok(names)) => output_devices_value(scope, names),
        _ => Err(unlisted()),
      };
      match value {
        Ok(array) => {
          let _ = resolver.resolve(scope, array.into());
        }
        Err(error) => {
          let error = yuzuko_core::exception_value(
            scope,
            error,
            yuzuko_core::DomFallback::Error,
            yuzuko_core::StringFailure::Unwrap,
          );
          let _ = resolver.reject(scope, error);
        }
      }
    },
  );
  match offloaded {
    Ok(promise) => {
      let promise = v8::Local::new(scope, promise.0);
      ret.set(promise);
    }
    Err(error) => OpException::throw(error, scope),
  }
}

fn unlisted() -> OpError {
  OpError::dom("NotSupportedError", "The audio outputs could not be listed")
}

fn output_devices_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  names: Vec<String>,
) -> Result<v8::Local<'s, v8::Array>, OpError> {
  let length = i32::try_from(names.len()).map_err(|_| unlisted())?;
  let array = v8::Array::new(scope, length);
  for (index, name) in names.into_iter().enumerate() {
    let Some(text) = v8::String::new(scope, &name) else {
      return Err(unlisted());
    };
    let index = u32::try_from(index).map_err(|_| unlisted())?;
    if yuzuko_core::define_element(scope, array.into(), index, text.into())
      != Some(true)
    {
      return Err(unlisted());
    }
  }
  yuzuko_core::freeze(scope, array.into());
  Ok(array)
}

fn shutdown() {
  stream::clear();
  engine::clear();
  classes::clear();
}

/// Keeps playing contexts.
///
/// A module reload leaves host timers and worklet jobs in place, so a context
/// whose creating module stays keeps its clock. The first evaluation's failure
/// cleared those timers and has to render one quantum to arm the next.
fn reload(scope: &mut v8::PinScope) {
  if yuzuko_core::reload_targets_modules() {
    for id in engine::context_ids() {
      if let Some(object) = engine::context_object(scope, id) {
        yuzuko_dom::drop_reloaded_listeners(scope, object);
      }
    }
    return;
  }
  classes::clear();
  engine::resume_after_reload(scope);
}

fn retain(scope: &mut v8::PinScope, keep_current: bool) {
  let mut reachable = HashSet::new();
  let finished = yuzuko_core::walk_objects(scope, |scope, object| {
    if let Some(host) =
      unsafe { host_ref::<classes::AudioContext>(scope, object) }
    {
      reachable.insert(host.get().base.id);
    }
  });
  if !finished {
    return;
  }
  let current = yuzuko_core::module_generation();
  let partial = yuzuko_core::reload_targets_modules();
  for (id, generation, owner) in engine::open_realtime() {
    if reachable.contains(&id) {
      continue;
    }
    if partial
      && owner.is_some_and(|owner| !yuzuko_core::module_reloaded(&owner))
    {
      continue;
    }
    if keep_current && generation == current {
      continue;
    }
    let _ = engine::close_context(scope, id);
  }
}
