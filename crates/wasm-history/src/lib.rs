//! The JavaScript exports of the version comparison, in a module of its own: a page loads
//! it only to compare versions. A call that can't answer throws an error with the reason.
#![cfg(target_arch = "wasm32")]

use std::fmt::Write;
use std::mem;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row};
use sheetwrite_document::{BlockSize, CellBlock};
use sheetwrite_history::{
    Change, Difference, LineChange, LineChangeKind, LogStart, Part, Presence, RemovedCell, Sheet,
    SheetLog, SheetSize, Window, Writer,
};
use wasm_bindgen::prelude::*;

/// No earlier line, or no known author.
const NONE: u32 = u32::MAX;

const VALUE: u8 = 1;
const FORMULA: u8 = 2;
const STYLE: u8 = 4;
const ADDED: u8 = 8;
const REMOVED: u8 = 16;

/// Cells of one page as parallel columns.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct PageCells {
    sheets: Vec<u32>,
    rows: Vec<u32>,
    columns: Vec<u32>,
    before_rows: Vec<u32>,
    before_columns: Vec<u32>,
    flags: Vec<u8>,
    authors: Vec<u32>,
}

#[wasm_bindgen]
impl PageCells {
    #[wasm_bindgen(js_name = takeSheets)]
    pub fn take_sheets(&mut self) -> Vec<u32> {
        mem::take(&mut self.sheets)
    }

    #[wasm_bindgen(js_name = takeRows)]
    pub fn take_rows(&mut self) -> Vec<u32> {
        mem::take(&mut self.rows)
    }

    #[wasm_bindgen(js_name = takeCols)]
    pub fn take_columns(&mut self) -> Vec<u32> {
        mem::take(&mut self.columns)
    }

    /// `0xFFFFFFFF` on a new row or column. Empty for removed cells.
    #[wasm_bindgen(js_name = takeBeforeRows)]
    pub fn take_before_rows(&mut self) -> Vec<u32> {
        mem::take(&mut self.before_rows)
    }

    #[wasm_bindgen(js_name = takeBeforeCols)]
    pub fn take_before_columns(&mut self) -> Vec<u32> {
        mem::take(&mut self.before_columns)
    }

    /// What changed in each cell, as `VALUE`, `FORMULA`, `STYLE`, `ADDED` and `REMOVED` bits.
    #[wasm_bindgen(js_name = takeFlags)]
    pub fn take_flags(&mut self) -> Vec<u8> {
        mem::take(&mut self.flags)
    }

    /// The last writer of each cell, or who removed its line; `0xFFFFFFFF` when nobody knows.
    #[wasm_bindgen(js_name = takeAuthors)]
    pub fn take_authors(&mut self) -> Vec<u32> {
        mem::take(&mut self.authors)
    }
}

impl PageCells {
    fn push(&mut self, sheet: u32, cell: CellPos, difference: Difference, author: Option<Writer>) {
        self.sheets.push(sheet);
        self.rows.push(cell.row.index());
        self.columns.push(cell.col.index());
        self.flags.push(flags(difference));
        self.authors.push(author_number(author));
    }
}

#[derive(Debug)]
enum Slot {
    Log(SheetLog),
    Sheet(Sheet),
    Removed,
}

/// Cells of one sheet in one version.
#[derive(Debug)]
struct Loaded {
    slot: u32,
    first: CellPos,
    cells: CellBlock,
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct DiffKernel {
    slots: Vec<Slot>,
    before_styles: Vec<u32>,
    after_styles: Vec<u32>,
    before: Option<Loaded>,
    after: Option<Loaded>,
    changed: PageCells,
    removed: PageCells,
    limit: usize,
}

#[wasm_bindgen]
impl DiffKernel {
    /// `limit` is the most cells of one page, changed and removed ones together.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(limit: u32) -> Self {
        Self {
            slots: Vec::new(),
            before_styles: Vec::new(),
            after_styles: Vec::new(),
            before: None,
            after: None,
            changed: PageCells::default(),
            removed: PageCells::default(),
            limit: usize_from_u32(limit.max(1)),
        }
    }

    /// A sheet that the earlier version had, in this size. Without a complete log, its lines are
    /// matched by position up to where the log begins. Returns the sheet's slot.
    #[wasm_bindgen(js_name = addEarlierSheet)]
    pub fn add_earlier_sheet(
        &mut self,
        rows: u32,
        columns: u32,
        is_log_complete: bool,
    ) -> Result<u32, JsError> {
        let size = sheet_size(rows, columns)?;
        Ok(self.add_slot(if is_log_complete {
            LogStart::Earlier(size)
        } else {
            LogStart::AfterLostPart(size)
        }))
    }

    /// A sheet that the log adds in this size.
    #[wasm_bindgen(js_name = addNewSheet)]
    pub fn add_new_sheet(&mut self, rows: u32, columns: u32) -> Result<u32, JsError> {
        Ok(self.add_slot(LogStart::Added(sheet_size(rows, columns)?)))
    }

    /// A sheet that the log adds in the place of one of the earlier version, which it removed.
    #[wasm_bindgen(js_name = addReplacedSheet)]
    pub fn add_replaced_sheet(
        &mut self,
        earlier_rows: u32,
        earlier_columns: u32,
        rows: u32,
        columns: u32,
    ) -> Result<u32, JsError> {
        Ok(self.add_slot(LogStart::Replaced {
            earlier: sheet_size(earlier_rows, earlier_columns)?,
            added: sheet_size(rows, columns)?,
        }))
    }

    /// A sheet that the lost part of the log added.
    #[wasm_bindgen(js_name = addUnloggedSheet)]
    pub fn add_unlogged_sheet(&mut self) -> u32 {
        self.add_slot(LogStart::AddedInLostPart)
    }

    #[wasm_bindgen(js_name = removeSheet)]
    pub fn remove_sheet(&mut self, slot: u32) -> Result<(), JsError> {
        let found = self.slots.get_mut(usize_from_u32(slot));
        *found.ok_or_else(unknown_sheet)? = Slot::Removed;
        Ok(())
    }

    #[wasm_bindgen(js_name = insertRows)]
    pub fn insert_rows(
        &mut self,
        slot: u32,
        at: u32,
        count: u32,
        author: u32,
    ) -> Result<(), JsError> {
        self.shift(slot, inserted(Axis::Row, at, count), author)
    }

    #[wasm_bindgen(js_name = removeRows)]
    pub fn remove_rows(
        &mut self,
        slot: u32,
        at: u32,
        count: u32,
        author: u32,
    ) -> Result<(), JsError> {
        self.shift(slot, removed(Axis::Row, at, count), author)
    }

    /// `to` is where the first row is after the move.
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the lines as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = moveRows)]
    pub fn move_rows(
        &mut self,
        slot: u32,
        from: u32,
        count: u32,
        to: u32,
        author: u32,
    ) -> Result<(), JsError> {
        self.shift(slot, moved(Axis::Row, from, count, to), author)
    }

    #[wasm_bindgen(js_name = insertCols)]
    pub fn insert_cols(
        &mut self,
        slot: u32,
        at: u32,
        count: u32,
        author: u32,
    ) -> Result<(), JsError> {
        self.shift(slot, inserted(Axis::Column, at, count), author)
    }

    #[wasm_bindgen(js_name = removeCols)]
    pub fn remove_cols(
        &mut self,
        slot: u32,
        at: u32,
        count: u32,
        author: u32,
    ) -> Result<(), JsError> {
        self.shift(slot, removed(Axis::Column, at, count), author)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the lines as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = moveCols)]
    pub fn move_cols(
        &mut self,
        slot: u32,
        from: u32,
        count: u32,
        to: u32,
        author: u32,
    ) -> Result<(), JsError> {
        self.shift(slot, moved(Axis::Column, from, count, to), author)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = touch)]
    pub fn touch(
        &mut self,
        slot: u32,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
        author: u32,
    ) -> Result<(), JsError> {
        // A writer's rectangle can reach past the sheet, to say "all rows".
        let last_row = r1.min(Axis::Row.length() - 1);
        let last_column = c1.min(Axis::Column.length() - 1);
        let rows = Lines::between(Axis::Row, r0, last_row);
        let columns = Lines::between(Axis::Column, c0, last_column);
        let written = rows
            .zip(columns)
            .and_then(|lines| area(lines.0, lines.1))
            .ok_or_else(|| JsError::new("a logged write has no cells of a sheet"))?;

        self.log_mut(slot)?.note_write(written, Writer(author));
        Ok(())
    }

    /// Ends the log of a sheet, which has this size in the later version.
    #[wasm_bindgen(js_name = finishSheet)]
    pub fn finish_sheet(&mut self, slot: u32, rows: u32, columns: u32) -> Result<(), JsError> {
        let size = sheet_size(rows, columns)?;
        self.log_mut(slot)?;
        let place = self
            .slots
            .get_mut(usize_from_u32(slot))
            .ok_or_else(unknown_sheet)?;
        if let Slot::Log(log) = mem::replace(place, Slot::Removed) {
            *place = Slot::Sheet(log.finish(size)?);
        }

        Ok(())
    }

    /// For each style of a version's workbook, a number that means the same in both. Style 0 is
    /// no format of its own, and has 0.
    #[wasm_bindgen(js_name = setStyles)]
    pub fn set_styles(&mut self, before: Vec<u32>, after: Vec<u32>) {
        self.before_styles = before;
        self.after_styles = after;
    }

    /// `[start, length, earlier start]` per row segment; the earlier start is
    /// `0xFFFFFFFF` for inserted rows.
    #[wasm_bindgen(js_name = rowSegments)]
    pub fn row_segments(&self, slot: u32) -> Result<Vec<u32>, JsError> {
        self.segments(slot, Axis::Row)
    }

    #[wasm_bindgen(js_name = colSegments)]
    pub fn col_segments(&self, slot: u32) -> Result<Vec<u32>, JsError> {
        self.segments(slot, Axis::Column)
    }

    /// The rows and columns that somebody added, removed or moved, as JSON. An author of
    /// 4294967295 isn't known.
    #[wasm_bindgen(js_name = lineChanges)]
    pub fn line_changes(&self, slot: u32) -> Result<String, JsError> {
        let mut out = String::from("[");
        for change in self.sheet(slot)?.line_changes() {
            if out.len() > 1 {
                out.push(',');
            }
            write_line_change(&mut out, change)?;
        }
        out.push(']');
        Ok(out)
    }

    /// Loads cells of the later version, from `RangeSnapshot.exportMemoryState`. The first one
    /// is in `row` and `column` of the sheet.
    #[wasm_bindgen(js_name = loadAfter)]
    pub fn load_after(
        &mut self,
        slot: u32,
        row: u32,
        column: u32,
        bytes: &[u8],
    ) -> Result<(), JsError> {
        self.after = Some(loaded(slot, row, column, bytes)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = loadBefore)]
    pub fn load_before(
        &mut self,
        slot: u32,
        row: u32,
        column: u32,
        bytes: &[u8],
    ) -> Result<(), JsError> {
        self.before = Some(loaded(slot, row, column, bytes)?);
        Ok(())
    }

    /// Compares `rows` by `columns` cells of the later version from (`row`, `column`) on with the
    /// cells they were, which are loaded. Starts at cell `from`, counted row by row. Returns the
    /// next cell to compare: `rows * columns` when all are done, less when the page is full.
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = compare)]
    pub fn compare(
        &mut self,
        slot: u32,
        row: u32,
        column: u32,
        rows: u32,
        columns: u32,
        from: u32,
    ) -> Result<u32, JsError> {
        let after = window(self.after.as_ref(), slot, &self.after_styles)?
            .ok_or_else(|| JsError::new("no cells of the later version are loaded"))?;
        let before = window(self.before.as_ref(), slot, &self.before_styles)?;
        let asked = area_of(row, column, rows, columns)?;
        let changes =
            self.sheet(slot)?
                .compare(asked, &after, before.as_ref(), self.rest_from(from))?;

        for Change {
            cell,
            earlier,
            difference,
            last_writer,
        } in changes.list
        {
            let page = &mut self.changed;
            page.push(slot, cell, difference, last_writer);
            page.before_rows
                .push(earlier.map_or(NONE, |origin| origin.row.index()));
            page.before_columns
                .push(earlier.map_or(NONE, |origin| origin.col.index()));
        }

        Ok(changes.next)
    }

    /// Finds the cells on removed rows and columns among `rows` by `columns` loaded cells of the
    /// earlier version, and answers as [`Self::compare`].
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers, without building an object per call"
    )]
    #[wasm_bindgen(js_name = findRemoved)]
    pub fn find_removed(
        &mut self,
        slot: u32,
        row: u32,
        column: u32,
        rows: u32,
        columns: u32,
        from: u32,
    ) -> Result<u32, JsError> {
        let before = window(self.before.as_ref(), slot, &self.before_styles)?
            .ok_or_else(|| JsError::new("no cells of the earlier version are loaded"))?;
        let asked = area_of(row, column, rows, columns)?;
        let found = self
            .sheet(slot)?
            .removed_cells(asked, &before, self.rest_from(from))?;

        for RemovedCell {
            earlier,
            difference,
            remover,
        } in found.list
        {
            self.removed.push(slot, earlier, difference, remover);
        }

        Ok(found.next)
    }

    /// The changed cells of the page, with places in the later version. The next page starts
    /// empty.
    #[wasm_bindgen(js_name = takeChanged)]
    pub fn take_changed(&mut self) -> PageCells {
        mem::take(&mut self.changed)
    }

    /// The cells on removed rows and columns, with places in the earlier version.
    #[wasm_bindgen(js_name = takeRemoved)]
    pub fn take_removed(&mut self) -> PageCells {
        mem::take(&mut self.removed)
    }

    /// Everyone who wrote a cell of the later version, in the order of their first write.
    #[wasm_bindgen(js_name = cellAuthors)]
    pub fn cell_authors(&self, slot: u32, row: u32, column: u32) -> Result<Vec<u32>, JsError> {
        let writers = self.sheet(slot)?.writers_of(cell_at(row, column)?);

        Ok(writers.into_iter().map(|Writer(author)| author).collect())
    }
}

impl DiffKernel {
    fn add_slot(&mut self, start: LogStart) -> u32 {
        self.slots.push(Slot::Log(SheetLog::new(start)));
        u32_from_usize(self.slots.len() - 1)
    }

    fn sheet(&self, slot: u32) -> Result<&Sheet, JsError> {
        match self.slots.get(usize_from_u32(slot)) {
            Some(Slot::Sheet(sheet)) => Ok(sheet),
            Some(Slot::Log(_)) => Err(JsError::new("the log of the sheet has not ended")),
            Some(Slot::Removed) | None => Err(unknown_sheet()),
        }
    }

    fn log_mut(&mut self, slot: u32) -> Result<&mut SheetLog, JsError> {
        match self.slots.get_mut(usize_from_u32(slot)) {
            Some(Slot::Log(log)) => Ok(log),
            Some(Slot::Sheet(_)) => Err(JsError::new("the log of the sheet has ended")),
            Some(Slot::Removed) | None => Err(unknown_sheet()),
        }
    }

    fn shift(&mut self, slot: u32, shift: Option<LineShift>, author: u32) -> Result<(), JsError> {
        let known = shift
            .ok_or_else(|| JsError::new("a logged edit has rows or columns that no sheet has"))?;
        self.log_mut(slot)?.shift(known, Writer(author));
        Ok(())
    }

    fn segments(&self, slot: u32, axis: Axis) -> Result<Vec<u32>, JsError> {
        let runs = self.sheet(slot)?.kept_lines(axis).into_iter();

        Ok(runs
            .flat_map(|run| [run.first, run.count, run.earlier_first.unwrap_or(NONE)])
            .collect())
    }

    /// From this cell on, as many changes as the page still has room for.
    const fn rest_from(&self, from: u32) -> Part {
        let listed = self.changed.rows.len() + self.removed.rows.len();
        Part {
            from,
            count_max: self.limit.saturating_sub(listed),
        }
    }
}

fn unknown_sheet() -> JsError {
    JsError::new("the comparison has no such sheet")
}

fn sheet_size(rows: u32, columns: u32) -> Result<SheetSize, JsError> {
    SheetSize::new(rows, columns).ok_or_else(|| JsError::new("no sheet has this size"))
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

fn cell_at(row: u32, column: u32) -> Result<CellPos, JsError> {
    corner(row, column).ok_or_else(|| JsError::new("no sheet has this cell"))
}

fn corner(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

fn area(rows: Lines, columns: Lines) -> Option<Area> {
    Some(Area::new(
        corner(rows.first(), columns.first())?,
        corner(rows.last(), columns.last())?,
    ))
}

fn area_of(row: u32, column: u32, rows: u32, columns: u32) -> Result<Area, JsError> {
    Lines::new(Axis::Row, row, rows)
        .zip(Lines::new(Axis::Column, column, columns))
        .and_then(|lines| area(lines.0, lines.1))
        .ok_or_else(|| JsError::new("no sheet has these cells"))
}

fn loaded(slot: u32, row: u32, column: u32, bytes: &[u8]) -> Result<Loaded, JsError> {
    let cells = CellBlock::from_bytes(bytes, BlockSize::CELLS_MAX)
        .map_err(|error| JsError::new(&format!("the cells can't be read: {error:?}")))?;

    Ok(Loaded {
        slot,
        first: cell_at(row, column)?,
        cells,
    })
}

/// `None` when nothing of this sheet is loaded.
fn window<'a>(
    held: Option<&'a Loaded>,
    slot: u32,
    styles: &'a [u32],
) -> Result<Option<Window<'a>>, JsError> {
    let Some(own) = held.filter(|loaded| loaded.slot == slot) else {
        return Ok(None);
    };

    Ok(Some(Window::new(own.first, &own.cells, styles)?))
}

fn author_number(author: Option<Writer>) -> u32 {
    author.map_or(NONE, |Writer(number)| number)
}

fn write_line_change(out: &mut String, change: LineChange) -> Result<(), std::fmt::Error> {
    let axis = match change.axis {
        Axis::Row => "row",
        Axis::Column => "column",
    };
    let (count, author) = (change.count, author_number(change.author));
    write!(
        out,
        r#"{{"axis":"{axis}","count":{count},"author":{author},"#
    )?;
    match change.kind {
        LineChangeKind::Added { first } => write!(out, r#""change":"added","first":{first}}}"#),
        LineChangeKind::Removed { earlier_first } => {
            write!(out, r#""change":"removed","beforeFirst":{earlier_first}}}"#)
        }
        LineChangeKind::Moved {
            first,
            earlier_first,
        } => write!(
            out,
            r#""change":"moved","first":{first},"beforeFirst":{earlier_first}}}"#
        ),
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
