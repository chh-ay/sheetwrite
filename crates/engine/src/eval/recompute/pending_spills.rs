//! Finds which unsettled spill could fill a cell that a formula reads.

use crate::eval::FormulaCell;
use crate::formula_slots::FormulaId;
use crate::sorting::sort_cell_formulas_column_major;
use crate::types::{AbsCellKey, CellRange};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpillNode {
    pub(super) id: FormulaId,
    pub(super) anchor: AbsCellKey,
    /// OFFSET or INDIRECT decide its reads while it runs.
    pub(super) reads_at_runtime: bool,
}

impl SpillNode {
    pub(super) const fn formula(self) -> FormulaCell {
        FormulaCell {
            id: self.id,
            cell: self.anchor,
        }
    }
}

/// No sheet has this row.
const TAKEN: u32 = u32::MAX;

/// The first anchor row below each node of a heap-shaped tree: the children of
/// `i` are `2i` and `2i + 1`, and its second half holds the leaves.
#[derive(Default)]
struct FirstRows(Vec<u32>);

impl FirstRows {
    const fn leaf_count(&self) -> usize {
        self.0.len().div_euclid(2)
    }

    fn set(&mut self, leaf: usize, row: u32) {
        let mut slot = self.leaf_count() + leaf;
        self.0[slot] = row;
        while slot > 1 {
            slot = slot.div_euclid(2);
            self.0[slot] = self.0[2 * slot].min(self.0[2 * slot + 1]);
        }
    }

    fn leaf(&self, leaf: usize) -> u32 {
        self.0[self.leaf_count() + leaf]
    }

    /// The first leaf below `slot` whose row is at most `row`.
    fn leaf_below(&self, mut slot: usize, row: u32) -> usize {
        while slot < self.leaf_count() {
            slot *= 2;
            slot += usize::from(self.0[slot] > row);
        }
        slot - self.leaf_count()
    }

    /// The leaf with the first row of all.
    fn first(&self) -> Option<usize> {
        let row = *self.0.get(1)?;
        (row != TAKEN).then(|| self.leaf_below(1, row))
    }

    /// The first leaf in `first..end` whose row is at most `row`.
    fn first_in(&self, first: usize, end: usize, row: u32) -> Option<usize> {
        let mut low = self.leaf_count() + first;
        let mut high = self.leaf_count() + end;
        while low < high {
            let is_low_edge = !low.is_multiple_of(2);
            if is_low_edge && self.0[low] <= row {
                return Some(self.leaf_below(low, row));
            }
            low += usize::from(is_low_edge);
            let is_high_edge = !high.is_multiple_of(2);
            high -= usize::from(is_high_edge);
            if is_high_edge && self.0[high] <= row {
                return Some(self.leaf_below(high, row));
            }
            low = low.div_euclid(2);
            high = high.div_euclid(2);
        }
        None
    }
}

/// The spills a formula may have to wait for: a spill can cover any cell below
/// and to the right of its anchor until it has run.
///
/// Every answer leaves the trees, so `r` readers and `s` spills cost
/// O((r + s) log s).
#[derive(Default)]
pub(super) struct PendingSpills {
    /// By sheet, column and row.
    nodes: Vec<(AbsCellKey, FormulaId)>,
    all: FirstRows,
    /// Without those that read at runtime.
    known: FirstRows,
}

impl PendingSpills {
    pub(super) fn offer(&mut self, added: Vec<SpillNode>) {
        if added
            .iter()
            .any(|node| self.position(node.anchor).is_none())
        {
            self.make_room(&added);
        }
        for node in added {
            let Some(position) = self.position(node.anchor) else {
                continue;
            };
            let row = node.anchor.row;
            self.all.set(position, row);
            self.known
                .set(position, if node.reads_at_runtime { TAKEN } else { row });
        }
    }

    fn make_room(&mut self, added: &[SpillNode]) {
        let before = std::mem::take(self);
        self.nodes.extend_from_slice(&before.nodes);
        self.nodes
            .extend(added.iter().map(|node| (node.anchor, node.id)));
        sort_cell_formulas_column_major(&mut self.nodes);
        self.nodes.dedup();
        let slots = 2 * self.nodes.len().next_power_of_two();
        self.all.0.resize(slots, TAKEN);
        self.known.0.resize(slots, TAKEN);
        for (leaf, &(anchor, _)) in before.nodes.iter().enumerate() {
            if let Some(position) = self.position(anchor) {
                self.all.set(position, before.all.leaf(leaf));
                self.known.set(position, before.known.leaf(leaf));
            }
        }
    }

    fn position(&self, anchor: AbsCellKey) -> Option<usize> {
        self.nodes
            .binary_search_by_key(&(anchor.sheet, anchor.column, anchor.row), |(node, _)| {
                (node.sheet, node.column, node.row)
            })
            .ok()
    }

    /// Stops offering the spill: the walk runs it now, or puts it off.
    pub(super) fn take(&mut self, node: SpillNode) {
        if let Some(position) = self.position(node.anchor) {
            self.all.set(position, TAKEN);
            self.known.set(position, TAKEN);
        }
    }

    fn node(&self, position: usize) -> Option<SpillNode> {
        let &(anchor, id) = self.nodes.get(position)?;
        Some(SpillNode {
            id,
            anchor,
            reads_at_runtime: self.known.leaf(position) == TAKEN,
        })
    }

    /// The first by row, then sheet and column.
    pub(super) fn first(&self) -> Option<SpillNode> {
        self.node(self.all.first()?)
    }

    pub(super) fn first_known(&self) -> Option<SpillNode> {
        self.node(self.known.first()?)
    }

    /// A spill whose anchor lies above and to the left of the last cell of
    /// `range`, or on it.
    pub(super) fn reaching(&self, range: CellRange) -> Option<SpillNode> {
        let first = self
            .nodes
            .partition_point(|(anchor, _)| anchor.sheet < range.sheet);
        let end = self.nodes.partition_point(|(anchor, _)| {
            (anchor.sheet, anchor.column) <= (range.sheet, range.col_end)
        });
        self.node(self.all.first_in(first, end, range.row_end)?)
    }
}
