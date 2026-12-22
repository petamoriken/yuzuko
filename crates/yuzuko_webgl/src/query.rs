//! Occlusion queries and the primitive count written by transform feedback.
//!
//! `QueryType::Occlusion` is a core wgpu query. One draw allocates a fresh
//! set and resolves that index into a buffer that maps once the draw is
//! submitted. Every active occlusion query keeps that count and folds it
//! into its result when the map has finished. The primitive query is a CPU
//! count from the capture.

use std::rc::Rc;
use std::sync::{Arc, OnceLock};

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
    stored.pending.clear();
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
      if !stored.available || stored.active {
        return QueryRead::Bool(false);
      }
      return QueryRead::Bool(self.poll_query(key));
    }
    // A result read before it is available waits for the GPU. A count above
    // zero already decides an occlusion result.
    if stored.result == 0 && !self.poll_query(key) {
      self.flush_draws();
      crate::gpu::poll(&self.device);
      self.poll_query(key);
    }
    let Some(stored) = self.draw.queries.get(key) else {
      return QueryRead::Missing;
    };
    // WebGL 2 §5.31: QUERY_RESULT is a GLuint. An occlusion query reports
    // 1 when any sample passed.
    if stored.target == Some(TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN) {
      QueryRead::Uint(u32::try_from(stored.result).unwrap_or(u32::MAX))
    } else {
      QueryRead::Uint(u32::from(stored.result > 0))
    }
  }

  pub(crate) fn record_occlusion_samples(&mut self, count: SampleCount) {
    let count = Rc::new(count);
    for slot in [self.draw.occlusion, self.draw.occlusion_conservative] {
      let Some(key) = slot else {
        continue;
      };
      if let Some(query) = self.draw.queries.get_mut(key) {
        // Folding the finished counts keeps a long query from growing.
        fold_counts(query);
        query.pending.push(Rc::clone(&count));
      }
    }
  }

  /// Submits the draws `key` waits for, and folds the counts the GPU has
  /// reported. `true` when none is left. This does not wait.
  fn poll_query(&mut self, key: QueryKey) -> bool {
    let waiting = |query: &GpuQuery| !query.pending.is_empty();
    if !self.draw.queries.get(key).is_some_and(waiting) {
      return true;
    }
    self.submit_draws();
    // A failed poll means the device is lost, and the counts report that.
    let _ = self.device.poll(wgpu::PollType::Poll);
    let Some(query) = self.draw.queries.get_mut(key) else {
      return true;
    };
    fold_counts(query);
    query.pending.is_empty()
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

/// The sample count of one draw, mapped once the draw has run.
pub(crate) struct SampleCount {
  buffer: wgpu::Buffer,
  mapped: Arc<OnceLock<bool>>,
}

impl SampleCount {
  /// `None` while the GPU has not finished. A failed map counts no samples.
  fn get(&self) -> Option<u64> {
    if !*self.mapped.get()? {
      return Some(0);
    }
    let Ok(view) = self.buffer.slice(..).get_mapped_range() else {
      return Some(0);
    };
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&view[..8]);
    Some(u64::from_le_bytes(bytes))
  }
}

fn fold_counts(query: &mut GpuQuery) {
  query.pending.retain(|count| match count.get() {
    Some(samples) => {
      query.result |= samples;
      false
    }
    None => true,
  });
}

/// Records the resolve of index 0 of `set`, and maps the count when the
/// encoder is submitted.
pub(crate) fn resolve_occlusion(
  device: &wgpu::Device,
  encoder: &mut wgpu::CommandEncoder,
  set: &wgpu::QuerySet,
) -> SampleCount {
  let resolve = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgl-occlusion"),
    size: 8,
    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
    mapped_at_creation: false,
  });
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgl-occlusion-read"),
    size: 8,
    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    mapped_at_creation: false,
  });
  encoder.resolve_query_set(set, 0..1, &resolve, 0);
  encoder.copy_buffer_to_buffer(&resolve, 0, &buffer, 0, 8);
  let mapped = Arc::new(OnceLock::new());
  let report = Arc::clone(&mapped);
  encoder.map_buffer_on_submit(
    &buffer,
    wgpu::MapMode::Read,
    ..,
    move |result| {
      let _ = report.set(result.is_ok());
    },
  );
  SampleCount { buffer, mapped }
}

/// `pname` passed to `getQuery`. Anything else is `INVALID_ENUM`.
pub(crate) fn current_query_pname(pname: u32) -> bool {
  pname == CURRENT_QUERY
}
