//! Dynamic imports whose files the job pool reads.
//!
//! A dynamic import first loads the files of its graph: the realm thread
//! resolves, checks, and opens each one, the pool reads it and erases
//! TypeScript, and the realm thread compiles it and follows its requests.
//! The import then completes on the realm thread as if every module had
//! already been there. Imports complete in the order they were called.
//!
//! Loading reports no error. A module it cannot load is left for the
//! completion, which loads it again and rejects with its error.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use super::{
  Content, EvalKind, Phase, Plan, complete, evaluation_kind, existing_module,
  finish_module, lexical_request, locate, module_kind, plan_module,
  read_content, request_type,
};
use crate::event_loop::jobs::spawn;
use crate::host::{self, ModuleRecordKind};

/// One `import()`, `import.defer()`, or `import.source()` call.
pub(super) struct Call {
  pub phase: Phase,
  pub resolver: v8::Global<v8::PromiseResolver>,
  pub referrer: PathBuf,
  pub specifier: String,
  pub attribute: Option<String>,
}

struct Loading {
  id: u64,
  call: Call,
  /// Files the pool is reading.
  reads: usize,
  /// Modules whose requests were followed.
  walked: HashSet<i32>,
  requested: HashSet<(String, ModuleRecordKind)>,
}

/// The imports of a realm that have not completed, oldest first.
#[derive(Default)]
pub(crate) struct Queue {
  calls: VecDeque<Loading>,
  next: u64,
  /// An import is completing. A call made by the module it evaluates waits
  /// for it.
  completing: bool,
}

impl Queue {
  /// Forgets the calls of a realm that is going away.
  pub(crate) fn clear(&mut self) {
    self.calls.clear();
  }
}

/// Loads the graph of `call`, then completes it. A call whose graph is
/// already loaded, with no earlier call waiting, completes before this
/// returns.
pub(super) fn start(scope: &mut v8::PinScope, call: Call) {
  let phase = call.phase;
  let referrer = call.referrer.clone();
  let specifier = call.specifier.clone();
  let attribute = call.attribute.clone();
  let id = host::with_mut(|state| {
    let queue = &mut state.dynamic_imports;
    queue.next += 1;
    let id = queue.next;
    queue.calls.push_back(Loading {
      id,
      call,
      reads: 0,
      walked: HashSet::new(),
      requested: HashSet::new(),
    });
    id
  });
  let attribute = attribute.as_deref();
  if phase == Phase::Source {
    load_source(scope, id, &referrer, &specifier, attribute);
  } else {
    load(scope, id, &referrer, &specifier, attribute);
  }
  drain(scope);
}

fn with_call<T>(id: u64, f: impl FnOnce(&mut Loading) -> T) -> Option<T> {
  host::with_mut(|state| {
    state
      .dynamic_imports
      .calls
      .iter_mut()
      .find(|call| call.id == id)
      .map(f)
  })
}

fn load(
  scope: &mut v8::PinScope,
  id: u64,
  referrer: &Path,
  specifier: &str,
  attribute: Option<&str>,
) {
  if attribute.is_none()
    && specifier == crate::loader::wasm_module::BRIDGE_SPECIFIER
  {
    return;
  }
  let Ok((path, url)) = locate(referrer, specifier) else {
    return;
  };
  let label =
    lexical_request(referrer, specifier).unwrap_or_else(|| path.clone());
  let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
  let kind = module_kind(attribute, extension);
  request(scope, id, &path, &label, &url, attribute, kind, true);
}

/// `import source` compiles a script and does not follow its requests. A
/// WebAssembly source is read when the call completes.
fn load_source(
  scope: &mut v8::PinScope,
  id: u64,
  referrer: &Path,
  specifier: &str,
  attribute: Option<&str>,
) {
  if matches!(attribute, Some("text" | "bytes" | "json")) {
    return;
  }
  let Ok((path, url)) = locate(referrer, specifier) else {
    return;
  };
  let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
  if !matches!(extension, "js" | "mjs" | "cjs" | "ts" | "mts")
    || !matches!(evaluation_kind(&path), Ok(EvalKind::Script))
  {
    return;
  }
  let kind = ModuleRecordKind::Source;
  request(scope, id, &path, &path, &url, None, kind, false);
}

#[allow(clippy::too_many_arguments)]
fn request(
  scope: &mut v8::PinScope,
  id: u64,
  path: &Path,
  label: &Path,
  url: &str,
  attributes: Option<&str>,
  kind: ModuleRecordKind,
  follow: bool,
) {
  // Another request of this call is already reading the file.
  if with_call(id, |call| call.requested.contains(&(url.to_string(), kind)))
    == Some(true)
  {
    return;
  }
  let Ok(plan) = plan_module(scope, path, label, url, attributes) else {
    return;
  };
  let pending = match plan {
    Plan::Module(module) => {
      if follow {
        walk(scope, id, module);
      }
      return;
    }
    Plan::Read(pending) => pending,
  };
  let key = (url.to_string(), kind);
  with_call(id, |call| {
    call.requested.insert(key);
    call.reads += 1;
  });
  spawn(
    move || read_content(*pending),
    move |scope, result| {
      // The realm was reloaded while the file was read.
      if with_call(id, |_| ()).is_none() {
        return;
      }
      let Ok(Ok(content)) = result else {
        read_done(scope, id);
        return;
      };
      let url = content.url().to_string();
      let Some(bytes) = content.wasm() else {
        take_content(scope, id, content, kind, follow);
        return;
      };
      let bytes = bytes.to_vec();
      crate::loader::wasm_module::compile_ahead(
        scope,
        &url,
        &bytes,
        move |scope| {
          // The realm was reloaded while the module compiled.
          if with_call(id, |_| ()).is_some() {
            take_content(scope, id, content, kind, follow);
          }
        },
      );
    },
  );
}

/// Makes the module of a read file, and loads what it requests.
fn take_content(
  scope: &mut v8::PinScope,
  id: u64,
  content: Content,
  kind: ModuleRecordKind,
  follow: bool,
) {
  // Another load may have compiled it in the meantime.
  let module = existing_module(scope, content.url(), kind)
    .map(Ok)
    .unwrap_or_else(|| finish_module(scope, content));
  if follow && let Ok(module) = module {
    walk(scope, id, module);
  }
  read_done(scope, id);
}

fn read_done(scope: &mut v8::PinScope, id: u64) {
  with_call(id, |call| call.reads -= 1);
  drain(scope);
}

/// Loads what `module` requests.
fn walk(scope: &mut v8::PinScope, id: u64, module: v8::Local<v8::Module>) {
  let hash = module.get_identity_hash().get();
  if with_call(id, |call| call.walked.insert(hash)) != Some(true) {
    return;
  }
  // A linked module has its graph. A synthetic module has no requests.
  if module.get_status() != v8::ModuleStatus::Uninstantiated
    || !module.is_source_text_module()
  {
    return;
  }
  let Some(referrer) = host::module_path(hash) else {
    return;
  };
  let requests = module.get_module_requests();
  for index in 0..requests.length() {
    let Some(data) = requests.get(scope, index) else {
      continue;
    };
    let Ok(request) = v8::Local::<v8::ModuleRequest>::try_from(data) else {
      continue;
    };
    let specifier = request.get_specifier().to_rust_string_lossy(scope);
    let attribute = request_type(scope, request);
    if request.get_phase() == v8::ModuleImportPhase::kSource {
      load_source(scope, id, &referrer, &specifier, attribute.as_deref());
    } else {
      load(scope, id, &referrer, &specifier, attribute.as_deref());
    }
  }
}

/// Completes the calls at the front of the queue whose files are all read.
fn drain(scope: &mut v8::PinScope) {
  loop {
    let call = host::with_mut(|state| {
      let queue = &mut state.dynamic_imports;
      if queue.completing || queue.calls.front()?.reads != 0 {
        return None;
      }
      queue.completing = true;
      queue.calls.pop_front().map(|loading| loading.call)
    });
    let Some(call) = call else {
      return;
    };
    complete(scope, call);
    host::with_mut(|state| state.dynamic_imports.completing = false);
  }
}
