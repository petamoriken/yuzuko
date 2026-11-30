//! `ImageBitmap`. The color space and sample format stay inside the bitmap.

use std::cell::Cell;
use std::cell::RefCell;
use std::sync::Arc;

use yuzuko_macros::op;

use crate::raster::Raster;
use crate::vector::VectorPicture;
use crate::vector::rasterize_picture;

enum Store {
  Raster(Arc<Raster>),
  Vector(Arc<VectorPicture>),
}

pub struct ImageBitmap {
  detached: Cell<bool>,
  store: RefCell<Option<Store>>,
}

unsafe impl v8::cppgc::GarbageCollected for ImageBitmap {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"ImageBitmap"
  }
}

impl ImageBitmap {
  pub fn from_raster(raster: Raster) -> Self {
    Self::from_shared(Arc::new(raster))
  }

  pub(crate) fn from_shared(raster: Arc<Raster>) -> Self {
    Self {
      detached: Cell::new(false),
      store: RefCell::new(Some(Store::Raster(raster))),
    }
  }

  pub(crate) fn from_picture(picture: VectorPicture) -> Self {
    Self::from_shared_picture(Arc::new(picture))
  }

  pub(crate) fn from_shared_picture(picture: Arc<VectorPicture>) -> Self {
    Self {
      detached: Cell::new(false),
      store: RefCell::new(Some(Store::Vector(picture))),
    }
  }

  pub fn is_detached(&self) -> bool {
    self.detached.get()
  }

  pub fn copy_raster(&self) -> Option<Raster> {
    match self.store.borrow().as_ref()? {
      Store::Raster(raster) => Some(Raster::clone(raster)),
      Store::Vector(picture) => rasterize_picture(picture),
    }
  }

  /// Another handle to the pixel allocation. A transfer parks this.
  ///
  /// A vector picture has no pixel allocation. Its transfer parks the picture.
  pub(crate) fn share_raster(&self) -> Option<Arc<Raster>> {
    match self.store.borrow().as_ref()? {
      Store::Raster(raster) => Some(Arc::clone(raster)),
      Store::Vector(_) => None,
    }
  }

  pub fn picture(&self) -> Option<Arc<VectorPicture>> {
    match self.store.borrow().as_ref()? {
      Store::Vector(picture) => Some(Arc::clone(picture)),
      Store::Raster(_) => None,
    }
  }

  /// Detaches the bitmap and returns its pixels.
  ///
  /// A shared allocation is copied so the other handle keeps its bytes. A
  /// vector picture is rasterized first. A failed rasterize leaves it open.
  pub fn take_raster(&self) -> Option<Raster> {
    if self.detached.get() {
      return None;
    }
    let store = self.store.borrow_mut().take()?;
    match store {
      Store::Raster(raster) => {
        self.detached.set(true);
        Some(
          Arc::try_unwrap(raster)
            .unwrap_or_else(|raster| Raster::clone(&raster)),
        )
      }
      Store::Vector(picture) => match rasterize_picture(&picture) {
        Some(raster) => {
          self.detached.set(true);
          Some(raster)
        }
        None => {
          *self.store.borrow_mut() = Some(Store::Vector(picture));
          None
        }
      },
    }
  }

  pub(crate) fn neuter(&self) {
    self.detached.set(true);
    *self.store.borrow_mut() = None;
  }
}

fn store_width(store: &Store) -> f64 {
  match store {
    Store::Raster(raster) => f64::from(raster.width),
    Store::Vector(picture) => f64::from(picture.width),
  }
}

fn store_height(store: &Store) -> f64 {
  match store {
    Store::Raster(raster) => f64::from(raster.height),
    Store::Vector(picture) => f64::from(picture.height),
  }
}

#[op]
impl ImageBitmap {
  #[getter]
  fn width(&self) -> f64 {
    if self.detached.get() {
      return 0.0;
    }
    self.store.borrow().as_ref().map(store_width).unwrap_or(0.0)
  }

  #[getter]
  fn height(&self) -> f64 {
    if self.detached.get() {
      return 0.0;
    }
    self
      .store
      .borrow()
      .as_ref()
      .map(store_height)
      .unwrap_or(0.0)
  }

  fn close(&self) {
    self.neuter();
  }
}
