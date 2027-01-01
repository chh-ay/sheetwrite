use crate::error::{Result, ZipFault};

/// Little-endian numbers one after the other, checked against the end. Each function fails when
/// fewer bytes are left than it needs.
#[derive(Debug)]
pub struct Fields<'a>(pub &'a [u8]);

#[expect(
    clippy::missing_errors_doc,
    reason = "the type says when each of them fails"
)]
impl<'a> Fields<'a> {
    pub fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(ZipFault::Truncated)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT]> {
        let (taken, rest) = self.0.split_first_chunk().ok_or(ZipFault::Truncated)?;
        self.0 = rest;
        Ok(*taken)
    }

    pub fn u8(&mut self) -> Result<u8> {
        self.array().map(u8::from_le_bytes)
    }

    pub fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    pub fn i64(&mut self) -> Result<i64> {
        self.array().map(i64::from_le_bytes)
    }

    /// A size, which the format stores as an `i64`.
    #[expect(clippy::map_err_ignore, reason = "only a negative size fails")]
    pub fn size(&mut self) -> Result<usize> {
        usize::try_from(self.i64()?).map_err(|_| ZipFault::Size.into())
    }
}
