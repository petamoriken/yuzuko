//! A random-access view of a media file.
//!
//! The memory parser borrows a slice. A file parser reads only the ranges the
//! index needs.

#[derive(Debug)]
pub(crate) enum RangeError {
  Bounds,
  Io,
}

pub(crate) trait RangeRead {
  fn len(&self) -> usize;

  fn is_empty(&self) -> bool {
    self.len() == 0
  }

  fn copy_at(&self, at: usize, dst: &mut [u8]) -> Result<(), RangeError>;
}

pub(crate) struct SliceInput<'a>(pub &'a [u8]);

#[cfg(test)]
pub(crate) struct Counting<'a> {
  inner: SliceInput<'a>,
  read: std::cell::Cell<usize>,
}

#[cfg(test)]
impl<'a> Counting<'a> {
  pub(crate) fn new(bytes: &'a [u8]) -> Self {
    Self {
      inner: SliceInput(bytes),
      read: std::cell::Cell::new(0),
    }
  }

  pub(crate) fn read(&self) -> usize {
    self.read.get()
  }
}

#[cfg(test)]
impl RangeRead for Counting<'_> {
  fn len(&self) -> usize {
    self.inner.len()
  }

  fn copy_at(&self, at: usize, dst: &mut [u8]) -> Result<(), RangeError> {
    self.read.set(self.read.get() + dst.len());
    self.inner.copy_at(at, dst)
  }
}

impl RangeRead for SliceInput<'_> {
  fn len(&self) -> usize {
    self.0.len()
  }

  fn copy_at(&self, at: usize, dst: &mut [u8]) -> Result<(), RangeError> {
    let end = at.checked_add(dst.len()).ok_or(RangeError::Bounds)?;
    let src = self.0.get(at..end).ok_or(RangeError::Bounds)?;
    dst.copy_from_slice(src);
    Ok(())
  }
}
