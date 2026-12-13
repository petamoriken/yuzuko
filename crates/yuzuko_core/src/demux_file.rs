//! A duplicate descriptor for `Yuzuko.demux`.
//!
//! The duplicate is owned by the demuxer. Reads use a positional call, so the
//! original `FsFile` offset stays where the caller left it. On Unix the
//! duplicate shares that offset; `pread` does not move it. On Windows an
//! overlapped read does not move it either.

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

/// A duplicated file descriptor and the length captured when it was opened.
#[derive(Clone, Debug)]
pub struct MediaFile {
  inner: Arc<MediaInner>,
}

#[derive(Debug)]
struct MediaInner {
  file: std::fs::File,
  len: u64,
}

impl MediaFile {
  pub(crate) fn new(file: std::fs::File, len: u64) -> Self {
    Self {
      inner: Arc::new(MediaInner { file, len }),
    }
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
    read_exact_at(&self.inner.file, offset, dst)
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

fn read_exact_at(
  file: &std::fs::File,
  offset: u64,
  dst: &mut [u8],
) -> io::Result<()> {
  #[cfg(unix)]
  {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(dst, offset)
  }
  #[cfg(windows)]
  {
    use std::os::windows::fs::FileExt;
    let mut filled = 0;
    while filled < dst.len() {
      let at = offset + filled as u64;
      let read = file.seek_read(&mut dst[filled..], at)?;
      if read == 0 {
        return Err(io::Error::new(
          io::ErrorKind::UnexpectedEof,
          "failed to fill the whole buffer",
        ));
      }
      filled += read;
    }
    Ok(())
  }
  #[cfg(not(any(unix, windows)))]
  {
    let _ = (file, offset, dst);
    Err(io::Error::new(
      io::ErrorKind::Unsupported,
      "positional read is not available",
    ))
  }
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
    let media = MediaFile::new(dup, 10);
    let mut buf = [0u8; 4];
    media.read_exact_at(6, &mut buf).unwrap();
    assert_eq!(&buf, b"ghij");
    assert_eq!(original.stream_position().unwrap(), 3);
    let err = media.read_exact_at(8, &mut buf).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    let _ = std::fs::remove_file(&path);
  }
}
