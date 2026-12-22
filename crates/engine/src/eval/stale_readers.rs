//! Which formulas read a spill output that changed after they were evaluated.

use std::ops::Range;

use rustc_hash::FxHashMap;

use super::cells_bounds;
use super::reference::RuntimeReads;
use crate::sheet_handle::SheetHandle;
use crate::sorting::{key96, sort_by_key96};
use crate::types::{AbsCellKey, CellRange};

/// Cells that one step of a recalculation changed because of a spill.
pub(super) struct SpillChange {
    pub(super) sheet: SheetHandle,
    pub(super) sequence: usize,
    pub(super) cells: Vec<(u32, u32)>,
    /// How many leading `cells` are spill output. The rest is the anchor,
    /// which a reader evaluates on demand, so runtime readers ignore it.
    pub(super) output_cells: usize,
}

/// A formula that may have read a spill output changed after it was
/// evaluated.
pub(super) struct StaleReader {
    pub(super) reader: AbsCellKey,
    /// The sequence of the latest such change.
    pub(super) changed_at: usize,
    /// Only merged runtime reads cover the change, so the reader may not
    /// have read it.
    pub(super) approximate: bool,
}

/// The spill outputs changed in one round, sorted by sheet and first row,
/// with a max tree over their last rows. A read visits only outputs whose
/// row band meets its own, so checking n readers against m changes costs
/// about (n + k) log m for k row-overlapping pairs instead of n * m.
pub(super) struct ChangedOutputs {
    outputs: Vec<(CellRange, usize)>,
    /// Node `i` holds the largest last row below it; its children are `2i`
    /// and `2i + 1`, and leaf `leaves + k` is output `k`.
    last_rows: Vec<u32>,
    leaves: usize,
}

impl ChangedOutputs {
    pub(super) fn new(changes: &[SpillChange]) -> Self {
        let mut outputs: Vec<(CellRange, usize)> = changes
            .iter()
            .filter_map(|change| {
                let bounds = cells_bounds(change.sheet, &change.cells[..change.output_cells])?;
                Some((bounds, change.sequence))
            })
            .collect();
        sort_by_key96(&mut outputs, |(bounds, _)| {
            key96(0, bounds.sheet.raw(), bounds.row_start)
        });

        let leaves = outputs.len().next_power_of_two();
        let mut last_rows = vec![0; leaves * 2];
        for (index, (bounds, _)) in outputs.iter().enumerate() {
            last_rows[leaves + index] = bounds.row_end;
        }
        for node in (1..leaves).rev() {
            last_rows[node] = last_rows[2 * node].max(last_rows[2 * node + 1]);
        }

        Self {
            outputs,
            last_rows,
            leaves,
        }
    }

    /// The latest change among the outputs that meet `read`.
    fn latest_meeting(&self, read: CellRange) -> Option<usize> {
        // Outputs of the read's sheet that start at or above its last row;
        // the tree then skips those that end above its first row.
        let first = self
            .outputs
            .partition_point(|(bounds, _)| bounds.sheet < read.sheet);
        let end = self.outputs.partition_point(|(bounds, _)| {
            (bounds.sheet, bounds.row_start) <= (read.sheet, read.row_end)
        });

        if first < end {
            self.visit(1, 0..self.leaves, first..end, read)
        } else {
            None
        }
    }

    /// The latest change among the outputs at `outputs` that meet `read`,
    /// within the subtree of `node`, which covers the leaves at `leaves`.
    fn visit(
        &self,
        node: usize,
        leaves: Range<usize>,
        outputs: Range<usize>,
        read: CellRange,
    ) -> Option<usize> {
        if leaves.end <= outputs.start
            || outputs.end <= leaves.start
            || self.last_rows[node] < read.row_start
        {
            return None;
        }

        if leaves.len() == 1 {
            let (bounds, sequence) = self.outputs[leaves.start];
            return ranges_intersect(read, bounds).then_some(sequence);
        }

        let middle = leaves.start + leaves.len().div_euclid(2);
        let left = self.visit(2 * node, leaves.start..middle, outputs.clone(), read);
        let right = self.visit(2 * node + 1, middle..leaves.end, outputs, read);
        left.max(right)
    }
}

/// Runtime readers whose recorded reads meet a spill output changed in this
/// round, each with the latest such change.
pub(super) fn stale_runtime_readers(
    readers: &FxHashMap<AbsCellKey, RuntimeReads>,
    outputs: &ChangedOutputs,
) -> Vec<StaleReader> {
    readers
        .iter()
        .filter_map(|(&reader, reads)| {
            reads
                .ranges
                .iter()
                .filter_map(|&read| outputs.latest_meeting(read))
                .max()
                .map(|changed_at| StaleReader {
                    reader,
                    changed_at,
                    approximate: reads.merged,
                })
        })
        .collect()
}

const fn ranges_intersect(left: CellRange, right: CellRange) -> bool {
    left.sheet.raw() == right.sheet.raw()
        && spans_overlap(left.row_start, left.row_end, right.row_start, right.row_end)
        && spans_overlap(left.col_start, left.col_end, right.col_start, right.col_end)
}

/// Whether the inclusive spans `first_start..=first_end` and
/// `second_start..=second_end` share a value.
const fn spans_overlap(
    first_start: u32,
    first_end: u32,
    second_start: u32,
    second_end: u32,
) -> bool {
    first_start <= second_end && second_start <= first_end
}
