//! Finds which unsettled spill could fill a cell that a formula reads.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::formula_slots::FormulaId;
use crate::sheet_handle::SheetHandle;
use crate::sorting::{key96, sort_by_key96};
use crate::types::{AbsCellKey, CellRange};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpillNode {
    pub(super) id: FormulaId,
    pub(super) anchor: AbsCellKey,
    /// OFFSET or INDIRECT decide its reads while it runs.
    pub(super) reads_at_runtime: bool,
}

/// Row-major order across the workbook, as Excel calculates.
type RowOrder = (u32, u32, u32, FormulaId);

const fn row_order(node: SpillNode) -> RowOrder {
    let AbsCellKey { sheet, row, column } = node.anchor;
    (sheet.raw(), row, column, node.id)
}

fn column_order(anchor: AbsCellKey) -> u128 {
    key96(anchor.sheet.raw(), anchor.column, anchor.row)
}

/// The spills a formula may have to wait for: a spill can cover any cell below
/// and to the right of its anchor until it has run.
///
/// Each tree node keeps the first anchor row below it. Every answer leaves the
/// tree, so `r` readers and `s` spills cost O((r + s) log s).
#[derive(Default)]
pub(super) struct PendingSpills {
    /// Sorted by [`column_order`].
    nodes: Vec<SpillNode>,
    /// The children of `i` are `2i` and `2i + 1`; leaf `leaf_count + k` is
    /// `nodes[k]`, [`TAKEN`] once the walk took it.
    first_rows: Vec<u32>,
    leaf_count: usize,
    by_row: BinaryHeap<Reverse<RowOrder>>,
    /// Those that do not read at runtime.
    known_by_row: BinaryHeap<Reverse<RowOrder>>,
}

const TAKEN: u32 = u32::MAX;

impl PendingSpills {
    pub(super) fn offer(&mut self, added: impl IntoIterator<Item = SpillNode>) {
        let mut inserted = Vec::new();
        for node in added {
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

    pub(super) fn take(&mut self, node: SpillNode) {
        if let Some(position) = self.position(node.anchor) {
            self.set_first_row(position, TAKEN);
        }
    }

    fn node_at(&self, anchor: AbsCellKey) -> Option<SpillNode> {
        let position = self.position(anchor)?;
        let is_offered = self.first_rows.get(self.leaf_count + position) != Some(&TAKEN);
        self.nodes.get(position).copied().filter(|_| is_offered)
    }

    pub(super) fn first(&mut self) -> Option<SpillNode> {
        while let Some(&Reverse(order)) = self.by_row.peek() {
            if let Some(node) = self.offered(order) {
                return Some(node);
            }
            self.by_row.pop();
        }
        None
    }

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

    /// A spill whose anchor lies above and to the left of the last cell of
    /// `range`, or on it.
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

    /// The first position in `first..end` whose anchor row is at most `row`.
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
