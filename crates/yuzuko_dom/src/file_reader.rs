//! `FileReader`. Reads are macrotasks so `abort` can run after `loadstart`.

use std::cell::{Cell, RefCell};

use yuzuko_core::op::{Js, OpError, host_ref, traced, traced_local};
use yuzuko_macros::op;

use crate::event::target::EventTarget;

const EMPTY: i32 = 0;
const LOADING: i32 = 1;
const DONE: i32 = 2;

const STEP_START: i32 = 1;
const STEP_PROGRESS: i32 = 2;
const STEP_LOAD: i32 = 3;
const STEP_END: i32 = 4;

enum Kind {
  Text,
  Binary,
  DataUrl,
  Buffer,
}

struct Pending {
  bytes: Vec<u8>,
  mime: String,
  encoding: Option<String>,
  kind: Kind,
}

#[repr(C)]
pub struct FileReader {
  base: EventTarget,
  state: Cell<i32>,
  generation: Cell<u32>,
  result: RefCell<Option<v8::TracedReference<v8::Value>>>,
  error: RefCell<Option<v8::TracedReference<v8::Value>>>,
  pending: RefCell<Option<Pending>>,
  loaded: Cell<u64>,
  total: Cell<u64>,
}

unsafe impl v8::cppgc::GarbageCollected for FileReader {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    trace_slot(visitor, &self.result);
    trace_slot(visitor, &self.error);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"FileReader"
  }
}

fn trace_slot(
  visitor: &mut v8::cppgc::Visitor,
  slot: &RefCell<Option<v8::TracedReference<v8::Value>>>,
) {
  if let Ok(slot) = slot.try_borrow() {
    visitor.trace(&*slot);
  }
}

#[op(
  inherit = EventTarget,
  inspect = ["error", "readyState", "result"]
)]
impl FileReader {
  #[constructor]
  fn new() -> FileReader {
    FileReader {
      base: EventTarget::new(),
      state: Cell::new(EMPTY),
      generation: Cell::new(0),
      result: RefCell::new(None),
      error: RefCell::new(None),
      pending: RefCell::new(None),
      loaded: Cell::new(0),
      total: Cell::new(0),
    }
  }

  #[getter]
  fn ready_state(&self) -> i32 {
    self.state.get()
  }

  #[getter]
  fn result(&self, scope: &mut v8::PinScope) -> Js {
    stored(scope, &self.result)
  }

  #[getter]
  fn error(&self, scope: &mut v8::PinScope) -> Js {
    stored(scope, &self.error)
  }

  #[rename("readAsArrayBuffer")]
  fn read_as_array_buffer(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.begin(this, scope, blob, Kind::Buffer, None)
  }

  #[rename("readAsBinaryString")]
  fn read_as_binary_string(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.begin(this, scope, blob, Kind::Binary, None)
  }

  #[rename("readAsDataURL")]
  fn read_as_data_url(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.begin(this, scope, blob, Kind::DataUrl, None)
  }

  #[rename("readAsText")]
  fn read_as_text(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
    encoding: Option<String>,
  ) -> Result<(), OpError> {
    self.begin(this, scope, blob, Kind::Text, encoding)
  }

  fn abort(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
  ) {
    if self.state.get() != LOADING {
      *self.result.borrow_mut() = None;
      return;
    }
    self.generation.set(self.generation.get().wrapping_add(1));
    self.state.set(DONE);
    *self.result.borrow_mut() = None;
    *self.pending.borrow_mut() = None;
    if let Some(error) = yuzuko_core::op::new_dom_exception(
      scope,
      "AbortError",
      "The operation was aborted.",
    ) {
      let error: v8::Local<v8::Value> = error.into();
      *self.error.borrow_mut() = Some(traced(scope, error));
    }
    let generation = self.generation.get();
    dispatch_read_progress(scope, this, self, "abort");
    // A new read started from the abort listener owns the following loadend.
    if self.generation.get() == generation && self.state.get() == DONE {
      dispatch_read_progress(scope, this, self, "loadend");
    }
  }
}

impl FileReader {
  fn begin(
    &self,
    this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
    kind: Kind,
    encoding: Option<String>,
  ) -> Result<(), OpError> {
    if self.state.get() == LOADING {
      return Err(OpError::dom(
        "InvalidStateError",
        "FileReader is already loading.",
      ));
    }
    let (source, mime) = yuzuko_winter::blob_source(scope, blob)?;
    let generation = self.generation.get().wrapping_add(1);
    self.generation.set(generation);
    self.state.set(LOADING);
    *self.result.borrow_mut() = None;
    *self.error.borrow_mut() = None;
    self.total.set(source.size());
    self.loaded.set(0);
    *self.pending.borrow_mut() = None;
    let pending = Pending {
      bytes: Vec::new(),
      mime,
      encoding,
      kind,
    };
    if !source.is_file() {
      let bytes = source
        .read_all()
        .map_err(|_| OpError::type_("The blob could not be read"))?;
      self.deliver(this, scope, generation, Pending { bytes, ..pending });
      return Ok(());
    }
    let this = v8::Global::new(scope, this);
    yuzuko_core::spawn(
      move || source.read_all(),
      move |scope, result| {
        let this = v8::Local::new(scope, &this);
        let Some(reader) = (unsafe { host_ref::<FileReader>(scope, this) })
        else {
          return;
        };
        let reader = reader.get();
        if reader.generation.get() != generation
          || reader.state.get() != LOADING
        {
          return;
        }
        match result {
          Ok(Ok(bytes)) => {
            let pending = Pending { bytes, ..pending };
            reader.deliver(this, scope, generation, pending);
          }
          Ok(Err(_)) | Err(()) => reader.fail(this, scope, generation),
        }
      },
    );
    Ok(())
  }

  /// Queues the events of a read whose bytes are here.
  fn deliver(
    &self,
    this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    generation: u32,
    pending: Pending,
  ) {
    let empty = pending.bytes.is_empty();
    self.total.set(pending.bytes.len() as u64);
    *self.pending.borrow_mut() = Some(pending);
    queue_step(scope, this, STEP_START, generation);
    if !empty {
      queue_step(scope, this, STEP_PROGRESS, generation);
    }
    queue_step(scope, this, STEP_LOAD, generation);
    queue_step(scope, this, STEP_END, generation);
  }

  fn fail(
    &self,
    this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    generation: u32,
  ) {
    self.state.set(DONE);
    if let Some(error) = yuzuko_core::op::new_dom_exception(
      scope,
      "NotReadableError",
      "The blob could not be read.",
    ) {
      let error: v8::Local<v8::Value> = error.into();
      *self.error.borrow_mut() = Some(traced(scope, error));
    }
    dispatch_read_progress(scope, this, self, "error");
    // A read started from the error listener owns the following loadend.
    if self.generation.get() == generation && self.state.get() == DONE {
      dispatch_read_progress(scope, this, self, "loadend");
    }
  }
}

pub struct FileReaderSync;

unsafe impl v8::cppgc::GarbageCollected for FileReaderSync {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"FileReaderSync"
  }
}

/// Synchronous blob reads. Present on a dedicated worker only.
#[op(name = "FileReaderSync")]
impl FileReaderSync {
  #[constructor]
  fn new() -> FileReaderSync {
    FileReaderSync
  }

  #[rename("readAsArrayBuffer")]
  #[length(1)]
  fn read_as_array_buffer(
    &self,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let (bytes, _) = yuzuko_winter::snapshot_blob(scope, blob)?;
    let buffer: v8::Local<v8::Value> =
      yuzuko_winter::array_buffer(scope, bytes).into();
    Ok(Js(v8::Global::new(scope, buffer)))
  }

  #[rename("readAsBinaryString")]
  #[length(1)]
  fn read_as_binary_string(
    &self,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
  ) -> Result<String, OpError> {
    let (bytes, _) = yuzuko_winter::snapshot_blob(scope, blob)?;
    Ok(yuzuko_winter::binary_string(&bytes))
  }

  #[rename("readAsDataURL")]
  #[length(1)]
  fn read_as_data_url(
    &self,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
  ) -> Result<String, OpError> {
    let (bytes, mime) = yuzuko_winter::snapshot_blob(scope, blob)?;
    Ok(yuzuko_winter::data_url(&bytes, &mime))
  }

  #[rename("readAsText")]
  #[length(1)]
  fn read_as_text(
    &self,
    scope: &mut v8::PinScope,
    blob: v8::Local<v8::Value>,
    encoding: Option<String>,
  ) -> Result<String, OpError> {
    let (bytes, mime) = yuzuko_winter::snapshot_blob(scope, blob)?;
    Ok(yuzuko_winter::decode_blob_text(
      &bytes,
      &mime,
      encoding.as_deref(),
    ))
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  FileReader::install(scope);
  let constructor = FileReader::template(scope)
    .get_function(scope)
    .expect("FileReader");
  crate::event::target::define_prototype_event_handlers(
    scope,
    constructor,
    &["loadstart", "progress", "load", "abort", "error", "loadend"],
  );
  if yuzuko_core::is_dedicated_worker() {
    FileReaderSync::install(scope);
  }
  let constructor = FileReader::template(scope)
    .get_function(scope)
    .expect("FileReader");
  let constructor = v8::Local::<v8::Object>::try_from(
    v8::Local::<v8::Value>::from(constructor),
  )
  .expect("FileReader constructor");
  let prototype = constructor
    .get(scope, v8::String::new(scope, "prototype").unwrap().into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    .expect("FileReader prototype");
  for (name, value) in [("EMPTY", EMPTY), ("LOADING", LOADING), ("DONE", DONE)]
  {
    define_constant(scope, constructor, name, value);
    define_constant(scope, prototype, name, value);
  }
}

fn define_constant(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: i32,
) {
  let key = v8::String::new(scope, name).unwrap();
  let value = v8::Integer::new(scope, value);
  let _ = object.define_own_property(
    scope,
    key.into(),
    value.into(),
    v8::PropertyAttribute::READ_ONLY | v8::PropertyAttribute::DONT_DELETE,
  );
}

fn stored(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Value>>>,
) -> Js {
  match slot
    .borrow()
    .as_ref()
    .and_then(|reference| traced_local(scope, reference))
  {
    Some(value) => Js(v8::Global::new(scope, value)),
    None => Js::null(scope),
  }
}

fn queue_step(
  scope: &mut v8::PinScope,
  reader: v8::Local<v8::Object>,
  step: i32,
  generation: u32,
) {
  let function = v8::Function::new(scope, reader_step).unwrap();
  let step = v8::Integer::new(scope, step);
  let generation = v8::Integer::new(scope, generation as i32);
  yuzuko_core::schedule_callback(
    scope,
    function,
    0.0,
    &[reader.into(), step.into(), generation.into()],
  );
}

fn reader_step(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return;
  };
  let Some(reader) = (unsafe { host_ref::<FileReader>(scope, object) }) else {
    return;
  };
  let step = args.get(1).int32_value(scope).unwrap_or(0);
  let generation = args.get(2).uint32_value(scope).unwrap_or(0);
  let reader = reader.get();
  if reader.generation.get() != generation {
    return;
  }
  let loading = reader.state.get() == LOADING;
  match step {
    STEP_START if loading => {
      dispatch_read_progress(scope, object, reader, "loadstart");
    }
    STEP_PROGRESS if loading => {
      reader.loaded.set(reader.total.get());
      dispatch_read_progress(scope, object, reader, "progress");
    }
    STEP_LOAD if loading => finish(scope, object, reader),
    STEP_END if reader.state.get() == DONE => {
      dispatch_read_progress(scope, object, reader, "loadend");
    }
    _ => {}
  }
}

fn finish(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  reader: &FileReader,
) {
  let pending = reader.pending.borrow_mut().take();
  let Some(pending) = pending else {
    return;
  };
  let value = result_value(scope, &pending);
  *reader.result.borrow_mut() = Some(traced(scope, value));
  reader.state.set(DONE);
  reader.loaded.set(reader.total.get());
  dispatch_read_progress(scope, object, reader, "load");
}

fn dispatch_read_progress(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  reader: &FileReader,
  type_name: &str,
) {
  let total = reader.total.get();
  crate::event::dispatch_progress(
    scope,
    target,
    type_name,
    total != 0,
    reader.loaded.get() as f64,
    total as f64,
  );
}

fn result_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  pending: &Pending,
) -> v8::Local<'s, v8::Value> {
  match pending.kind {
    Kind::Text => {
      let text = yuzuko_winter::decode_blob_text(
        &pending.bytes,
        &pending.mime,
        pending.encoding.as_deref(),
      );
      v8::String::new(scope, &text)
        .unwrap_or_else(|| v8::String::empty(scope))
        .into()
    }
    Kind::Binary => {
      let text = yuzuko_winter::binary_string(&pending.bytes);
      v8::String::new(scope, &text)
        .unwrap_or_else(|| v8::String::empty(scope))
        .into()
    }
    Kind::DataUrl => {
      let text = yuzuko_winter::data_url(&pending.bytes, &pending.mime);
      v8::String::new(scope, &text)
        .unwrap_or_else(|| v8::String::empty(scope))
        .into()
    }
    Kind::Buffer => {
      yuzuko_core::array_buffer(scope, pending.bytes.clone()).into()
    }
  }
}
