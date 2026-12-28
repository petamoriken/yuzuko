//! What the integration tests share.

use std::ffi::OsStr;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A directory of one test, removed when it goes out of scope. A packaged
/// application in it holds a copy of the runtime, so leaving them fills the
/// disk.
pub struct Scratch(PathBuf);

impl Scratch {
  pub fn new(path: PathBuf) -> Self {
    Self(path)
  }
}

impl Deref for Scratch {
  type Target = PathBuf;

  fn deref(&self) -> &PathBuf {
    &self.0
  }
}

impl AsRef<Path> for Scratch {
  fn as_ref(&self) -> &Path {
    &self.0
  }
}

impl AsRef<OsStr> for Scratch {
  fn as_ref(&self) -> &OsStr {
    self.0.as_os_str()
  }
}

impl Drop for Scratch {
  fn drop(&mut self) {
    // A process still running from it keeps a Windows directory.
    let _ = std::fs::remove_dir_all(&self.0);
  }
}
