//! The JavaScript exports of the version comparison, in a module of its own: a page loads
//! it only to compare versions.
#![cfg(target_arch = "wasm32")]

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row};
use sheetwrite_document::cells::{BlockSize, CellBlock, CellOffset};
use sheetwrite_history::{Change, Difference, Piece, Presence, Sheet, Window, Writer};
use wasm_bindgen::prelude::*;

/// No earlier line, or no known writer.
const NONE: u32 = u32::MAX;

const VALUE: u8 = 1;
const FORMULA: u8 = 2;
const STYLE: u8 = 4;
const ADDED: u8 = 8;
const REMOVED: u8 = 16;

/// One page of changes as parallel columns.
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
        self.sheets.push(Some(if earlier {
            Sheet::of_both(rows, columns)
        } else {
            Sheet::added(rows, columns)
        }));

        u32_from_usize(self.sheets.len() - 1)
    }

    #[wasm_bindgen(js_name = removeSheet)]
    pub fn remove_sheet(&mut self, slot: u32) {
        if let Some(sheet) = self.sheets.get_mut(usize_from_u32(slot)) {
            *sheet = None;
        }
    }

    #[wasm_bindgen(js_name = insertRows)]
    pub fn insert_rows(&mut self, slot: u32, at: u32, count: u32) {
        self.shift(slot, inserted(Axis::Row, at, count));
    }

    #[wasm_bindgen(js_name = removeRows)]
    pub fn remove_rows(&mut self, slot: u32, at: u32, count: u32) {
        self.shift(slot, removed(Axis::Row, at, count));
    }

    /// `to` is where the first row is after the move.
    #[wasm_bindgen(js_name = moveRows)]
    pub fn move_rows(&mut self, slot: u32, from: u32, count: u32, to: u32) {
        self.shift(slot, moved(Axis::Row, from, count, to));
    }

    #[wasm_bindgen(js_name = insertCols)]
    pub fn insert_cols(&mut self, slot: u32, at: u32, count: u32) {
        self.shift(slot, inserted(Axis::Column, at, count));
    }

    #[wasm_bindgen(js_name = removeCols)]
    pub fn remove_cols(&mut self, slot: u32, at: u32, count: u32) {
        self.shift(slot, removed(Axis::Column, at, count));
    }

    #[wasm_bindgen(js_name = moveCols)]
    pub fn move_cols(&mut self, slot: u32, from: u32, count: u32, to: u32) {
        self.shift(slot, moved(Axis::Column, from, count, to));
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = touch)]
    pub fn touch(&mut self, slot: u32, r0: u32, c0: u32, r1: u32, c1: u32, author: u32) {
        // A writer's rectangle can reach past the sheet, to say "all rows".
        let last_row = r1.min(Axis::Row.length() - 1);
        let last_column = c1.min(Axis::Column.length() - 1);
        let touched = Lines::between(Axis::Row, r0, last_row)
            .zip(Lines::between(Axis::Column, c0, last_column))
            .and_then(|(rows, columns)| area(rows, columns));

        if let Some((sheet, written)) = self.sheet_mut(slot).zip(touched) {
            sheet.note_write(written, Writer(author));
        }
    }

    /// Content IDs for the style IDs of each version's store.
    #[wasm_bindgen(js_name = setStyles)]
    pub fn set_styles(&mut self, before: Vec<u32>, after: Vec<u32>) {
        self.before_styles = before;
        self.after_styles = after;
    }

    /// `[start, length, earlier start]` per row segment; the earlier start is
    /// `0xFFFFFFFF` for inserted rows.
    #[wasm_bindgen(js_name = rowSegments)]
    #[must_use]
    pub fn row_segments(&self, slot: u32) -> Vec<u32> {
        self.segments(slot, Axis::Row)
    }

    #[wasm_bindgen(js_name = colSegments)]
    #[must_use]
    pub fn col_segments(&self, slot: u32) -> Vec<u32> {
        self.segments(slot, Axis::Column)
    }

    /// Decode one window of the later version, from `RangeSnapshot.exportMemoryState`.
    /// Returns `false` for other bytes.
    #[wasm_bindgen(js_name = loadAfter)]
    pub fn load_after(&mut self, bytes: &[u8]) -> bool {
        self.after = window_cells(bytes);

        self.after.is_some()
    }

    #[wasm_bindgen(js_name = loadBefore)]
    pub fn load_before(&mut self, bytes: &[u8]) -> bool {
        self.before = window_cells(bytes);

        self.before.is_some()
    }

    /// Compares a `rows` by `columns` piece of the later window, at `(piece_row, piece_col)` inside
    /// it, with the loaded earlier cells, or with nothing when `earlier` is false. Starts at cell
    /// `from`, counted row by row. `row0`, `col0`, `before_row0` and `before_col0` are the
    /// coordinates of the piece in each version. Returns the next cell to compare: `rows * columns`
    /// when the piece is done, less when the page filled up. A piece outside the loaded windows is
    /// reported done.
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
        if self.page.read {
            self.page = Page::default();
        }

        let compared = || {
            let sheet = self.sheets.get(usize_from_u32(slot))?.as_ref()?;
            let piece = Piece {
                area: area(
                    Lines::new(Axis::Row, row0, rows)?,
                    Lines::new(Axis::Column, col0, columns)?,
                )?,
                window: Window::new(self.after.as_ref()?, &self.after_styles)?,
                first: CellOffset {
                    row: piece_row,
                    column: piece_col,
                },
            };
            let before = if earlier {
                Some(Window::new(self.before.as_ref()?, &self.before_styles)?)
            } else {
                None
            };

            sheet.compare(&piece, before.as_ref(), from, self.limit - self.page.len)
        };
        let Some(changes) = compared() else {
            return rows.saturating_mul(columns);
        };

        let page = &mut self.page;
        page.len += changes.list.len();
        for Change {
            cell,
            difference,
            last_writer,
        } in changes.list
        {
            let (row, column) = (cell.row.index(), cell.col.index());
            page.sheet.push(slot);
            page.row.push(row);
            page.column.push(column);
            page.before_row
                .push(earlier_line(earlier, before_row0, row - row0));
            page.before_col
                .push(earlier_line(earlier, before_col0, column - col0));
            page.flags.push(flags(difference));
            page.author
                .push(last_writer.map_or(NONE, |Writer(author)| author));
        }

        changes.next
    }

    /// Reading a column of the page hands it over: a second read is empty, and the next `compare`
    /// starts a new page.
    #[wasm_bindgen(js_name = pageSheets)]
    #[must_use]
    pub fn page_sheets(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.sheet)
    }

    #[wasm_bindgen(js_name = pageRows)]
    #[must_use]
    pub fn page_rows(&mut self) -> Vec<u32> {
        self.page.read = true;
        std::mem::take(&mut self.page.row)
    }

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
        let Some((sheet, cell)) = self.sheet(slot).zip(cell_at(row, column)) else {
            return Vec::new();
        };

        let writers = sheet.writers_of(cell).into_iter();
        writers.map(|Writer(author)| author).collect()
    }
}

impl DiffKernel {
    fn sheet(&self, slot: u32) -> Option<&Sheet> {
        self.sheets.get(usize_from_u32(slot))?.as_ref()
    }

    fn sheet_mut(&mut self, slot: u32) -> Option<&mut Sheet> {
        self.sheets.get_mut(usize_from_u32(slot))?.as_mut()
    }

    /// Without effect for lines that no sheet has, as the edit had none.
    fn shift(&mut self, slot: u32, lines: Option<LineShift>) {
        if let Some((sheet, shift)) = self.sheet_mut(slot).zip(lines) {
            sheet.shift(shift);
        }
    }

    fn segments(&self, slot: u32, axis: Axis) -> Vec<u32> {
        let runs = self.sheet(slot).map(|sheet| sheet.kept_lines(axis));

        runs.into_iter()
            .flatten()
            .flat_map(|run| [run.first, run.count, run.earlier_first.unwrap_or(NONE)])
            .collect()
    }
}

fn inserted(axis: Axis, at: u32, count: u32) -> Option<LineShift> {
    Lines::new(axis, at, count).map(LineShift::Insert)
}

fn removed(axis: Axis, at: u32, count: u32) -> Option<LineShift> {
    Lines::new(axis, at, count).map(LineShift::Remove)
}

fn moved(axis: Axis, from: u32, count: u32, to: u32) -> Option<LineShift> {
    LineMove::new(Lines::new(axis, from, count)?, to).map(LineShift::Move)
}

fn cell_at(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

fn area(rows: Lines, columns: Lines) -> Option<Area> {
    Some(Area::new(
        cell_at(rows.first(), columns.first())?,
        cell_at(rows.last(), columns.last())?,
    ))
}

const fn earlier_line(earlier: bool, first: u32, offset: u32) -> u32 {
    if earlier {
        first + offset
    } else {
        NONE
    }
}

fn flags(difference: Difference) -> u8 {
    let presence = match difference.presence {
        Some(Presence::Added) => ADDED,
        Some(Presence::Removed) => REMOVED,
        None => 0,
    };

    [
        (difference.value, VALUE),
        (difference.formula, FORMULA),
        (difference.style, STYLE),
    ]
    .into_iter()
    .filter(|(is_set, _)| *is_set)
    .fold(presence, |flags, (_, flag)| flags | flag)
}

/// Other bytes, and a block without styles, are no window.
fn window_cells(bytes: &[u8]) -> Option<CellBlock> {
    let block = CellBlock::from_bytes(bytes, BlockSize::CELLS_MAX).ok()?;

    Window::new(&block, &[]).is_some().then_some(block)
}
