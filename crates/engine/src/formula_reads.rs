//! The cells a window must load before its formulas can calculate: the
//! cells their formulas read, the formula cells those reads reach, and the
//! destinations of their spills. Spill admission needs known-empty
//! destinations as well as loaded inputs, so a windowed data source must
//! request both beyond the visible window.

use std::collections::BTreeMap;

use rustc_hash::FxHashSet;

use wasm_bindgen::prelude::*;

use crate::formula_slots::FormulaStore;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{cell_key, CellKey, CellRange};

#[wasm_bindgen]
impl CellStore {
    /// Same-sheet calculation prerequisites for `start_row..end_row` × `columns`,
    /// as flat `row_start, row_end, col_start, col_end` rectangles with
    /// exclusive ends.
    ///
    /// The walk follows each read into the formula cells it reaches, so for
    /// `H = F - G` and `F = D - E` it reports `D`, `E`, `F`, and `G`.
    /// Spill children follow their anchor; attempted spill destinations are also
    /// prerequisites because admission must establish that those cells are empty.
    /// Reads of other sheets are skipped. `max_cells` bounds the walk: a read larger than
    /// the remaining budget is skipped, so one whole-column range cannot make a
    /// window demand the full column. Rectangles are disjoint and ascend by
    /// column, then by row.
    #[wasm_bindgen(js_name = formulaReadBands)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet, row band, columns and cap as plain arguments, without building an object per call"
    )]
    pub fn formula_read_bands(
        &self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        columns: &[u32],
        max_cells: usize,
    ) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        if data.formulas.is_empty() {
            return Vec::new();
        }
        let mut walk = ReadWalk::new(data, &self.formula_slots, handle, max_cells);
        let clamped_end_row = end_row.min(data.cells.row_count());
        for &column in columns {
            let keys =
                (start_row..clamped_end_row).filter_map(|row| cell_key(row, column as usize));
            for key in keys {
                walk.visit(key);
            }
        }
        walk.run();
        walk.into_rectangles()
    }
}

/// A half-open interval of rows, ordered by start then end.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct RowSpan {
    start: u32,
    end: u32,
}

/// One column's merged, disjoint row spans.
struct ColumnRows {
    column: u32,
    rows: Vec<RowSpan>,
}

struct ReadWalk<'a> {
    data: &'a SheetData,
    slots: &'a FormulaStore,
    handle: SheetHandle,
    remaining_cells: usize,
    visited: FxHashSet<CellKey>,
    pending: Vec<CellKey>,
    /// Row spans per column, unsorted until `into_rectangles`.
    rows_by_col: BTreeMap<u32, Vec<RowSpan>>,
}

impl<'a> ReadWalk<'a> {
    fn new(
        data: &'a SheetData,
        slots: &'a FormulaStore,
        handle: SheetHandle,
        max_cells: usize,
    ) -> Self {
        Self {
            data,
            slots,
            handle,
            remaining_cells: max_cells,
            visited: FxHashSet::default(),
            pending: Vec::new(),
            rows_by_col: BTreeMap::new(),
        }
    }

    fn visit(&mut self, key: CellKey) {
        let owner_key = self.data.spill.owner(key).unwrap_or(key);

        if self.data.formulas.contains(owner_key) && self.visited.insert(owner_key) {
            self.pending.push(owner_key);
        }
    }

    fn run(&mut self) {
        while let Some(key) = self.pending.pop() {
            let Some(entry) = self.data.formulas.get(key, self.slots) else {
                continue;
            };

            let handle = self.handle;
            for cell in entry.reads.cells.iter().filter(|cell| cell.sheet == handle) {
                let range =
                    CellRange::new(cell.sheet, cell.row, cell.column, cell.row, cell.column);
                self.read_range(range);
            }

            for &range in entry
                .reads
                .ranges
                .iter()
                .filter(|range| range.sheet == handle)
            {
                self.read_range(range);
            }

            if let Some(range) = self.data.spill.attempt(key) {
                self.read_range(CellRange::new(
                    self.handle,
                    range.anchor.0,
                    range.anchor.1,
                    range.row_end,
                    range.col_end,
                ));
            }
        }
    }

    /// Records an inclusive read range clamped to the sheet, then queues the
    /// formula cells inside it. Skips the range when it exceeds the budget.
    fn read_range(&mut self, range: CellRange) {
        let (Ok(row_count), Ok(col_count)) = (
            u32::try_from(self.data.cells.row_count()),
            u32::try_from(self.data.cells.n_cols()),
        ) else {
            return;
        };

        if row_count == 0 || col_count == 0 {
            return;
        }

        let row_start = range.row_start.min(range.row_end);
        let col_start = range.col_start.min(range.col_end);
        let row_end = range.row_start.max(range.row_end).min(row_count - 1);
        let col_end = range.col_start.max(range.col_end).min(col_count - 1);

        if row_start > row_end || col_start > col_end {
            return;
        }

        let rows = (row_end - row_start + 1) as usize;
        let columns = (col_end - col_start + 1) as usize;
        let Some(cells) = rows.checked_mul(columns) else {
            return;
        };

        if cells > self.remaining_cells {
            return;
        }

        self.remaining_cells -= cells;

        for column in col_start..=col_end {
            self.rows_by_col.entry(column).or_default().push(RowSpan {
                start: row_start,
                end: row_end + 1,
            });

            for row in row_start..=row_end {
                self.visit((row, column));
            }
        }
    }

    /// Merges each column's rows, then joins adjacent columns with equal rows.
    fn into_rectangles(self) -> Vec<u32> {
        let mut merged: Vec<ColumnRows> = Vec::with_capacity(self.rows_by_col.len());

        for (column, mut rows) in self.rows_by_col {
            rows.sort_unstable();
            let mut disjoint: Vec<RowSpan> = Vec::with_capacity(rows.len());

            for span in rows {
                match disjoint.last_mut() {
                    Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
                    _ => disjoint.push(span),
                }
            }

            merged.push(ColumnRows {
                column,
                rows: disjoint,
            });
        }

        let mut out = Vec::new();
        let mut index = 0;

        while index < merged.len() {
            let ColumnRows {
                column: first_col,
                rows,
            } = &merged[index];
            let mut next = index + 1;

            while next < merged.len()
                && merged[next].column == merged[next - 1].column + 1
                && merged[next].rows == *rows
            {
                next += 1;
            }

            let col_end = merged[next - 1].column + 1;

            for span in rows {
                out.extend_from_slice(&[span.start, span.end, *first_col, col_end]);
            }

            index = next;
        }

        out
    }
}
