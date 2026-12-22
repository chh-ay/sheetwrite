use std::io::Read;
use std::ops::Range;

use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_HAS_MORE_INPUT, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

use super::read_exact;
use crate::convert::{u64_from_usize, usize_from_u64};
use crate::error::{Result, ZipFault};

const COMPRESSED_BYTES: usize = 64 * 1024;
/// The farthest back deflated data refers.
const HISTORY_BYTES: usize = 32 * 1024;
const INFLATED_BYTES: usize = 64 * 1024;

/// Inflates one entry after another through the same buffers.
pub(super) struct Inflater {
    decompressor: Box<DecompressorOxide>,
    /// Bytes of the entry still in the file.
    compressed_left: u64,
    compressed: Vec<u8>,
    staged: Range<usize>,
    /// The history, then new bytes. Without a ring the output needs no masking and no second copy:
    /// 44 ms instead of 54 ms for a 46 MB worksheet.
    inflated: Vec<u8>,
    pending: Range<usize>,
    finished: bool,
}

impl Inflater {
    pub(super) fn new() -> Self {
        Self {
            decompressor: Box::default(),
            compressed_left: 0,
            compressed: vec![0; COMPRESSED_BYTES],
            staged: 0..0,
            inflated: vec![0; HISTORY_BYTES + INFLATED_BYTES],
            pending: 0..0,
            finished: false,
        }
    }

    pub(super) fn start(&mut self, compressed_bytes: u64) {
        self.decompressor.init();
        self.compressed_left = compressed_bytes;
        self.staged = 0..0;
        self.pending = 0..0;
        self.finished = false;
    }

    /// Reads the entry's next bytes from `file`, which stands where the last call left it. Gives 0
    /// only at the end of the entry.
    pub(super) fn read(&mut self, file: &mut impl Read, target: &mut [u8]) -> Result<usize> {
        while self.pending.is_empty() && !self.finished {
            if self.staged.is_empty() {
                self.stage(file)?;
            }
            self.inflate()?;
        }
        let count = self.pending.len().min(target.len());
        let given = self.pending.start..self.pending.start + count;
        target[..count].copy_from_slice(&self.inflated[given]);
        self.pending.start += count;
        Ok(count)
    }

    fn stage(&mut self, file: &mut impl Read) -> Result<()> {
        let count = usize_from_u64(self.compressed_left).min(self.compressed.len());
        read_exact(file, &mut self.compressed[..count])?;
        self.compressed_left -= u64_from_usize(count);
        self.staged = 0..count;
        Ok(())
    }

    /// Inflates staged bytes behind the ones given out, once none are pending.
    fn inflate(&mut self) -> Result<()> {
        if self.pending.end == self.inflated.len() {
            let history = self.pending.end - HISTORY_BYTES..self.pending.end;
            self.inflated.copy_within(history, 0);
            self.pending = HISTORY_BYTES..HISTORY_BYTES;
        }
        let more_input = if self.compressed_left > 0 {
            TINFL_FLAG_HAS_MORE_INPUT
        } else {
            0
        };
        let (status, consumed, written) = decompress(
            &mut self.decompressor,
            &self.compressed[self.staged.clone()],
            &mut self.inflated,
            self.pending.end,
            TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF | more_input,
        );
        self.staged.start += consumed;
        self.pending.end += written;
        self.finished = status == TINFLStatus::Done;
        let goes_on = matches!(
            status,
            TINFLStatus::NeedsMoreInput | TINFLStatus::HasMoreOutput
        ) && (consumed > 0 || written > 0);
        if self.finished || goes_on {
            Ok(())
        } else {
            Err(ZipFault::Deflate.into())
        }
    }
}
