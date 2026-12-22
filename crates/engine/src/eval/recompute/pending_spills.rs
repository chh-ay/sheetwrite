//! The spills a pass still has to settle, and the index that answers which of
//! them could fill a cell a formula reads.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::formula_slots::{FormulaBits, FormulaId};
use crate::sheet_handle::SheetHandle;
use crate::sorting::{key96, sort_by_key96};
use crate::types::{AbsCellKey, CellRange};

/// A spilling formula as the pass orders it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpillNode {
    pub(super) id: FormulaId,
    pub(super) anchor: AbsCellKey,
    /// Whether OFFSET or INDIRECT decide its reads while it runs.
    pub(super) reads_at_runtime: bool,
}

/// Row-major order across the workbook, the order Excel calculates a sheet in.
type RowOrder = (u32, u32, u32, FormulaId);

const fn row_order(node: SpillNode) -> RowOrder {
    let AbsCellKey { sheet, row, column } = node.anchor;
    (sheet.raw(), row, column, node.id)
}

fn column_order(anchor: AbsCellKey) -> u128 {
    key96(anchor.sheet.raw(), anchor.column, anchor.row)
}

/// The spills of one pass that have no settled result yet. A spill is
/// offered to formulas that wait until the walk takes it. A spill can cover
/// any cell below and to the right of its anchor, because its size is known
/// only once it has run.
///
/// The offered spills sit in the leaves of a tree, by sheet and column. Each
/// node keeps the first anchor row below it, so finding one spill that could
/// fill a range costs O(log spills). Every answer leaves the tree, so a pass
/// with `r` readers and `s` spills costs O((r + s) log s).
#[derive(Default)]
pub(super) struct PendingSpills {
    unsettled: FormulaBits,
    /// Sorted by [`column_order`].
    nodes: Vec<SpillNode>,
    /// A heap-shaped tree: the children of `i` are `2i` and `2i + 1`, and leaf
    /// `leaf_count + k` is `nodes[k]`, [`TAKEN`] once the walk took it.
    first_rows: Vec<u32>,
    leaf_count: usize,
    by_row: BinaryHeap<Reverse<RowOrder>>,
    /// The offered spills whose reads the formula alone tells.
    known_by_row: BinaryHeap<Reverse<RowOrder>>,
}

/// No sheet has this row.
const TAKEN: u32 = u32::MAX;

impl PendingSpills {
    /// Adds `added` to the spills that have no settled result. A spill that
    /// is here already is offered again.
    pub(super) fn offer(&mut self, added: impl IntoIterator<Item = SpillNode>) {
        let mut inserted = Vec::new();
        for node in added {
            self.unsettled.insert(node.id);
            self.by_row.push(Reverse(row_order(node)));
            if !node.reads_at_runtime {
                self.known_by_row.push(Reverse(row_order(node)));
            }
            match self.position(node.anchor) {
                Some(position) => self.set_first_row(position, node.anchor.row),
                None => inserted.push(node),
            }
        }
        if !inserted.is_empty() {
            self.rebuild(inserted);
        }
    }

    /// Keeps the offered spills, adds `inserted` and builds the tree again.
    fn rebuild(&mut self, inserted: Vec<SpillNode>) {
        let mut nodes = std::mem::take(&mut self.nodes);
        let mut position = 0;
        nodes.retain(|_| {
            let is_offered = self.first_rows.get(self.leaf_count + position) != Some(&TAKEN);
            position += 1;
            is_offered
        });
        nodes.extend(inserted);
        sort_by_key96(&mut nodes, |node| column_order(node.anchor));
        nodes.dedup_by_key(|node| node.id);

        self.leaf_count = nodes.len().next_power_of_two();
        self.first_rows.clear();
        self.first_rows.resize(self.leaf_count * 2, TAKEN);
        for (leaf, node) in self.first_rows.iter_mut().skip(self.leaf_count).zip(&nodes) {
            *leaf = node.anchor.row;
        }
        for parent in (1..self.leaf_count).rev() {
            self.first_rows[parent] = self.first_below(parent);
        }
        self.nodes = nodes;
    }

    fn first_below(&self, parent: usize) -> u32 {
        self.first_rows[2 * parent].min(self.first_rows[2 * parent + 1])
    }

    fn position(&self, anchor: AbsCellKey) -> Option<usize> {
        self.nodes
            .binary_search_by_key(&column_order(anchor), |node| column_order(node.anchor))
            .ok()
    }

    fn set_first_row(&mut self, position: usize, row: u32) {
        let mut slot = self.leaf_count + position;
        self.first_rows[slot] = row;
        while slot > 1 {
            slot = slot.div_euclid(2);
            self.first_rows[slot] = self.first_below(slot);
        }
    }

    /// Whether only one spill has no settled result.
    pub(super) const fn has_one(&self) -> bool {
        self.unsettled.count() == 1
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.unsettled.ids()
    }

    /// Whether `id` is a spill without a settled result, offered or taken.
    pub(super) fn contains(&self, id: FormulaId) -> bool {
        self.unsettled.contains(id)
    }

    /// Stops offering the spill: the walk runs it now, or puts it off.
    pub(super) fn take(&mut self, node: SpillNode) {
        if let Some(position) = self.position(node.anchor) {
            self.set_first_row(position, TAKEN);
        }
    }

    /// Records that the taken spill `id` has its result.
    pub(super) fn settle(&mut self, id: FormulaId) {
        self.unsettled.remove(id);
    }

    fn node_at(&self, anchor: AbsCellKey) -> Option<SpillNode> {
        let position = self.position(anchor)?;
        let is_offered = self.first_rows.get(self.leaf_count + position) != Some(&TAKEN);
        self.nodes.get(position).copied().filter(|_| is_offered)
    }

    /// The first offered spill in row order.
    pub(super) fn first(&mut self) -> Option<SpillNode> {
        while let Some(&Reverse(order)) = self.by_row.peek() {
            if let Some(node) = self.offered(order) {
                return Some(node);
            }
            self.by_row.pop();
        }
        None
    }

    /// The first offered spill in row order whose reads are known.
    pub(super) fn first_known(&mut self) -> Option<SpillNode> {
        while let Some(&Reverse(order)) = self.known_by_row.peek() {
            if let Some(node) = self.offered(order) {
                return Some(node);
            }
            self.known_by_row.pop();
        }
        None
    }

    fn offered(&self, (sheet, row, column, id): RowOrder) -> Option<SpillNode> {
        let anchor = AbsCellKey::new(SheetHandle::from_raw(sheet), row, column);
        self.node_at(anchor).filter(|node| node.id == id)
    }

    /// An offered spill whose anchor lies above and to the left of the last
    /// cell of `range`, or on it, so its cells could reach the range.
    pub(super) fn reaching(&self, range: CellRange) -> Option<SpillNode> {
        let first = self
            .nodes
            .partition_point(|node| node.anchor.sheet < range.sheet);
        let end = self.nodes.partition_point(|node| {
            (node.anchor.sheet, node.anchor.column) <= (range.sheet, range.col_end)
        });
        let position = self.first_at_or_above(first, end, range.row_end)?;
        self.nodes.get(position).copied()
    }

    /// The position of an offered spill in `first..end` whose anchor row is at
    /// most `row`: the bottom-up walk over the tree nodes that cover the span,
    /// then down to a leaf.
    fn first_at_or_above(&self, first: usize, end: usize, row: u32) -> Option<usize> {
        if first >= end {
            return None;
        }
        let mut low = self.leaf_count + first;
        let mut high = self.leaf_count + end;
        while low < high {
            if low % 2 != 0 {
                if self.first_rows[low] <= row {
                    return Some(self.leaf_below(low, row));
                }
                low += 1;
            }
            if high % 2 != 0 {
                high -= 1;
                if self.first_rows[high] <= row {
                    return Some(self.leaf_below(high, row));
                }
            }
            low = low.div_euclid(2);
            high = high.div_euclid(2);
        }
        None
    }

    fn leaf_below(&self, node: usize, row: u32) -> usize {
        let mut slot = node;
        while slot < self.leaf_count {
            let left = 2 * slot;
            slot = if self.first_rows[left] <= row {
                left
            } else {
                left + 1
            };
        }
        slot - self.leaf_count
    }
}
