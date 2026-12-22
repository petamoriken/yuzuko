//! Pixels that are ready after the current call returns.
//!
//! A [`Later`] is captured while the call runs, so later drawing does not
//! change it. The rest of the work happens on the job pool, or after the GPU
//! has finished.

use std::sync::{Arc, OnceLock};

use crate::wait::after_gpu;

type Work<T> = Box<dyn FnOnce() -> T + Send>;

/// A value that the job pool, or the GPU and then the job pool, will produce.
pub struct Later<T>(Kind<T>);

enum Kind<T> {
  Compute(Work<T>),
  Gpu {
    device: wgpu::Device,
    ready: Box<dyn Fn() -> bool>,
    /// Runs on this thread once `ready` is true.
    take: Box<dyn FnOnce() -> Work<T>>,
  },
}

impl<T: Send + 'static> Later<T> {
  /// `work` runs on the job pool.
  pub fn new(work: impl FnOnce() -> T + Send + 'static) -> Self {
    Self(Kind::Compute(Box::new(work)))
  }

  /// Copies `texture` to a buffer now. `finish` gets the tightly packed rows,
  /// or `None` when the buffer cannot be mapped.
  pub fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    bytes_per_pixel: usize,
    finish: impl FnOnce(Option<Vec<u8>>) -> T + Send + 'static,
  ) -> Self {
    let width = texture.size().width;
    let height = texture.size().height;
    let tight = width as usize * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
    let stride = tight.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-read-texture"),
      size: stride as u64 * u64::from(height),
      usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
      mapped_at_creation: false,
    });
    let mut encoder =
      device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yuzuko-read-texture"),
      });
    encoder.copy_texture_to_buffer(
      texture.as_image_copy(),
      wgpu::TexelCopyBufferInfo {
        buffer: &buffer,
        layout: wgpu::TexelCopyBufferLayout {
          offset: 0,
          bytes_per_row: Some(stride as u32),
          rows_per_image: Some(height),
        },
      },
      texture.size(),
    );
    queue.submit([encoder.finish()]);
    let mapped = Arc::new(OnceLock::new());
    let report = Arc::clone(&mapped);
    buffer
      .slice(..)
      .map_async(wgpu::MapMode::Read, move |result| {
        let _ = report.set(result.is_ok());
      });
    let ready = Arc::clone(&mapped);
    let take = move || -> Work<T> {
      let pixels = (mapped.get() == Some(&true))
        .then(|| {
          let view = buffer.slice(..).get_mapped_range().ok()?;
          let mut pixels = Vec::with_capacity(tight * height as usize);
          for row in view.chunks(stride).take(height as usize) {
            pixels.extend_from_slice(&row[..tight]);
          }
          drop(view);
          buffer.unmap();
          Some(pixels)
        })
        .flatten();
      Box::new(move || finish(pixels))
    };
    Self(Kind::Gpu {
      device: device.clone(),
      ready: Box::new(move || ready.get().is_some()),
      take: Box::new(take),
    })
  }

  /// Runs `then` on the job pool after the value is produced.
  pub fn map<U: Send + 'static>(
    self,
    then: impl FnOnce(T) -> U + Send + 'static,
  ) -> Later<U> {
    match self.0 {
      Kind::Compute(work) => Later::new(move || then(work())),
      Kind::Gpu {
        device,
        ready,
        take,
      } => Later(Kind::Gpu {
        device,
        ready,
        take: Box::new(move || {
          let work = take();
          Box::new(move || then(work()))
        }),
      }),
    }
  }

  /// Runs `finish` in a later task with the value. A panic is `Err`.
  pub fn run(
    self,
    finish: impl FnOnce(&mut v8::PinScope, Result<T, ()>) + 'static,
  ) {
    match self.0 {
      Kind::Compute(work) => yuzuko_core::spawn(work, finish),
      Kind::Gpu {
        device,
        ready,
        take,
      } => after_gpu(device, ready, move |_scope| {
        yuzuko_core::spawn(take(), finish);
      }),
    }
  }
}
