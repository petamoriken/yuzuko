//! Occlusion queries and the primitive count written by transform feedback.
//!
//! `QueryType::Occlusion` is a core wgpu query. One draw allocates a fresh
//! set, resolves that index, and folds the sample count into every active
//! occlusion query. The primitive query is a CPU count from the capture.

use slotmap::Key;

use crate::draw::{GpuQuery, QueryKey};
use crate::engine::Engine;

const INVALID_ENUM: u32 = 0x0500;
const INVALID_OPERATION: u32 = 0x0502;
const ANY_SAMPLES_PASSED: u32 = 0x8C2F;
const ANY_SAMPLES_PASSED_CONSERVATIVE: u32 = 0x8D6A;
const TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN: u32 = 0x8C88;
const CURRENT_QUERY: u32 = 0x8865;
const QUERY_RESULT: u32 = 0x8866;
const QUERY_RESULT_AVAILABLE: u32 = 0x8867;

pub(crate) enum QueryRead {
  Bool(bool),
  Uint(u32),
  Missing,
}

impl Engine {
  pub fn create_query(&mut self) -> u64 {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return 0;
    }
    self.draw.queries.insert(GpuQuery::new()).data().as_ffi()
  }

  pub fn delete_query(&mut self, query: u64) {
    if query == 0 || self.version < 2 {
      return;
    }
    let key = crate::draw::key::<QueryKey>(query);
    if self.draw.queries.get(key).is_none() {
      return;
    }
    self.clear_query_slot(key);
    self.draw.queries.remove(key);
  }

  pub fn has_query(&self, query: u64) -> bool {
    self
      .draw
      .queries
      .get(crate::draw::key(query))
      .is_some_and(|stored| stored.begun)
  }

  pub fn begin_query(&mut self, target: u32, query: u64) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !query_target(target) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let key = crate::draw::key::<QueryKey>(query);
    let Some(stored) = self.draw.queries.get(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if stored.active || self.query_slot(target).is_some() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if stored.target.is_some_and(|begun| begun != target) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(stored) = self.draw.queries.get_mut(key) else {
      return;
    };
    stored.target = Some(target);
    stored.result = 0;
    stored.active = true;
    stored.available = false;
    stored.held = false;
    stored.begun = true;
    self.set_query_slot(target, Some(key));
  }

  pub fn end_query(&mut self, target: u32) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !query_target(target) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some(key) = self.query_slot(target) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    self.set_query_slot(target, None);
    if let Some(stored) = self.draw.queries.get_mut(key) {
      stored.active = false;
      stored.held = true;
    }
  }

  /// The query object active on `target`, or `0`.
  pub fn current_query(&mut self, target: u32) -> u64 {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return 0;
    }
    if !query_target(target) {
      self.set_error(INVALID_ENUM);
      return 0;
    }
    self
      .query_slot(target)
      .map(|key| key.data().as_ffi())
      .unwrap_or(0)
  }

  pub fn query_parameter(&mut self, query: u64, pname: u32) -> QueryRead {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return QueryRead::Missing;
    }
    let key = crate::draw::key::<QueryKey>(query);
    let Some(stored) = self.draw.queries.get(key) else {
      self.set_error(INVALID_OPERATION);
      return QueryRead::Missing;
    };
    if !matches!(pname, QUERY_RESULT | QUERY_RESULT_AVAILABLE) {
      self.set_error(INVALID_ENUM);
      return QueryRead::Missing;
    }
    if stored.target.is_none() || (pname == QUERY_RESULT && stored.active) {
      self.set_error(INVALID_OPERATION);
      return QueryRead::Missing;
    }
    if pname == QUERY_RESULT_AVAILABLE {
      return QueryRead::Bool(stored.available && !stored.active);
    }
    // WebGL 2 §5.31: QUERY_RESULT is a GLuint. An occlusion query reports
    // 1 when any sample passed.
    if stored.target == Some(TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN) {
      QueryRead::Uint(u32::try_from(stored.result).unwrap_or(u32::MAX))
    } else {
      QueryRead::Uint(u32::from(stored.result > 0))
    }
  }

  pub(crate) fn record_occlusion_samples(&mut self, samples: u64) {
    for slot in [self.draw.occlusion, self.draw.occlusion_conservative] {
      let Some(key) = slot else {
        continue;
      };
      if let Some(query) = self.draw.queries.get_mut(key) {
        query.result |= samples;
      }
    }
  }

  pub(crate) fn add_primitives_written(&mut self, count: u32) {
    let Some(key) = self.draw.primitives_query else {
      return;
    };
    if let Some(query) = self.draw.queries.get_mut(key) {
      query.result = query.result.saturating_add(u64::from(count));
    }
  }

  fn query_slot(&self, target: u32) -> Option<QueryKey> {
    match target {
      ANY_SAMPLES_PASSED => self.draw.occlusion,
      ANY_SAMPLES_PASSED_CONSERVATIVE => self.draw.occlusion_conservative,
      TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN => self.draw.primitives_query,
      _ => None,
    }
  }

  fn set_query_slot(&mut self, target: u32, key: Option<QueryKey>) {
    match target {
      ANY_SAMPLES_PASSED => self.draw.occlusion = key,
      ANY_SAMPLES_PASSED_CONSERVATIVE => self.draw.occlusion_conservative = key,
      TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN => self.draw.primitives_query = key,
      _ => {}
    }
  }

  fn clear_query_slot(&mut self, key: QueryKey) {
    if self.draw.occlusion == Some(key) {
      self.draw.occlusion = None;
    }
    if self.draw.occlusion_conservative == Some(key) {
      self.draw.occlusion_conservative = None;
    }
    if self.draw.primitives_query == Some(key) {
      self.draw.primitives_query = None;
    }
  }
}

fn query_target(target: u32) -> bool {
  matches!(
    target,
    ANY_SAMPLES_PASSED
      | ANY_SAMPLES_PASSED_CONSERVATIVE
      | TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN
  )
}

/// Eight little-endian sample bytes from a resolved occlusion query.
///
/// `None` when the map does not finish. `QUERY_RESULT_AVAILABLE` does not
/// call this; it reads the flag set when the event loop turns.
pub(crate) fn map_sample_count(
  device: &wgpu::Device,
  buffer: &wgpu::Buffer,
) -> Option<u64> {
  let slice = buffer.slice(..);
  let (sender, receiver) = std::sync::mpsc::channel();
  slice.map_async(wgpu::MapMode::Read, move |result| {
    let _ = sender.send(result);
  });
  if !crate::gpu::wait_mapped(device, &receiver) {
    return None;
  }
  let view = slice.get_mapped_range().ok()?;
  let mut bytes = [0u8; 8];
  let take = view.len().min(8);
  bytes[..take].copy_from_slice(&view[..take]);
  drop(view);
  buffer.unmap();
  Some(u64::from_le_bytes(bytes))
}

/// `pname` passed to `getQuery`. Anything else is `INVALID_ENUM`.
pub(crate) fn current_query_pname(pname: u32) -> bool {
  pname == CURRENT_QUERY
}
