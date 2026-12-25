//! Host support for a `File` that names a file on disk.
//!
//! The file system names live here and `File` lives in a crate that depends on
//! this one, so that crate registers the constructor.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::OnceLock;

/// Makes a `File` object for the regular file open as the second argument.
pub type FileObjectFn = for<'s, 'i> fn(
  &mut v8::PinScope<'s, 'i>,
  &Path,
  &File,
)
  -> io::Result<v8::Local<'s, v8::Object>>;

static FILE_OBJECT: OnceLock<FileObjectFn> = OnceLock::new();

pub fn set_file_object_factory(factory: FileObjectFn) {
  let _ = FILE_OBJECT.set(factory);
}

#[cfg_attr(not(feature = "fs"), allow(dead_code))]
pub(crate) fn file_object_factory() -> Option<FileObjectFn> {
  FILE_OBJECT.get().copied()
}

/// Opens `path` for reading. A FIFO does not block until a writer arrives.
pub fn open_without_blocking(path: &Path) -> io::Result<File> {
  let mut options = OpenOptions::new();
  options.read(true);
  #[cfg(unix)]
  {
    use std::os::unix::fs::OpenOptionsExt;
    options.custom_flags(libc::O_NONBLOCK);
  }
  options.open(path)
}

/// The volume and the file within it. Two paths that name one file agree.
#[cfg(unix)]
pub fn file_identity(file: &File) -> io::Result<(u64, u64)> {
  use std::os::unix::fs::MetadataExt;
  let meta = file.metadata()?;
  Ok((meta.dev(), meta.ino()))
}

/// The volume and the file within it. Two paths that name one file agree.
#[cfg(windows)]
pub fn file_identity(file: &File) -> io::Result<(u64, u64)> {
  use std::os::windows::io::AsRawHandle;

  use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
  };

  // Safety: the structure is plain data, and the handle is open for the call.
  let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
  let ok = unsafe {
    GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info)
  };
  if ok == 0 {
    return Err(io::Error::last_os_error());
  }
  let index =
    u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
  Ok((u64::from(info.dwVolumeSerialNumber), index))
}
