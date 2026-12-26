//! The rows behind each cell that shows a measure.

use super::axis::{Axis, NO_GROUP, ROOT};
use super::cache::PivotCache;
use super::group_pair::GroupPair;
use super::layout::PivotLayout;

/// For one axis depth: the groups there that the layout shows, by dense id, and for each leaf group
/// the dense id of its ancestor there (`NO_GROUP` when hidden or not a leaf).
struct ShownAncestors {
    groups: Vec<u32>,
    leaf_ids: Vec<u32>,
}

impl ShownAncestors {
    fn new(axis: &Axis, depth: u32, shown: impl Fn(u32) -> bool) -> Self {
        let mut ids = vec![NO_GROUP; axis.groups.len()];
        let mut groups = Vec::new();
        for (index, entry) in axis.groups.iter().enumerate() {
            let group = index as u32;
            let live = entry.rows > 0 || group == ROOT;
            if entry.depth == depth && live && shown(group) {
                ids[group as usize] = groups.len() as u32;
                groups.push(group);
            }
        }

        let leaf_ids = axis
            .groups
            .iter()
            .enumerate()
            .map(|(group, entry)| {
                if entry.depth as usize == axis.width && entry.rows > 0 {
                    ids[axis.ancestor(group as u32, depth) as usize]
                } else {
                    NO_GROUP
                }
            })
            .collect();

        Self { groups, leaf_ids }
    }
}

struct CellScratch {
    /// Where each cell's rows start in `order`; `starts[cell + 1]` first holds the cell's row
    /// count.
    starts: Vec<u32>,
    next: Vec<u32>,
    cell_of_row: Vec<u32>,
    order: Vec<u32>,
}

impl CellScratch {
    fn new(cells: usize, rows: usize) -> Self {
        Self {
            starts: vec![0; cells + 1],
            next: Vec::with_capacity(cells + 1),
            cell_of_row: vec![NO_GROUP; rows],
            order: vec![0; rows],
        }
    }
}

pub(crate) struct MeasureCell<'a> {
    pub(crate) offset: usize,
    pub(crate) slot: usize,
    pub(crate) rows: &'a [u32],
    pub(crate) groups: GroupPair,
}

pub(crate) type MeasureVisit<'v> = dyn FnMut(&MeasureCell<'_>) + 'v;

/// The base rows of a pivot grouped by their row and column ancestors at one pair of depths. Two
/// counting passes over the rows find them, without hashing or comparing keys. A measure's
/// `CALCULATE` that removes every axis level below those depths reads them (see `store::measures`).
pub(crate) struct AncestorRows {
    depths: (u32, u32),
    /// The dense id of each row group at `depths.0`, or `NO_GROUP`.
    row_ids: Vec<u32>,
    /// The dense id of each column group at `depths.1`, or `NO_GROUP`.
    col_ids: Vec<u32>,
    /// The runs of row id `r` are `row_runs[r]..row_runs[r + 1]`.
    row_runs: Vec<u32>,
    /// The column id of each run, ascending within one row id.
    run_cols: Vec<u32>,
    /// The start of each run in `order`, then the end of the last.
    run_starts: Vec<u32>,
    /// The base rows are ordered by row id, then column id, then row.
    order: Vec<u32>,
}

impl AncestorRows {
    pub(crate) const fn depths(&self) -> (u32, u32) {
        self.depths
    }

    /// The groups are at least as deep as [`AncestorRows::depths`]. Returns `None` when their
    /// ancestors have no rows.
    pub(crate) fn run(&self, cache: &PivotCache, groups: GroupPair) -> Option<usize> {
        let row = self.row_ids[cache.row_axis.ancestor(groups.row, self.depths.0) as usize];
        let column = self.col_ids[cache.col_axis.ancestor(groups.column, self.depths.1) as usize];
        let first = *self.row_runs.get(row as usize)? as usize;
        let end = *self.row_runs.get(row as usize + 1)? as usize;
        let offset = self.run_cols[first..end].binary_search(&column).ok()?;
        Some(first + offset)
    }

    pub(crate) fn rows(&self, run: usize) -> &[u32] {
        &self.order[self.run_starts[run] as usize..self.run_starts[run + 1] as usize]
    }
}

/// The dense id of each group at one depth with rows (`NO_GROUP` for others), the dense id of each
/// leaf group's ancestor there, and how many ids there are.
type DenseAncestors = (Vec<u32>, Vec<u32>, usize);

fn dense_ancestors(axis: &Axis, depth: u32) -> DenseAncestors {
    let mut ids = vec![NO_GROUP; axis.groups.len()];
    let mut count = 0;
    for (id, group) in ids.iter_mut().zip(&axis.groups) {
        if group.depth == depth && group.rows > 0 {
            *id = count;
            count += 1;
        }
    }
    let leaves = axis
        .groups
        .iter()
        .enumerate()
        .map(|(group, entry)| {
            if entry.depth as usize == axis.width && entry.rows > 0 {
                ids[axis.ancestor(group as u32, depth) as usize]
            } else {
                NO_GROUP
            }
        })
        .collect();
    (ids, leaves, count as usize)
}

/// The sort is stable. Every key is below `keys`; with one key or none the rows are already in
/// order.
fn counting_sort(rows: Vec<u32>, keys: usize, key_of: &[u32]) -> Vec<u32> {
    if keys <= 1 {
        return rows;
    }
    let key = |row: u32| key_of[row as usize];
    let mut starts = vec![0u32; keys + 1];
    for &row in &rows {
        starts[key(row) as usize + 1] += 1;
    }
    for index in 1..starts.len() {
        starts[index] += starts[index - 1];
    }
    let mut sorted = vec![0; rows.len()];
    for &row in &rows {
        let slot = &mut starts[key(row) as usize];
        sorted[*slot as usize] = row;
        *slot += 1;
    }
    sorted
}

impl PivotCache {
    /// Those that the filters keep, ascending.
    pub(crate) fn kept_rows(&self) -> Vec<u32> {
        let leaves = self.row_leaf.iter().zip(&self.col_leaf);
        (0..)
            .zip(leaves)
            .filter(|(_, (&row_leaf, &col_leaf))| row_leaf != NO_GROUP && col_leaf != NO_GROUP)
            .map(|(row, _)| row)
            .collect()
    }

    /// See [`AncestorRows`].
    #[inline(never)]
    pub(crate) fn ancestor_rows(&self, depths: (u32, u32)) -> AncestorRows {
        let (row_ids, row_leaves, row_count) = dense_ancestors(&self.row_axis, depths.0);
        let (col_ids, col_leaves, col_count) = dense_ancestors(&self.col_axis, depths.1);
        // The dense ancestor ids of each grouped base row.
        let mut row_of = vec![NO_GROUP; self.row_leaf.len()];
        let mut col_of = vec![NO_GROUP; self.row_leaf.len()];
        let mut grouped = Vec::with_capacity(self.row_leaf.len());
        for (row, (&row_leaf, &col_leaf)) in self.row_leaf.iter().zip(&self.col_leaf).enumerate() {
            if row_leaf == NO_GROUP || col_leaf == NO_GROUP {
                continue;
            }
            let (row_id, col_id) = (row_leaves[row_leaf as usize], col_leaves[col_leaf as usize]);
            if row_id != NO_GROUP && col_id != NO_GROUP {
                row_of[row] = row_id;
                col_of[row] = col_id;
                grouped.push(row as u32);
            }
        }
        // Column ids go first, then a stable pass by row id, so each pair's rows are one run, in
        // row order.
        let by_col = counting_sort(grouped, col_count, &col_of);
        let order = counting_sort(by_col, row_count, &row_of);

        let mut row_runs = vec![0u32; row_count + 1];
        let mut run_cols = Vec::new();
        let mut run_starts = Vec::new();
        let mut previous = None;
        for (position, &row) in order.iter().enumerate() {
            let pair = (row_of[row as usize], col_of[row as usize]);
            if previous != Some(pair) {
                previous = Some(pair);
                row_runs[pair.0 as usize + 1] += 1;
                run_cols.push(pair.1);
                run_starts.push(position as u32);
            }
        }
        run_starts.push(order.len() as u32);
        for index in 1..row_runs.len() {
            row_runs[index] += row_runs[index - 1];
        }
        AncestorRows {
            depths,
            row_ids,
            col_ids,
            row_runs,
            run_cols,
            run_starts,
            order,
        }
    }

    /// Calls `evaluate` with the base rows of each cell's filter context. For each pair of axis
    /// depths, one counting pass over the rows lists each cell's rows together. Cells without base
    /// rows are visited too: a measure can read other tables.
    #[inline(never)]
    pub(crate) fn visit_measure_cells(
        &self,
        layout: &PivotLayout,
        evaluate: &mut MeasureVisit<'_>,
    ) {
        if layout.placeholder || !self.outputs.iter().any(|value| value.measure.is_some()) {
            return;
        }

        for row_depth in 0..=self.row_axis.width as u32 {
            let rows = ShownAncestors::new(&self.row_axis, row_depth, |group| {
                layout.shows_group(true, group)
            });
            for col_depth in 0..=self.col_axis.width as u32 {
                self.visit_depth_pair(layout, &rows, col_depth, evaluate);
            }
        }
    }

    /// Visits the row groups that `rows` shows with the column groups at `col_depth`.
    fn visit_depth_pair(
        &self,
        layout: &PivotLayout,
        rows: &ShownAncestors,
        col_depth: u32,
        evaluate: &mut MeasureVisit<'_>,
    ) {
        let columns = ShownAncestors::new(&self.col_axis, col_depth, |group| {
            layout.shows_group(false, group)
        });

        // A depth pair without a shown cell has nothing to visit. Otherwise both id lists hold
        // groups the output shows, so the cell index stays under the output cell bound and fits in
        // `u32`.
        let width = columns.groups.len();
        if rows.groups.is_empty() || width == 0 {
            return;
        }

        let mut scratch = CellScratch::new(rows.groups.len() * width, self.row_leaf.len());
        for (row, cell) in scratch.cell_of_row.iter_mut().enumerate() {
            let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
            if row_leaf == NO_GROUP || col_leaf == NO_GROUP {
                continue;
            }
            let (row_id, col_id) = (
                rows.leaf_ids[row_leaf as usize],
                columns.leaf_ids[col_leaf as usize],
            );
            if row_id != NO_GROUP && col_id != NO_GROUP {
                *cell = row_id * width as u32 + col_id;
                scratch.starts[*cell as usize + 1] += 1;
            }
        }

        self.visit_cells(layout, &mut scratch, [rows, &columns], evaluate);
    }

    /// Rows are counted in `starts[cell + 1]` and stay ascending inside a cell. Cell `c` pairs row
    /// group `axes[0].groups[c / width]` with column group `axes[1].groups[c % width]`.
    fn visit_cells(
        &self,
        layout: &PivotLayout,
        scratch: &mut CellScratch,
        axes: [&ShownAncestors; 2],
        evaluate: &mut MeasureVisit<'_>,
    ) {
        let CellScratch {
            starts,
            next,
            cell_of_row,
            order,
        } = scratch;
        for index in 1..starts.len() {
            starts[index] += starts[index - 1];
        }
        next.clone_from(starts);
        for (row, &cell) in cell_of_row.iter().enumerate() {
            if cell != NO_GROUP {
                order[next[cell as usize] as usize] = row as u32;
                next[cell as usize] += 1;
            }
        }

        let width = axes[1].groups.len();
        for cell in 0..starts.len() - 1 {
            let rows = &order[starts[cell] as usize..starts[cell + 1] as usize];
            let groups = GroupPair {
                row: axes[0].groups[cell.div_euclid(width)],
                column: axes[1].groups[cell % width],
            };
            let measures = self.outputs.iter().enumerate();
            let shown = measures
                .filter(|(_, value)| value.measure.is_some())
                .filter_map(|(slot, _)| Some((slot, layout.value_offset(groups, slot)?)));
            for (slot, offset) in shown {
                evaluate(&MeasureCell {
                    offset,
                    slot,
                    rows,
                    groups,
                });
            }
        }
    }
}
