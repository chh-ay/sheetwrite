//! History-only cell diff kernel. It has no formula engine: the document
//! engine rebuilds both versions and exports bounded windows of their cells as
//! packed bytes; this kernel aligns rows and columns through the structural
//! operations of the log, compares the cells and writes one bounded page of
//! changes into typed arrays.

mod axis;
mod compare;
#[cfg(test)]
mod test_blocks;
mod touch;

use axis::{Axis, AxisOp, NONE};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_document::{BlockSize, CellBlock, CellOffset};
use touch::{Touch, Touches};
use wasm_bindgen::prelude::*;

/// Rows, columns and writers of one sheet of the later version.
#[derive(Debug)]
struct Sheet {
    rows: Axis,
    columns: Axis,
    touches: Touches,
}

/// One page of changes as parallel columns. Each `compare` call fills in the
/// authors of the changes it adds; reading hands each column over to
/// JavaScript.
#[derive(Debug, Default)]
struct Page {
    len: usize,
    sheet: Vec<u32>,
    row: Vec<u32>,
    column: Vec<u32>,
    before_row: Vec<u32>,
    before_col: Vec<u32>,
    flags: Vec<u8>,
    author: Vec<u32>,
    /// A getter has run: columns may have been handed over, so the next
    /// `compare` starts a new page.
    read: bool,
}

impl Page {
    const fn len(&self) -> usize {
        self.len
    }

    fn clear(&mut self) {
        self.len = 0;
        self.sheet.clear();
        self.row.clear();
        self.column.clear();
        self.before_row.clear();
        self.before_col.clear();
        self.flags.clear();
        self.author.clear();
        self.read = false;
    }
}

/// Diff state for one comparison. JavaScript creates one per request and
/// frees it when the request ends.
#[wasm_bindgen]
#[derive(Debug)]
pub struct DiffKernel {
    sheets: Vec<Option<Sheet>>,
    before_styles: Vec<u32>,
    after_styles: Vec<u32>,
    before: Option<CellBlock>,
    after: Option<CellBlock>,
    page: Page,
    limit: usize,
}

#[wasm_bindgen]
impl DiffKernel {
    /// A kernel whose pages hold at most `limit` changes.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(limit: u32) -> Self {
        Self {
            sheets: Vec::new(),
            before_styles: Vec::new(),
            after_styles: Vec::new(),
            before: None,
            after: None,
            page: Page::default(),
            limit: usize_from_u32(limit.max(1)),
        }
    }

    /// Track a sheet with `rows` by `columns` cells. A sheet of the earlier
    /// version starts with every line at its earlier position; a sheet added
    /// later has no earlier lines. Returns the sheet's slot.
    #[wasm_bindgen(js_name = addSheet)]
    pub fn add_sheet(&mut self, rows: u32, columns: u32, earlier: bool) -> u32 {
        let (row_axis, col_axis) = if earlier {
            (Axis::identity(rows), Axis::identity(columns))
        } else {
            (Axis::inserted(rows), Axis::inserted(columns))
        };

        self.sheets.push(Some(Sheet {
            rows: row_axis,
            columns: col_axis,
            touches: Touches::default(),
        }));

        u32_from_usize(self.sheets.len() - 1)
    }

    /// Stop tracking a removed sheet.
    #[wasm_bindgen(js_name = removeSheet)]
    pub fn remove_sheet(&mut self, slot: u32) {
        if let Some(sheet) = self.sheets.get_mut(usize_from_u32(slot)) {
            *sheet = None;
        }
    }

    /// Rows `at..at + count` were inserted.
    #[wasm_bindgen(js_name = insertRows)]
    pub fn insert_rows(&mut self, slot: u32, at: u32, count: u32) {
        self.rows(slot, AxisOp::Insert { at, count });
    }

    /// Rows `at..at + count` were removed.
    #[wasm_bindgen(js_name = removeRows)]
    pub fn remove_rows(&mut self, slot: u32, at: u32, count: u32) {
        self.rows(slot, AxisOp::Remove { at, count });
    }

    /// Rows `from..from + count` moved to start at row `to`.
    #[wasm_bindgen(js_name = moveRows)]
    pub fn move_rows(&mut self, slot: u32, from: u32, count: u32, to: u32) {
        self.rows(slot, AxisOp::Move { from, count, to });
    }

    /// Columns `at..at + count` were inserted.
    #[wasm_bindgen(js_name = insertCols)]
    pub fn insert_cols(&mut self, slot: u32, at: u32, count: u32) {
        self.columns(slot, AxisOp::Insert { at, count });
    }

    /// Columns `at..at + count` were removed.
    #[wasm_bindgen(js_name = removeCols)]
    pub fn remove_cols(&mut self, slot: u32, at: u32, count: u32) {
        self.columns(slot, AxisOp::Remove { at, count });
    }

    /// Columns `from..from + count` moved to start at column `to`.
    #[wasm_bindgen(js_name = moveCols)]
    pub fn move_cols(&mut self, slot: u32, from: u32, count: u32, to: u32) {
        self.columns(slot, AxisOp::Move { from, count, to });
    }

    /// Record that `author` wrote rows `r0..=r1` and columns `c0..=c1`.
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = touch)]
    pub fn touch(&mut self, slot: u32, r0: u32, c0: u32, r1: u32, c1: u32, author: u32) {
        if let Some(Some(sheet)) = self.sheets.get_mut(usize_from_u32(slot)) {
            sheet.touches.add(Touch {
                r0,
                c0,
                r1,
                c1,
                author,
            });
        }
    }

    /// Content IDs for the style IDs of each version's store.
    #[wasm_bindgen(js_name = setStyles)]
    pub fn set_styles(&mut self, before: &[u32], after: &[u32]) {
        self.before_styles.clear();
        self.before_styles.extend_from_slice(before);
        self.after_styles.clear();
        self.after_styles.extend_from_slice(after);
    }

    /// `[start, length, earlier start]` per row segment; the earlier start is
    /// `0xFFFFFFFF` for inserted rows.
    #[wasm_bindgen(js_name = rowSegments)]
    #[must_use]
    pub fn row_segments(&self, slot: u32) -> Vec<u32> {
        self.segments(slot, true)
    }

    /// `[start, length, earlier start]` per column segment.
    #[wasm_bindgen(js_name = colSegments)]
    #[must_use]
    pub fn col_segments(&self, slot: u32) -> Vec<u32> {
        self.segments(slot, false)
    }

    /// Decode one window of the later version, from `RangeSnapshot.exportMemoryState`.
    /// Returns `false` for other bytes.
    #[wasm_bindgen(js_name = loadAfter)]
    pub fn load_after(&mut self, bytes: &[u8]) -> bool {
        self.after = window(bytes);

        self.after.is_some()
    }

    /// Decode the earlier cells of the next piece, as [`Self::load_after`].
    #[wasm_bindgen(js_name = loadBefore)]
    pub fn load_before(&mut self, bytes: &[u8]) -> bool {
        self.before = window(bytes);

        self.before.is_some()
    }

    /// Compare a `rows` by `columns` piece of the loaded later window, at
    /// `(piece_row, piece_col)` inside it, with the loaded earlier cells (or
    /// with nothing when `earlier` is false). Cells are taken row by row from
    /// ordinal `from`. `row0`, `col0` and `before_row0`, `before_col0` are
    /// the sheet coordinates of the piece in each version. Returns the ordinal
    /// of the next cell to compare: `rows * columns` when the piece is done, less
    /// when the page filled up first. A piece that does not lie inside the
    /// loaded windows is skipped and reported done, as for an unknown slot.
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the piece as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = compare)]
    pub fn compare(
        &mut self,
        slot: u32,
        earlier: bool,
        piece_row: u32,
        piece_col: u32,
        rows: u32,
        columns: u32,
        row0: u32,
        col0: u32,
        before_row0: u32,
        before_col0: u32,
        from: u32,
    ) -> u32 {
        let total = rows.saturating_mul(columns);
        let Some(Some(sheet)) = self.sheets.get(usize_from_u32(slot)) else {
            return total;
        };
        let size = (rows, columns);
        let Some(after_window) = holding(self.after.as_ref(), (piece_row, piece_col), size) else {
            return total;
        };
        let before_window = if earlier {
            let Some(held) = holding(self.before.as_ref(), (0, 0), size) else {
                return total;
            };
            Some(held)
        } else {
            None
        };

        if self.page.read {
            self.page.clear();
        }

        let mut ordinal = from;
        let run_start = self.page.len();

        while ordinal < total && self.page.len() < self.limit {
            let row = ordinal.div_euclid(columns);
            let column = ordinal % columns;
            let place = CellOffset {
                row: piece_row + row,
                column: piece_col + column,
            };
            // Both windows hold the piece, checked above.
            let Some(after) = cell_at(after_window, place, &self.after_styles) else {
                return total;
            };
            let before = before_window
                .and_then(|cells| cell_at(cells, CellOffset { row, column }, &self.before_styles));
            let flags = compare::flags(before, after);
            ordinal += 1;
            if flags == 0 {
                continue;
            }
            self.page.len += 1;
            self.page.sheet.push(slot);
            self.page.row.push(row0 + row);
            self.page.column.push(col0 + column);
            self.page
                .before_row
                .push(if earlier { before_row0 + row } else { NONE });
            self.page
                .before_col
                .push(if earlier { before_col0 + column } else { NONE });
            self.page.flags.push(flags);
            self.page.author.push(NONE);
        }

        // One sweep over the write log for this call's changes, which are
        // in row order, instead of one per change.
        let page = &mut self.page;
        sheet.touches.last_authors(
            &page.row[run_start..],
            &page.column[run_start..],
            &mut page.author[run_start..],
        );
        ordinal
    }

    /// The sheet slot of each change. This and the other page getters hand
    /// their column over: a second read is empty, and the next `compare`
    /// starts a new page.
    #[wasm_bindgen(js_name = pageSheets)]
    #[must_use]
    pub fn page_sheets(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.sheet)
    }

    /// The later row of each change.
    #[wasm_bindgen(js_name = pageRows)]
    #[must_use]
    pub fn page_rows(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.row)
    }

    /// The later column of each change.
    #[wasm_bindgen(js_name = pageCols)]
    #[must_use]
    pub fn page_cols(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.column)
    }

    /// The earlier row of each change; `0xFFFFFFFF` for a new row.
    #[wasm_bindgen(js_name = pageBeforeRows)]
    #[must_use]
    pub fn page_before_rows(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.before_row)
    }

    /// The earlier column of each change; `0xFFFFFFFF` for a new column.
    #[wasm_bindgen(js_name = pageBeforeCols)]
    #[must_use]
    pub fn page_before_cols(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.before_col)
    }

    /// What changed in each cell, as `VALUE`, `FORMULA`, `STYLE`, `ADDED` and `REMOVED` bits.
    #[wasm_bindgen(js_name = pageFlags)]
    #[must_use]
    pub fn page_flags(&mut self) -> Vec<u8> {
        self.page.read = true;
        std::mem::take(&mut self.page.flags)
    }

    /// The last writer of each changed cell; `0xFFFFFFFF` when no logged write reaches it.
    #[wasm_bindgen(js_name = pageAuthors)]
    #[must_use]
    pub fn page_authors(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.author)
    }

    /// Everyone who wrote a cell of the later version, in the order of their first write.
    #[wasm_bindgen(js_name = cellAuthors)]
    #[must_use]
    pub fn cell_authors(&self, slot: u32, row: u32, column: u32) -> Vec<u32> {
        let mut authors = Vec::new();
        if let Some(Some(sheet)) = self.sheets.get(usize_from_u32(slot)) {
            sheet.touches.authors(row, column, &mut authors);
        }

        authors
    }
}

impl DiffKernel {
    /// Apply `op` to the rows of the sheet in `slot`, and to its writers'
    /// rectangles only when the rows took it: an ignored operation moves no cells.
    fn rows(&mut self, slot: u32, op: AxisOp) {
        if let Some(Some(sheet)) = self.sheets.get_mut(usize_from_u32(slot)) {
            if sheet.rows.apply(op) {
                sheet.touches.apply_rows(op);
            }
        }
    }

    fn columns(&mut self, slot: u32, op: AxisOp) {
        if let Some(Some(sheet)) = self.sheets.get_mut(usize_from_u32(slot)) {
            if sheet.columns.apply(op) {
                sheet.touches.apply_cols(op);
            }
        }
    }

    fn segments(&self, slot: u32, rows: bool) -> Vec<u32> {
        let Some(Some(sheet)) = self.sheets.get(usize_from_u32(slot)) else {
            return Vec::new();
        };

        let axis = if rows { &sheet.rows } else { &sheet.columns };

        axis.segments()
            .iter()
            .flat_map(|segment| [segment.start, segment.len, segment.origin])
            .collect()
    }
}

/// The cells of the sheet that the store handed out, with their styles.
fn window(bytes: &[u8]) -> Option<CellBlock> {
    let block = CellBlock::from_bytes(bytes, BlockSize::CELLS_MAX).ok()?;

    (block.content().is_some() && block.styles().is_some()).then_some(block)
}

/// The window, when `size` rows and columns from `first` lie inside it.
fn holding(window: Option<&CellBlock>, first: (u32, u32), size: (u32, u32)) -> Option<&CellBlock> {
    let block = window?;
    let inside = |start: u32, count: u32, length: u32| {
        start.checked_add(count).is_some_and(|end| end <= length)
    };
    let held = block.size();

    (inside(first.0, size.0, held.rows.get()) && inside(first.1, size.1, held.columns.get()))
        .then_some(block)
}

fn cell_at<'a>(
    window: &'a CellBlock,
    place: CellOffset,
    styles: &[u32],
) -> Option<compare::Cell<'a>> {
    Some(compare::Cell {
        source: window.content()?.cell(place)?,
        style: compare::style(styles, window.styles()?.style(place)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_blocks::{block, Input as Cell};

    /// The later and the earlier window's bytes.
    type Versions = (Vec<u8>, Vec<u8>);

    /// A later window of `rows` × `columns` numbers where every `stride`-th cell,
    /// row by row, differs from the earlier one.
    fn changed_every(rows: u32, columns: u32, stride: u32) -> Versions {
        let count = rows * columns;
        // `block` takes cells row by row, so a cell's index is its ordinal.
        let cell_at = |ordinal: u32, changed: bool| {
            Cell::Number(
                f64::from(ordinal)
                    + if changed && ordinal.is_multiple_of(stride) {
                        0.5
                    } else {
                        0.0
                    },
            )
        };
        let after: Vec<Cell> = (0..count).map(|index| cell_at(index, true)).collect();
        let before: Vec<Cell> = (0..count).map(|index| cell_at(index, false)).collect();
        (
            block(rows, columns, &after).to_bytes(),
            block(rows, columns, &before).to_bytes(),
        )
    }

    #[test]
    fn authors_match_a_lookup_per_cell() {
        let (rows, columns) = (40, 5);
        let (after, before) = changed_every(rows, columns, 3);
        let mut kernel = DiffKernel::new(1_000);
        let sheet = kernel.add_sheet(rows, columns, true);
        // Overlapping rectangles in log order; later ones win.
        for index in 0..60_u32 {
            let (r0, c0) = ((index * 7) % rows, (index * 3) % columns);
            let (r1, c1) = (
                (r0 + index % 4).min(rows - 1),
                (c0 + index % 2).min(columns - 1),
            );
            kernel.touch(sheet, r0, c0, r1, c1, index % 5);
        }
        assert!(kernel.load_after(&after) && kernel.load_before(&before));
        kernel.compare(sheet, true, 0, 0, rows, columns, 0, 0, 0, 0, 0);

        let page_rows = kernel.page_rows();
        let page_cols = kernel.page_cols();
        let authors = kernel.page_authors();
        assert!(!authors.is_empty());
        for ((&row, &column), &author) in page_rows.iter().zip(&page_cols).zip(&authors) {
            let newest = (0..60_u32).rev().find(|&index| {
                let (r0, c0) = ((index * 7) % rows, (index * 3) % columns);
                let (r1, c1) = (
                    (r0 + index % 4).min(rows - 1),
                    (c0 + index % 2).min(columns - 1),
                );
                (r0..=r1).contains(&row) && (c0..=c1).contains(&column)
            });
            assert_eq!(author, newest.map_or(NONE, |index| index % 5));
        }
    }

    #[test]
    fn a_read_page_hands_its_columns_over_and_the_next_compare_starts_anew() {
        let mut kernel = DiffKernel::new(1);
        let sheet = kernel.add_sheet(1, 3, false);
        let after = block(1, 3, &[Cell::Number(1.0), Cell::Empty, Cell::Number(3.0)]).to_bytes();
        assert!(kernel.load_after(&after));

        assert_eq!(
            kernel.compare(sheet, false, 0, 0, 1, 3, 0, 0, NONE, NONE, 0),
            1
        );
        assert_eq!(kernel.page_cols(), vec![0]);
        assert!(kernel.page_cols().is_empty());

        assert_eq!(
            kernel.compare(sheet, false, 0, 0, 1, 3, 0, 0, NONE, NONE, 1),
            3
        );
        assert_eq!(kernel.page_cols(), vec![2]);
        assert_eq!(kernel.page_authors(), vec![NONE]);
    }

    #[test]
    fn an_operation_outside_the_sheet_changes_nothing() {
        let mut kernel = DiffKernel::new(1);
        let sheet = kernel.add_sheet(3, 1, true);
        kernel.touch(sheet, 0, 0, 2, 0, 7);

        kernel.remove_rows(sheet, 2, 2);
        kernel.insert_rows(sheet, 4, 1);
        kernel.move_rows(sheet, 0, 2, 2);
        kernel.move_rows(sheet, 0, 0, 0);
        // A sheet as long as the u32 range has no room for another row.
        let full = kernel.add_sheet(u32::MAX, 1, true);
        kernel.insert_rows(full, 0, 1);

        assert_eq!(kernel.row_segments(sheet), vec![0, 3, 0]);
        assert_eq!(kernel.row_segments(full), vec![0, u32::MAX, 0]);
        assert_eq!(
            (0..3)
                .map(|row| kernel.cell_authors(sheet, row, 0))
                .collect::<Vec<_>>(),
            vec![vec![7]; 3]
        );
    }

    #[test]
    fn a_piece_outside_the_loaded_windows_compares_nothing() {
        let mut kernel = DiffKernel::new(10);
        let sheet = kernel.add_sheet(2, 2, true);
        let cells = vec![Cell::Number(1.0); 4];
        assert!(kernel.load_after(&block(2, 2, &cells).to_bytes()));
        assert!(kernel.load_before(&block(1, 1, &cells[..1]).to_bytes()));

        // (earlier, piece_row, piece_col, rows, cols): past the later window's
        // rows, columns or the u32 range, or larger than the earlier cells.
        for (earlier, piece_row, piece_col, rows, columns) in [
            (false, 0, 0, 3, 1),
            (false, 1, 1, 1, 2),
            (false, u32::MAX, 0, 2, 1),
            (false, 0, 0, u32::MAX, 2),
            (true, 0, 0, 2, 1),
        ] {
            assert_eq!(
                kernel.compare(sheet, earlier, piece_row, piece_col, rows, columns, 0, 0, 0, 0, 0),
                rows.saturating_mul(columns)
            );
        }
        assert!(kernel.page_rows().is_empty());
    }

    #[test]
    fn bytes_that_are_no_window_are_refused_and_compare_nothing() {
        let mut kernel = DiffKernel::new(10);
        let sheet = kernel.add_sheet(1, 1, false);
        let bytes = block(1, 1, &[Cell::Text("north")]).to_bytes();
        assert!(kernel.load_after(&bytes));

        assert!(!kernel.load_after(&bytes[..bytes.len() - 1]));

        assert_eq!(
            kernel.compare(sheet, false, 0, 0, 1, 1, 0, 0, NONE, NONE, 0),
            1
        );
        assert!(kernel.page_rows().is_empty());
    }
}
