//! WebGL 2 sampler objects, sync objects, and the calls that use them.
//!
//! A fence is already signaled: drawing commands are submitted before the
//! call that created them returns. Sampler parameters replace the texture's
//! min filter, mag filter, and wrap while the sampler is bound.

use slotmap::Key;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::draw::{self, GpuSampler, SamplerKey, SyncKey};
use crate::engine::Engine;

const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;

const TEXTURE_MAG_FILTER: u32 = 0x2800;
const TEXTURE_MIN_FILTER: u32 = 0x2801;
const TEXTURE_WRAP_S: u32 = 0x2802;
const TEXTURE_WRAP_T: u32 = 0x2803;
const TEXTURE_WRAP_R: u32 = 0x8072;
const TEXTURE_MIN_LOD: u32 = 0x813A;
const TEXTURE_MAX_LOD: u32 = 0x813B;
const TEXTURE_COMPARE_MODE: u32 = 0x884C;
const TEXTURE_COMPARE_FUNC: u32 = 0x884D;
const TEXTURE_MAX_ANISOTROPY_EXT: u32 = 0x84FE;
const COMPARE_REF_TO_TEXTURE: u32 = 0x884E;

const SYNC_GPU_COMMANDS_COMPLETE: u32 = 0x9117;
pub(crate) struct Sync {
  /// Control has returned to the event loop since the fence.
  released: bool,
  /// Set by wgpu when the work before the fence has run.
  done: Arc<AtomicBool>,
}

const ALREADY_SIGNALED: u32 = 0x911A;
const TIMEOUT_EXPIRED: u32 = 0x911B;
const UNSIGNALED: u32 = 0x9118;
const OBJECT_TYPE: u32 = 0x9112;
const SYNC_CONDITION: u32 = 0x9113;
const SYNC_STATUS: u32 = 0x9114;
const SYNC_FLAGS: u32 = 0x9115;
const SYNC_FENCE: u32 = 0x9116;
const SIGNALED: u32 = 0x9119;

pub(crate) enum SamplerValue {
  Int(u32),
  Float(f32),
}

impl Engine {
  pub fn create_sampler(&mut self) -> u64 {
    self.draw.samplers.insert(GpuSampler::new()).data().as_ffi()
  }

  pub fn bind_sampler(&mut self, unit: u32, sampler: u64) {
    let unit = unit as usize;
    if unit >= self.max_combined_textures as usize
      || unit >= self.draw.sampler_units.len()
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    if sampler == 0 {
      self.draw.sampler_units[unit] = None;
      return;
    }
    let key = draw::key::<SamplerKey>(sampler);
    if !self.draw.samplers.contains_key(key) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.draw.sampler_units[unit] = Some(key);
  }

  pub fn delete_sampler(&mut self, sampler: u64) {
    if sampler == 0 {
      return;
    }
    let key = draw::key::<SamplerKey>(sampler);
    if self.draw.samplers.remove(key).is_none() {
      return;
    }
    for slot in &mut self.draw.sampler_units {
      if *slot == Some(key) {
        *slot = None;
      }
    }
  }

  pub fn has_sampler(&self, sampler: u64) -> bool {
    self.draw.samplers.get(draw::key(sampler)).is_some()
  }

  pub fn bound_sampler_key(&self) -> u64 {
    let Some(key) = self
      .draw
      .sampler_units
      .get(self.draw.active_texture)
      .copied()
      .flatten()
    else {
      return 0;
    };
    if self.draw.samplers.contains_key(key) {
      key.data().as_ffi()
    } else {
      0
    }
  }

  pub fn set_sampler_parameter(
    &mut self,
    sampler: u64,
    pname: u32,
    param: f64,
  ) {
    if !param.is_finite() {
      self.set_error(INVALID_VALUE);
      return;
    }
    let key = draw::key::<SamplerKey>(sampler);
    // A created sampler accepts parameters before `bindSampler`.
    // `isSampler` stays false until that bind.
    if !self.draw.samplers.contains_key(key) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if pname == TEXTURE_MAX_ANISOTROPY_EXT {
      if !self.caps.anisotropic {
        self.set_error(INVALID_ENUM);
        return;
      }
      if param < 1.0 {
        self.set_error(INVALID_VALUE);
        return;
      }
    }
    let enum_value = param as u32;
    let valid = match pname {
      TEXTURE_MIN_FILTER => known_min(enum_value),
      TEXTURE_MAG_FILTER => known_mag(enum_value),
      TEXTURE_WRAP_S | TEXTURE_WRAP_T | TEXTURE_WRAP_R => {
        known_wrap(enum_value)
      }
      TEXTURE_MIN_LOD | TEXTURE_MAX_LOD => true,
      TEXTURE_COMPARE_MODE => {
        enum_value == 0 || enum_value == COMPARE_REF_TO_TEXTURE
      }
      TEXTURE_COMPARE_FUNC => draw::compare(enum_value).is_some(),
      TEXTURE_MAX_ANISOTROPY_EXT => true,
      _ => false,
    };
    if !valid {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some(stored) = self.draw.samplers.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    match pname {
      TEXTURE_MIN_FILTER => stored.min_filter = enum_value,
      TEXTURE_MAG_FILTER => stored.mag_filter = enum_value,
      TEXTURE_WRAP_S => stored.wrap_s = enum_value,
      TEXTURE_WRAP_T => stored.wrap_t = enum_value,
      TEXTURE_WRAP_R => stored.wrap_r = enum_value,
      TEXTURE_MIN_LOD => stored.min_lod = param as f32,
      TEXTURE_MAX_LOD => stored.max_lod = param as f32,
      TEXTURE_COMPARE_MODE => stored.compare_mode = enum_value,
      TEXTURE_COMPARE_FUNC => stored.compare_func = enum_value,
      TEXTURE_MAX_ANISOTROPY_EXT => {
        stored.max_anisotropy = (param as f32).clamp(1.0, 16.0);
      }
      _ => {}
    }
    stored.gpu = None;
  }

  pub fn sampler_parameter(
    &mut self,
    sampler: u64,
    pname: u32,
  ) -> Option<SamplerValue> {
    if pname == TEXTURE_MAX_ANISOTROPY_EXT && !self.caps.anisotropic {
      self.set_error(INVALID_ENUM);
      return None;
    }
    let key = draw::key::<SamplerKey>(sampler);
    let fields = self.draw.samplers.get(key).map(|stored| {
      (
        stored.min_filter,
        stored.mag_filter,
        stored.wrap_s,
        stored.wrap_t,
        stored.wrap_r,
        stored.min_lod,
        stored.max_lod,
        stored.compare_mode,
        stored.compare_func,
        stored.max_anisotropy,
      )
    });
    let Some(fields) = fields else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    Some(match pname {
      TEXTURE_MIN_FILTER => SamplerValue::Int(fields.0),
      TEXTURE_MAG_FILTER => SamplerValue::Int(fields.1),
      TEXTURE_WRAP_S => SamplerValue::Int(fields.2),
      TEXTURE_WRAP_T => SamplerValue::Int(fields.3),
      TEXTURE_WRAP_R => SamplerValue::Int(fields.4),
      TEXTURE_MIN_LOD => SamplerValue::Float(fields.5),
      TEXTURE_MAX_LOD => SamplerValue::Float(fields.6),
      TEXTURE_COMPARE_MODE => SamplerValue::Int(fields.7),
      TEXTURE_COMPARE_FUNC => SamplerValue::Int(fields.8),
      TEXTURE_MAX_ANISOTROPY_EXT => SamplerValue::Float(fields.9),
      _ => {
        self.set_error(INVALID_ENUM);
        return None;
      }
    })
  }

  pub fn fence_sync(&mut self, condition: u32, flags: u32) -> u64 {
    if condition != SYNC_GPU_COMMANDS_COMPLETE {
      self.set_error(INVALID_ENUM);
      return 0;
    }
    if flags != 0 {
      self.set_error(INVALID_VALUE);
      return 0;
    }
    let done = Arc::new(AtomicBool::new(false));
    let called = Arc::clone(&done);
    self
      .queue()
      .on_submitted_work_done(move || called.store(true, Ordering::Release));
    let sync = Sync {
      released: false,
      done,
    };
    self.draw.syncs.insert(sync).data().as_ffi()
  }

  pub fn client_wait_sync(
    &mut self,
    sync: u64,
    flags: u32,
    timeout: f64,
  ) -> u32 {
    const WAIT_FAILED: u32 = 0x911D;
    if !self.live_sync(sync) {
      self.set_error(INVALID_VALUE);
      return WAIT_FAILED;
    }
    if flags != 0 && flags != 1 {
      self.set_error(INVALID_VALUE);
      return WAIT_FAILED;
    }
    // WebGL 2 §5.30: a timeout above MAX_CLIENT_WAIT_TIMEOUT_WEBGL, which
    // is 0, does not wait.
    if timeout > 0.0 {
      self.set_error(INVALID_OPERATION);
      return WAIT_FAILED;
    }
    if self.sync_signaled(sync) {
      ALREADY_SIGNALED
    } else {
      TIMEOUT_EXPIRED
    }
  }

  pub fn wait_sync(&mut self, sync: u64, flags: u32, timeout: f64) {
    if !self.live_sync(sync) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if flags != 0 || timeout != -1.0 {
      self.set_error(INVALID_VALUE);
    }
  }

  pub fn delete_sync(&mut self, sync: u64) {
    if sync == 0 {
      return;
    }
    self.draw.syncs.remove(draw::key::<SyncKey>(sync));
  }

  pub fn has_sync(&self, sync: u64) -> bool {
    self.live_sync(sync)
  }

  pub fn sync_parameter(&mut self, sync: u64, pname: u32) -> Option<u32> {
    if !self.live_sync(sync) {
      self.set_error(INVALID_VALUE);
      return None;
    }
    Some(match pname {
      OBJECT_TYPE => SYNC_FENCE,
      SYNC_STATUS if self.sync_signaled(sync) => SIGNALED,
      SYNC_STATUS => UNSIGNALED,
      SYNC_CONDITION => SYNC_GPU_COMMANDS_COMPLETE,
      SYNC_FLAGS => 0,
      _ => {
        self.set_error(INVALID_ENUM);
        return None;
      }
    })
  }

  /// Signaled once control has returned to the event loop and the GPU has
  /// finished the commands before the fence. This does not wait.
  fn sync_signaled(&self, sync: u64) -> bool {
    let Some(sync) = self.draw.syncs.get(draw::key::<SyncKey>(sync)) else {
      return false;
    };
    if !sync.released {
      return false;
    }
    // A failed poll means the device is lost, and nothing more will run.
    self.device.poll(wgpu::PollType::Poll).is_err()
      || sync.done.load(Ordering::Acquire)
  }

  /// WebGL 2 §5.30 and §5.31: runs once control returns to the event loop.
  /// A sync may then signal, and every ended query is available.
  pub fn release_task_results(&mut self) {
    for sync in self.draw.syncs.values_mut() {
      sync.released = true;
    }
    let mut counting = false;
    for query in self.draw.queries.values_mut() {
      if query.held {
        query.held = false;
        query.available = true;
        counting |= !query.pending.is_empty();
      }
    }
    // The counts of an ended query map once its draws are submitted.
    if counting {
      self.submit_draws();
    }
  }

  fn live_sync(&self, sync: u64) -> bool {
    sync != 0 && self.draw.syncs.contains_key(draw::key(sync))
  }
}

fn known_min(filter: u32) -> bool {
  matches!(filter, 0x2600 | 0x2601 | 0x2700 | 0x2701 | 0x2702 | 0x2703)
}

fn known_mag(filter: u32) -> bool {
  matches!(filter, 0x2600 | 0x2601)
}

fn known_wrap(mode: u32) -> bool {
  matches!(mode, 0x2901 | 0x812F | 0x8370)
}
