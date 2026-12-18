//! The three ways bytes cross the crate's edge: a stream in, a stream out, and
//! a file read at any offset. Readers and writers are generic over them, so
//! the same code serves a file, a buffer and a host that feeds chunks.

use std::io::{Read, Seek, SeekFrom, Write};

use crate::convert::{u64_from_usize, usize_from_u64};
use crate::error::{Error, Result, ZipFault};

/// Bytes read front to back, such as one inflated part.
pub trait Input {
    /// Reads up to `target.len()` bytes; `Ok(0)` means the input ended.
    fn read(&mut self, target: &mut [u8]) -> Result<usize>;
}

impl<R: Read> Input for R {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        Ok(Read::read(self, target)?)
    }
}

/// Bytes written front to back: the archive a writer produces.
pub trait Output {
    /// Writes all of `bytes`.
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
}

impl<W: Write> Output for W {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        Ok(self.write_all(bytes)?)
    }
}

/// A package file that can be read at any offset. The archive reader holds
/// only its directory and one entry's buffers, never the file.
pub trait RandomAccess {
    /// The file's size in bytes.
    fn size(&self) -> u64;

    /// Fills `target` from `offset`; fails when the file ends first.
    fn read_at(&mut self, offset: u64, target: &mut [u8]) -> Result<()>;
}

impl RandomAccess for &[u8] {
    fn size(&self) -> u64 {
        u64_from_usize(self.len())
    }

    fn read_at(&mut self, offset: u64, target: &mut [u8]) -> Result<()> {
        let start = usize_from_u64(offset);
        let bytes = start
            .checked_add(target.len())
            .and_then(|end| self.get(start..end))
            .ok_or(ZipFault::Truncated)?;
        target.copy_from_slice(bytes);
        Ok(())
    }
}

/// The bytes of a file a host handed over and that the reader owns.
impl RandomAccess for Box<[u8]> {
    fn size(&self) -> u64 {
        u64_from_usize(self.len())
    }

    fn read_at(&mut self, offset: u64, target: &mut [u8]) -> Result<()> {
        (&**self).read_at(offset, target)
    }
}

/// A file borrowed from its owner, such as an archive's while one entry is read.
impl<R: RandomAccess> RandomAccess for &mut R {
    fn size(&self) -> u64 {
        (**self).size()
    }

    fn read_at(&mut self, offset: u64, target: &mut [u8]) -> Result<()> {
        (**self).read_at(offset, target)
    }
}

/// A [`RandomAccess`] over anything that reads and seeks, such as a `File`.
#[derive(Debug)]
pub struct Seekable<F> {
    file: F,
    size: u64,
}

impl<F: Read + Seek> Seekable<F> {
    /// Wraps `file`, whose size is where its end seeks to.
    pub fn new(mut file: F) -> Result<Self> {
        let size = file.seek(SeekFrom::End(0))?;
        Ok(Self { file, size })
    }
}

impl<F: Read + Seek> RandomAccess for Seekable<F> {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&mut self, offset: u64, target: &mut [u8]) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(target).map_err(|error| {
            if error.kind() == std::io::ErrorKind::UnexpectedEof {
                ZipFault::Truncated.into()
            } else {
                Error::from(error)
            }
        })
    }
}
