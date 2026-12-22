use std::io::Read;

use crate::error::Result;

/// Bytes read front to back, such as a part of a package.
pub trait Input {
    /// Reads up to `target.len()` bytes. Gives 0 only at the end.
    fn read(&mut self, target: &mut [u8]) -> Result<usize>;
}

impl<R: Read> Input for R {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        Ok(Read::read(self, target)?)
    }
}
