use crate::error::{Excess, Result};

/// How far a file may expand. An archive that passes a limit is refused before anything in it is
/// inflated. How well a single part compresses says nothing: ordinary workbooks with the same long
/// text in many cells reach the best that Deflate can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub inflated_bytes_max: u64,
    pub part_bytes_max: u64,
}

impl Limits {
    /// For a file whose origin is trusted.
    pub const NONE: Self = Self {
        inflated_bytes_max: u64::MAX,
        part_bytes_max: u64::MAX,
    };

    /// `others` are the bytes of the other parts.
    ///
    /// # Errors
    ///
    /// The limit that the part or all of them pass.
    pub fn check(&self, part: u64, others: u64) -> Result<()> {
        let sizes = [
            (part, self.part_bytes_max),
            (others + part, self.inflated_bytes_max),
        ];
        match sizes.into_iter().find(|(actual, max)| actual > max) {
            Some((actual, max)) => Err(Excess { max, actual }.into()),
            None => Ok(()),
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            inflated_bytes_max: 512 * 1024 * 1024,
            part_bytes_max: 512 * 1024 * 1024,
        }
    }
}
