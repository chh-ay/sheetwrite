use sheetwrite_base::number_conversion::{u32_halves, usize_from_u32};

use super::Budget;
use crate::error::{ModelFault, Result};
use crate::fields::Fields;

/// The value of a run whose rows are the first packed ones. A later such run has this less the
/// number of packed rows before it.
pub(super) const PACKED_RUN: i32 = -1;
const WORD_BITS: u32 = u64::BITS;

/// Up to 1,048,576 rows of a column. Equal rows are stored as runs, the others packed one after the
/// other ([MS-XLDM] 2.7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Segment {
    pub(super) row_count: usize,
    /// 1 to 32.
    pub(super) bits_per_row: u32,
    /// What a packed 0 stands for.
    pub(super) first_id: i32,
    pub(super) run_count: usize,
}

type Word = [u8; 8];

pub(super) fn read_ids(file: &[u8], segments: &[Segment], budget: &mut Budget) -> Result<Vec<i32>> {
    let mut row_count: usize = 0;
    for segment in segments {
        row_count = row_count.saturating_add(segment.row_count);
    }
    budget.take(row_count, size_of::<i32>())?;

    let mut ids = Vec::new();
    ids.try_reserve_exact(row_count)?;
    let mut fields = Fields(file);
    for segment in segments {
        let runs = words(&mut fields)?;
        let packed = words(&mut fields)?;
        segment
            .unpack(runs, packed, &mut ids)
            .ok_or(ModelFault::Rows)?;
    }

    Ok(ids)
}

fn words<'a>(fields: &mut Fields<'a>) -> Result<&'a [Word]> {
    let bytes = fields.size()?.saturating_mul(size_of::<Word>());
    Ok(fields.take(bytes)?.as_chunks().0)
}

impl Segment {
    fn unpack(&self, runs: &[Word], packed: &[Word], ids: &mut Vec<i32>) -> Option<()> {
        let end = ids.len() + self.row_count;
        let mut packed_ids = self.packed_ids(packed);
        let mut next_packed_run = PACKED_RUN;
        for run in runs.get(..self.run_count)? {
            let (count, id) = u32_halves(u64::from_le_bytes(*run));
            let value = id.cast_signed();
            let run_end = ids.len().checked_add(usize_from_u32(count))?;
            if run_end > end {
                return None;
            }

            if value == next_packed_run {
                let rows = run_end - ids.len();
                ids.extend(packed_ids.by_ref().take(rows));
                next_packed_run = value.checked_sub_unsigned(count)?;
            } else if value < 0 {
                return None;
            } else {
                ids.resize(run_end, value);
            }
            // The packed rows can end before the run does.
            if ids.len() < run_end {
                return None;
            }
        }

        (ids.len() == end).then_some(())
    }

    fn packed_ids<'a>(&self, packed: &'a [Word]) -> impl Iterator<Item = i32> + 'a {
        let Self {
            bits_per_row,
            first_id,
            ..
        } = *self;
        let mask = (1_u64 << bits_per_row) - 1;
        packed.iter().flat_map(move |bytes| {
            let word = u64::from_le_bytes(*bytes);
            // A row never lies across two words.
            (0..=WORD_BITS - bits_per_row)
                .step_by(usize_from_u32(bits_per_row))
                .map(move |shift| {
                    let (_, low) = u32_halves((word >> shift) & mask);
                    first_id.wrapping_add_unsigned(low)
                })
        })
    }
}
