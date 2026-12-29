//! Streams over a blob whose bytes are on disk. The job pool reads them.

use std::cell::RefCell;

#[cfg(feature = "fetch")]
use yuzuko_core::op::OpError;

use crate::blob::BlobSource;

use super::byte_stream;
#[cfg(feature = "fetch")]
use super::{Phase, READS};

/// Bytes one read takes from the file.
const CHUNK: usize = 64 * 1024;

use super::gc::{self, Pin};
use super::{IdMap, IdSet};

thread_local! {
  /// Streams no read has started on. A body read takes the whole source.
  static UNTOUCHED: RefCell<IdMap< BlobSource>> =
    RefCell::new(IdMap::default());
}

pub(super) fn clear() {
  UNTOUCHED.with(|slot| slot.borrow_mut().clear());
}

/// A byte stream that reads one chunk of `source` each time a read waits.
pub(super) fn open(source: BlobSource) -> u64 {
  let id = byte_stream::new_push_stream();
  UNTOUCHED.with(|slot| slot.borrow_mut().insert(id, source.clone()));
  read_when_pulled(id, source, 0);
  id
}

fn read_when_pulled(id: u64, source: BlobSource, cursor: u64) {
  byte_stream::resume_on_pull(
    id,
    Box::new(move || read_chunk(id, source, cursor)),
  );
}

fn read_chunk(id: u64, source: BlobSource, cursor: u64) {
  UNTOUCHED.with(|slot| slot.borrow_mut().remove(&id));
  if !super::byte_stream_open(id) {
    return;
  }
  let pin = Pin::new(id);
  yuzuko_core::spawn(
    move || {
      let chunk = source.read_next(cursor, CHUNK);
      (source, chunk)
    },
    move |scope, result| {
      let id = pin.raw();
      if !super::byte_stream_open(id) {
        return;
      }
      match result {
        Ok((source, Ok(Some(chunk)))) => {
          let next = cursor + chunk.len() as u64;
          let done = next >= source.size();
          if !done {
            // Registered first, so a read that still waits after this chunk
            // starts the next one.
            read_when_pulled(id, source, next);
          }
          byte_stream::push_bytes(scope, id, chunk.to_vec());
          if done {
            byte_stream::finish(scope, id);
          }
        }
        Ok((_, Ok(None))) => byte_stream::finish(scope, id),
        Ok((_, Err(_))) | Err(()) => {
          let error =
            crate::blob::not_readable(scope, "The blob could not be read");
          byte_stream::fail(scope, id, error);
        }
      }
    },
  );
}

#[cfg(feature = "fetch")]
/// Takes the source of a stream that nothing has read or locked. The stream
/// is disturbed and the caller settles it.
pub(super) fn take(id: u64) -> Option<BlobSource> {
  let idle = READS.with(|slot| {
    slot.borrow().get(&id).is_some_and(|state| {
      !state.disturbed
        && state.reader.is_none()
        && state.phase == Phase::Readable
    })
  });
  if !idle {
    return None;
  }
  let source = UNTOUCHED.with(|slot| slot.borrow_mut().remove(&id))?;
  byte_stream::forget_resume(id);
  READS.with(|slot| {
    if let Some(state) = slot.borrow_mut().get_mut(&id) {
      state.disturbed = true;
    }
  });
  Some(source)
}

#[cfg(feature = "fetch")]
/// Reads the whole source on the pool and returns a promise for its bytes.
/// The stream `id` is locked, and closes when the bytes arrive.
pub(super) fn read_whole(
  scope: &mut v8::PinScope,
  id: u64,
  source: BlobSource,
) -> Result<v8::Global<v8::Promise>, OpError> {
  let _reader = super::acquire_reader(scope, id)?;
  let Ok(resolver) = yuzuko_core::op::try_resolver(scope) else {
    return Err(OpError::type_("Promise failed"));
  };
  let promise = resolver.get_promise(scope);
  let promise = v8::Global::new(scope, promise);
  let resolver = v8::Global::new(scope, resolver);
  let pin = Pin::new(id);
  yuzuko_core::spawn(
    move || source.read_all(),
    move |scope, result| {
      let id = pin.raw();
      let resolver = v8::Local::new(scope, &resolver);
      match result {
        Ok(Ok(bytes)) => {
          byte_stream::finish(scope, id);
          let view = crate::js_buffers::uint8_array(scope, bytes);
          resolver.resolve(scope, view.into());
        }
        Ok(Err(_)) | Err(()) => {
          let error =
            crate::blob::not_readable(scope, "The body could not be read");
          byte_stream::fail(scope, id, error);
          resolver.reject(scope, error);
        }
      }
    },
  );
  Ok(promise)
}

pub(super) fn sweep(reached: &IdSet) {
  drop(gc::take_unreached(&UNTOUCHED, reached));
}
