//! A descriptor owned by `Yuzuko.demux`.
//!
//! Reads are positional, so the original `FsFile` offset stays where the
//! caller left it. On Unix the duplicate shares that offset and `pread` does
//! not move it. On Windows a duplicated handle shares the file pointer, and
//! both `seek` and `seek_read` move it, so the demuxer reopens the file. That
//! handle has its own pointer and only the read access the original handle
//! already has. A pipe is not reopened; reading it moves the shared offset.

use std::io::{self, Read};
use std::sync::Arc;

/// Bytes already read from a descriptor that cannot be seeked.
#[derive(Debug)]
pub enum DemuxSource {
  /// A regular file. Sample bytes stay on disk until a read asks for them.
  Random(MediaFile),
  /// The bytes from the current position through EOF.
  Sequential(Vec<u8>),
}

/// The demuxer's descriptor and the length captured when it was opened.
#[derive(Clone, Debug)]
pub struct MediaFile {
  inner: Arc<MediaInner>,
}

#[derive(Debug)]
struct MediaInner {
  file: Positional,
  len: u64,
}

impl MediaFile {
  pub(crate) fn new(file: std::fs::File, len: u64) -> io::Result<Self> {
    Ok(Self {
      inner: Arc::new(MediaInner {
        file: Positional::open(file)?,
        len,
      }),
    })
  }

  pub fn len(&self) -> u64 {
    self.inner.len
  }

  pub fn is_empty(&self) -> bool {
    self.inner.len == 0
  }

  pub fn read_exact_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<()> {
    if dst.is_empty() {
      return Ok(());
    }
    let end = offset
      .checked_add(dst.len() as u64)
      .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "range"))?;
    if end > self.inner.len {
      return Err(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "read past the end of the file",
      ));
    }
    self.inner.file.read_exact_at(offset, dst)
  }

  pub fn read_all(&self) -> io::Result<Vec<u8>> {
    let len = usize::try_from(self.inner.len).map_err(|_| {
      io::Error::new(io::ErrorKind::InvalidData, "the file is too large")
    })?;
    let mut bytes = vec![0u8; len];
    self.read_exact_at(0, &mut bytes)?;
    Ok(bytes)
  }
}

/// Handle used for ranged reads. On Windows it is a separate file object.
#[derive(Debug)]
struct Positional {
  #[cfg(unix)]
  file: std::fs::File,
  #[cfg(windows)]
  file: std::sync::Mutex<std::fs::File>,
  #[cfg(not(any(unix, windows)))]
  file: std::fs::File,
}

impl Positional {
  fn open(file: std::fs::File) -> io::Result<Self> {
    #[cfg(windows)]
    let file = std::sync::Mutex::new(reopen(file)?);
    Ok(Self { file })
  }

  fn read_exact_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
      use std::os::unix::fs::FileExt;
      self.file.read_exact_at(dst, offset)
    }
    #[cfg(windows)]
    {
      use std::io::{Read, Seek, SeekFrom};
      // Two ranged reads must not interleave a seek and a read. This lock
      // is the demuxer's handle, not the caller's.
      let mut file =
        self.file.lock().unwrap_or_else(|error| error.into_inner());
      file.seek(SeekFrom::Start(offset))?;
      file.read_exact(dst)
    }
    #[cfg(not(any(unix, windows)))]
    {
      let _ = (self, offset, dst);
      Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "positional read is not available",
      ))
    }
  }
}

#[cfg(windows)]
fn reopen(file: std::fs::File) -> io::Result<std::fs::File> {
  use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
  use windows_sys::Win32::Foundation::{
    GetLastError, HANDLE, INVALID_HANDLE_VALUE,
  };
  use windows_sys::Win32::Storage::FileSystem::{
    FILE_GENERIC_READ, FILE_READ_DATA, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, ReOpenFile,
  };
  // `try_clone` is `DuplicateHandle`. Both handles are one file object, so
  // a seek on either moves the caller's offset. `ReOpenFile` is a new file
  // object. It must not be asked for read access the original handle lacks:
  // `FILE_GENERIC_READ` would let a write-only handle read the file.
  let granted = granted_access(&file)?;
  let desired = granted & FILE_GENERIC_READ;
  if desired & FILE_READ_DATA == 0 {
    return Err(io::Error::from_raw_os_error(
      windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED as i32,
    ));
  }
  let handle = unsafe {
    ReOpenFile(
      file.as_raw_handle() as HANDLE,
      desired,
      FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
      0,
    )
  };
  if handle.is_null() || handle == INVALID_HANDLE_VALUE {
    return Err(io::Error::from_raw_os_error(
      unsafe { GetLastError() } as i32
    ));
  }
  let owned = unsafe { OwnedHandle::from_raw_handle(handle as _) };
  drop(file);
  Ok(std::fs::File::from(owned))
}

/// Access mask granted to this handle. `FileAccessInformation` is class 8.
#[cfg(windows)]
fn granted_access(file: &std::fs::File) -> io::Result<u32> {
  use std::os::windows::io::AsRawHandle;
  use windows_sys::Wdk::Storage::FileSystem::{
    FILE_ACCESS_INFORMATION, FileAccessInformation, NtQueryInformationFile,
  };
  use windows_sys::Win32::Foundation::HANDLE;
  use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
  let mut info = FILE_ACCESS_INFORMATION::default();
  let mut status = IO_STATUS_BLOCK::default();
  let result = unsafe {
    NtQueryInformationFile(
      file.as_raw_handle() as HANDLE,
      &mut status,
      (&mut info as *mut FILE_ACCESS_INFORMATION).cast(),
      std::mem::size_of::<FILE_ACCESS_INFORMATION>() as u32,
      FileAccessInformation,
    )
  };
  if result < 0 {
    return Err(io::Error::other("the file access could not be read"));
  }
  Ok(info.AccessFlags)
}

/// Reads a non-file descriptor through EOF. The shared offset moves.
pub(crate) fn read_to_end(file: &mut std::fs::File) -> io::Result<Vec<u8>> {
  let mut bytes = Vec::new();
  file.read_to_end(&mut bytes)?;
  Ok(bytes)
}

#[cfg(test)]
mod tests {
  use std::io::{Seek, SeekFrom, Write};

  use super::*;

  #[test]
  fn positional_read_leaves_the_caller_offset() {
    let path = std::env::temp_dir()
      .join(format!("yuzuko-demux-pread-{}", std::process::id()));
    {
      let mut created = std::fs::File::create(&path).unwrap();
      created.write_all(b"abcdefghij").unwrap();
    }
    let mut original = std::fs::File::open(&path).unwrap();
    original.seek(SeekFrom::Start(3)).unwrap();
    let dup = original.try_clone().unwrap();
    let media = MediaFile::new(dup, 10).unwrap();
    let mut buf = [0u8; 4];
    media.read_exact_at(6, &mut buf).unwrap();
    assert_eq!(&buf, b"ghij");
    assert_eq!(original.stream_position().unwrap(), 3);
    let err = media.read_exact_at(8, &mut buf).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    let _ = std::fs::remove_file(&path);
  }

  #[cfg(windows)]
  #[test]
  fn a_write_only_handle_cannot_be_read() {
    let path = std::env::temp_dir()
      .join(format!("yuzuko-demux-write-only-{}", std::process::id()));
    std::fs::write(&path, b"secret-bytes").unwrap();
    let write_only =
      std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    let denied = MediaFile::new(write_only, 12).unwrap_err();
    assert_eq!(denied.kind(), io::ErrorKind::PermissionDenied);
    let readable = std::fs::File::open(&path).unwrap();
    let media = MediaFile::new(readable, 12).unwrap();
    let mut buf = [0u8; 6];
    media.read_exact_at(0, &mut buf).unwrap();
    assert_eq!(&buf, b"secret");
    let _ = std::fs::remove_file(&path);
  }
}
