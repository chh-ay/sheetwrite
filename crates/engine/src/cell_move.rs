//! Excel's Cut and Paste: a block of cells moves to another place on its
//! sheet or on another sheet
//! (<https://support.microsoft.com/en-us/office/move-or-copy-cells-and-cell-contents-803d65eb-6a3e-4534-8c6f-ff12d1c4139e>).
//! References follow the cells in every formula and defined name of the
//! workbook, by the rules of [`Shift`]. A formula inside the block keeps
//! pointing at the same cells.
//!
//! A move with `shift` is Excel's Insert or Delete with Shift cells instead
//! (<https://support.microsoft.com/en-us/office/insert-or-delete-cells-rows-and-columns-6f40e6e4-85af-45e0-b39d-65dd504a3246>):
//! the block holds every used cell from the inserted or deleted cells to the
//! sheet's edge in their columns (rows, for a move along a row).

use rustc_hash::FxHashMap;
use wasm_bindgen::prelude::*;

use crate::calc::{sheet_name_needs_quotes, Ast, RangeFlags, SheetRef};
use crate::cells::StyledCell;
use crate::graph::DirtyRect;
use crate::permute::{MovedColumn, PERMUTE_PARTIAL_SPILL};
use crate::sheet_handle::SheetHandle;
use crate::store::objects::REFUSED_BY_OBJECT;
use crate::store::{CellStore, RangeWriteAt, BLOCK_INVALID, BLOCK_OK, BLOCK_RESOURCE_LIMIT};
use crate::types::{cell_key, FormulaEntry, KIND_FORMULA};
use sheetwrite_base::{
    Area, Axis, Carried, CellPos, Col, Cut, CutAway, LineShift, Lines, PartShift, Row, Shift,
};

/// One corner of a block: its sheet and its top-left cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlockAt {
    pub(crate) sheet: SheetHandle,
    pub(crate) row: u32,
    pub(crate) column: u32,
}

/// A block of `rows` by `columns` cells that moves from `from` to `to`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CellMove {
    pub(crate) from: BlockAt,
    pub(crate) to: BlockAt,
    pub(crate) rows: u32,
    pub(crate) columns: u32,
    /// Whether a reference to the source sheet's name needs quotes.
    from_quoted: bool,
    /// Whether a reference to the target sheet's name needs quotes.
    to_quoted: bool,
    /// How references follow. A cut to another sheet has the same shape as one
    /// on its sheet; [`CellMove::fate`] tells them apart by the sheets.
    follows: Shift,
}

/// Where a reference points after a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    Kept,
    Moved(SheetHandle, Area),
    Lost,
}

/// The area between two corners, each a row and a column; `None` past Excel's
/// sheet.
pub(crate) const fn area_between(first: (u32, u32), last: (u32, u32)) -> Option<Area> {
    let (Some(top), Some(left), Some(bottom), Some(right)) = (
        Row::new(first.0),
        Col::new(first.1),
        Row::new(last.0),
        Col::new(last.1),
    ) else {
        return None;
    };
    Some(Area::new(
        CellPos {
            row: top,
            col: left,
        },
        CellPos {
            row: bottom,
            col: right,
        },
    ))
}

/// `rows` by `columns` cells from (`row`, `column`); `None` for none and for
/// cells past Excel's sheet.
pub(crate) fn area_at((row, column): (u32, u32), (rows, columns): (u32, u32)) -> Option<Area> {
    let last_row = Lines::new(Axis::Row, row, rows)?.last();
    let last_column = Lines::new(Axis::Column, column, columns)?.last();
    area_between((row, column), (last_row, last_column))
}

/// How references follow a block that Excel's Insert or Delete with Shift
/// cells moves: as inserted or removed lines, but only beside the block.
pub(crate) fn shifted_cells(source: Area, to: CellPos) -> Option<Shift> {
    let from = source.first();
    let (axis, start, landing) = if from.col == to.col {
        (Axis::Row, from.row.index(), to.row.index())
    } else {
        (Axis::Column, from.col.index(), to.col.index())
    };
    let lines = Lines::new(axis, start.min(landing), start.abs_diff(landing))?;
    let edit = if landing > start {
        LineShift::Insert(lines)
    } else {
        LineShift::Remove(lines)
    };
    PartShift::new(edit, source.lines(axis.other())).map(Shift::Part)
}

impl CellMove {
    /// A move of `rows` by `columns` cells; `shift` for Excel's Insert or
    /// Delete with Shift cells. `None` when the cells don't fit on the sheet.
    /// The text of a reference to either sheet has no quotes.
    pub(crate) fn new(
        from: BlockAt,
        to: BlockAt,
        (rows, columns): (u32, u32),
        shift: bool,
    ) -> Option<Self> {
        let source = area_at((from.row, from.column), (rows, columns))?;
        let landing = area_at((to.row, to.column), (rows, columns))?.first();
        let cut = Cut::new(source, landing).map(Shift::Cut)?;
        // A block shifted by nothing moves no lines: a cut to its own place.
        let follows = if shift {
            shifted_cells(source, landing).unwrap_or(cut)
        } else {
            cut
        };
        Some(Self {
            from,
            to,
            rows,
            columns,
            from_quoted: false,
            to_quoted: false,
            follows,
        })
    }

    const fn is_shift(&self) -> bool {
        matches!(self.follows, Shift::Part(_))
    }

    /// The move that puts the block back.
    pub(crate) const fn reversed(&self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            rows: self.rows,
            columns: self.columns,
            from_quoted: self.to_quoted,
            to_quoted: self.from_quoted,
            follows: self.follows.reversed(),
        }
    }

    /// Whether the block at `at` holds the cell.
    const fn holds(&self, at: BlockAt, sheet: SheetHandle, row: u32, column: u32) -> bool {
        sheet.raw() == at.sheet.raw()
            && row >= at.row
            && row - at.row < self.rows
            && column >= at.column
            && column - at.column < self.columns
    }

    /// Whether the cell is in the source block or the target block, or, for
    /// a shift, in the cells a deletion closes between them.
    pub(crate) fn touches(&self, sheet: SheetHandle, row: u32, column: u32) -> bool {
        if self.is_shift() {
            let (from, to) = (self.from, self.to);
            return sheet == from.sheet
                && (from.row.min(to.row)..from.row.max(to.row) + self.rows).contains(&row)
                && (from.column.min(to.column)..from.column.max(to.column) + self.columns)
                    .contains(&column);
        }
        self.holds(self.from, sheet, row, column) || self.holds(self.to, sheet, row, column)
    }

    const fn quoted(&self, sheet: SheetHandle) -> bool {
        if sheet.raw() == self.to.sheet.raw() {
            self.to_quoted
        } else {
            self.from_quoted
        }
    }

    /// Where a reference to `area` of `sheet` points after the move.
    pub(crate) fn fate(&self, sheet: SheetHandle, area: Area) -> Fate {
        let (from, to) = (self.from.sheet, self.to.sheet);
        let (after_sheet, after) = match self.follows {
            _ if sheet != from && sheet != to => return Fate::Kept,
            Shift::Cut(cut) if from != to && sheet == from => match cut.cut_away(area) {
                CutAway::Taken(place) => (to, Some(place)),
                CutAway::Left(place) => (from, Some(place)),
            },
            Shift::Cut(cut) if from != to => (to, cut.paste_over(area)),
            shift @ (Shift::Lines(_) | Shift::Part(_) | Shift::Cut(_)) => match shift.carry(area) {
                Carried::Same => return Fate::Kept,
                Carried::At(place) => (sheet, Some(place)),
                Carried::Gone => (sheet, None),
            },
        };
        match after {
            None => Fate::Lost,
            Some(place) if (after_sheet, place) == (sheet, area) => Fate::Kept,
            Some(place) => Fate::Moved(after_sheet, place),
        }
    }
}

/// A visit of one cell or range reference; returns whether it changed it.
type RefVisit<'a> = dyn FnMut(&mut Ast) -> bool + 'a;

/// Whether the formula cell at `[sheet, row, column]` stays out of a losses walk.
type CellFilter<'a> = dyn Fn(SheetHandle, u32, u32) -> bool + 'a;

/// A change of a formula's tree on its sheet and its inverse; returns whether
/// the change touched the tree.
type RoundTrip<'a> = dyn Fn(&mut Ast, SheetHandle) -> bool + 'a;

/// Run `visit` on every cell and range reference of `ast`, and return whether
/// any visit changed one. Every other node kind is walked through its
/// children; one walk serves the moves of references and their rewrite for
/// another sheet.
fn rewrite_cell_refs(ast: &mut Ast, visit: &mut RefVisit<'_>) -> bool {
    if matches!(
        ast,
        Ast::Cell(..) | Ast::AbsCell(..) | Ast::Range(..) | Ast::AbsRange(..)
    ) {
        return visit(ast);
    }
    ast.fold_children_mut(&mut |child| rewrite_cell_refs(child, visit))
}

/// Follow `edit` in the references of a formula on `formula_sheet`. A defined
/// name's formula has no sheet: pass `u32::MAX`, so only references that name
/// a sheet move. Returns whether any reference changed.
#[inline(never)]
pub(crate) fn move_cell_refs(ast: &mut Ast, formula_sheet: SheetHandle, edit: &CellMove) -> bool {
    rewrite_cell_refs(ast, &mut |node| move_ref(node, formula_sheet, edit))
}

/// Follow `edit` in one cell or range reference.
#[inline(never)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "rewrite_cell_refs passes only cell and range references"
)]
fn move_ref(node: &mut Ast, formula_sheet: SheetHandle, edit: &CellMove) -> bool {
    let (sheet, start, end) = match &*node {
        Ast::Cell(row, column, _) => (formula_sheet, (*row, *column), (*row, *column)),
        Ast::AbsCell(sheet, row, column, _) => (sheet.handle, (*row, *column), (*row, *column)),
        Ast::Range(r0, c0, r1, c1, _) => (formula_sheet, (*r0, *c0), (*r1, *c1)),
        Ast::AbsRange(sheet, r0, c0, r1, c1, _) => (sheet.handle, (*r0, *c0), (*r1, *c1)),
        _ => return false,
    };
    // A relative name can hold a place past the sheet; no edit reaches it.
    let Some(area) = area_between(start, end) else {
        return false;
    };
    let (to_sheet, after) = match edit.fate(sheet, area) {
        Fate::Kept => return false,
        Fate::Lost => {
            *node = Ast::InvalidRef;
            return true;
        }
        Fate::Moved(to_sheet, after) => (to_sheet, after),
    };
    let (r0, c0) = (after.first().row.index(), after.first().col.index());
    let (r1, c1) = (after.last().row.index(), after.last().col.index());
    let named = to_sheet != formula_sheet;
    let quoted = edit.quoted(to_sheet);
    let placed = match &*node {
        Ast::Cell(_, _, flags) if !named => Ast::Cell(r0, c0, *flags),
        Ast::Cell(_, _, flags) | Ast::AbsCell(_, _, _, flags) => Ast::AbsCell(
            SheetRef { handle: to_sheet },
            r0,
            c0,
            flags.with_quoted(quoted),
        ),
        Ast::Range(.., range) if !named => Ast::Range(r0, c0, r1, c1, *range),
        Ast::Range(.., range) | Ast::AbsRange(.., range) => Ast::AbsRange(
            SheetRef { handle: to_sheet },
            r0,
            c0,
            r1,
            c1,
            RangeFlags {
                start: range.start.with_quoted(quoted),
                end: range.end,
            },
        ),
        _ => return false,
    };
    *node = placed;
    true
}

/// Write the references of a formula that moves from `edit.from.sheet` to
/// `edit.to.sheet` as that sheet reads them: a reference without a sheet
/// name gains the source sheet's name, and one to the target sheet drops it.
pub(crate) fn rehome_refs(ast: &mut Ast, edit: &CellMove) -> bool {
    rewrite_cell_refs(ast, &mut |node| rehome_ref(node, edit))
}

/// Rewrite one cell or range reference for [`rehome_refs`].
#[inline(never)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "rewrite_cell_refs passes only cell and range references"
)]
fn rehome_ref(node: &mut Ast, edit: &CellMove) -> bool {
    let source = SheetRef {
        handle: edit.from.sheet,
    };
    let placed = match &*node {
        Ast::Cell(row, column, flags) => {
            Ast::AbsCell(source, *row, *column, flags.with_quoted(edit.from_quoted))
        }
        Ast::AbsCell(sheet, row, column, flags) if sheet.handle == edit.to.sheet => {
            Ast::Cell(*row, *column, flags.with_quoted(false))
        }
        Ast::Range(r0, c0, r1, c1, flags) => Ast::AbsRange(
            source,
            *r0,
            *c0,
            *r1,
            *c1,
            RangeFlags {
                start: flags.start.with_quoted(edit.from_quoted),
                end: flags.end,
            },
        ),
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) if sheet.handle == edit.to.sheet => Ast::Range(
            *r0,
            *c0,
            *r1,
            *c1,
            RangeFlags {
                start: flags.start.with_quoted(false),
                end: flags.end,
            },
        ),
        _ => return false,
    };
    *node = placed;
    true
}

#[wasm_bindgen]
impl CellStore {
    /// Move the `rows` by `columns` block whose top-left cell is `row`, `column` of
    /// `sheet` so that it lands at `to_row`, `to_col` of `to_sheet`, as
    /// Excel's Cut and Paste does. The block keeps its values, styles and
    /// formulas, the cells it lands on are replaced, the cells it leaves are
    /// emptied, and references follow the cells (see the module docs).
    /// With `shift`, the move is Excel's Insert or Delete with Shift cells
    /// along one axis of one sheet: references follow that rule instead, and
    /// a deletion also empties the cells between where the block lands and
    /// where it starts.
    /// Status: `0` success, `1` invalid block, `3` resource limit (dirty
    /// capacity, or a cell write that failed), `4` a block that holds cells
    /// of a spill range without its formula, `5` an object that refuses the move.
    #[wasm_bindgen(js_name = moveCells)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block as numbers, without building an object per call"
    )]
    pub fn move_cells(
        &mut self,
        sheet: u32,
        row: usize,
        column: usize,
        rows: usize,
        columns: usize,
        to_sheet: u32,
        to_row: usize,
        to_col: usize,
        shift: bool,
    ) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        let to_handle = SheetHandle::from_raw(to_sheet);
        let Some(edit) = self.cell_move(
            [handle, to_handle],
            [row, column, rows, columns, to_row, to_col],
            shift,
        ) else {
            return BLOCK_INVALID;
        };
        if edit.from == edit.to {
            return BLOCK_OK;
        }
        if !self.spills_inside(&edit) {
            return PERMUTE_PARTIAL_SPILL;
        }

        let revision = self.local_dirty_revision();
        if revision.is_some()
            && !(self.can_dirty(edit.from, &edit) && self.can_dirty(edit.to, &edit))
        {
            return BLOCK_RESOURCE_LIMIT;
        }

        if !self.objects_follow(&edit) {
            return REFUSED_BY_OBJECT;
        }

        self.move_cell_references(&edit);
        let written =
            self.move_block_cells(&edit, revision) && self.clear_shift_gap(&edit, revision);
        self.drop_invalid_references();
        self.graph.invalidate();
        if written {
            BLOCK_OK
        } else {
            self.take_back_objects();
            BLOCK_RESOURCE_LIMIT
        }
    }

    /// Cells outside both blocks, as `[sheet, row, column]` triples, whose
    /// formula the move back cannot restore: a reference that became
    /// `#REF!`, or a range whose edge moved. Undo restores these cells, and
    /// both blocks, from a capture.
    #[wasm_bindgen(js_name = moveCellsLosses)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block as numbers, without building an object per call"
    )]
    pub fn move_cells_losses(
        &self,
        sheet: u32,
        row: usize,
        column: usize,
        rows: usize,
        columns: usize,
        to_sheet: u32,
        to_row: usize,
        to_col: usize,
        shift: bool,
    ) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let to_handle = SheetHandle::from_raw(to_sheet);
        let Some(edit) = self.cell_move(
            [handle, to_handle],
            [row, column, rows, columns, to_row, to_col],
            shift,
        ) else {
            return Vec::new();
        };
        let back = edit.reversed();
        self.formula_losses(
            &|sheet, row, column| edit.touches(sheet, row, column),
            &|ast, sheet| {
                move_cell_refs(ast, sheet, &edit) && {
                    move_cell_refs(ast, sheet, &back);
                    true
                }
            },
        )
    }
}

impl CellStore {
    /// `[sheet, row, column]` of every live formula cell, except those `skip`
    /// names, whose tree `round_trip` changes (it returns `true`) without
    /// putting it back: undo restores these cells from a capture. Shared by
    /// row, column and cell moves; it runs once per edit, so it takes trait
    /// objects to keep one copy of the walk.
    #[inline(never)]
    pub(crate) fn formula_losses(
        &self,
        skip: &CellFilter<'_>,
        round_trip: &RoundTrip<'_>,
    ) -> Vec<u32> {
        let mut losses = Vec::new();
        let live_sheets = SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(sheet, _)| self.sheet_alive[sheet]);
        let formulas = live_sheets.flat_map(|(sheet, data)| {
            data.formulas
                .iter(&self.formula_slots)
                .map(move |((row, column), entry)| (sheet, row, column, entry))
        });
        for (sheet, row, column, entry) in formulas {
            let Some(ast) = entry.ast.as_ref().filter(|_| entry.is_formula()) else {
                continue;
            };
            if skip(sheet, row, column) {
                continue;
            }
            let mut moved = ast.clone();
            if round_trip(&mut moved, sheet) && moved != *ast {
                losses.extend_from_slice(&[sheet.raw(), row, column]);
            }
        }
        losses
    }

    fn objects_follow(&mut self, edit: &CellMove) -> bool {
        match edit.follows {
            Shift::Cut(cut) => self.objects_follow_cut([edit.from.sheet, edit.to.sheet], cut),
            shift @ (Shift::Lines(_) | Shift::Part(_)) => {
                self.objects_follow_shift(edit.from.sheet, shift)
            }
        }
    }

    /// The move of a block, when both blocks lie on live sheets; a shift
    /// also needs one sheet, one axis, and every cell between the blocks.
    #[inline(never)]
    fn cell_move(
        &self,
        [sheet, to_sheet]: [SheetHandle; 2],
        [row, column, rows, columns, to_row, to_col]: [usize; 6],
        shift: bool,
    ) -> Option<CellMove> {
        if !(self.block_fits(sheet, (row, column), (rows, columns))
            && self.block_fits(to_sheet, (to_row, to_col), (rows, columns)))
        {
            return None;
        }
        if shift {
            let one_axis = sheet == to_sheet && (row == to_row || column == to_col);
            let (top, left) = (row.min(to_row), column.min(to_col));
            let span = (
                row.max(to_row) - top + rows,
                column.max(to_col) - left + columns,
            );
            if !(one_axis && self.block_fits(sheet, (top, left), span)) {
                return None;
            }
        }
        let quoted = |handle: SheetHandle| {
            self.sheet_names
                .get(handle.index())
                .is_some_and(|name| sheet_name_needs_quotes(name))
        };
        let from = BlockAt {
            sheet,
            row: u32::try_from(row).ok()?,
            column: u32::try_from(column).ok()?,
        };
        let to = BlockAt {
            sheet: to_sheet,
            row: u32::try_from(to_row).ok()?,
            column: u32::try_from(to_col).ok()?,
        };
        let size = (u32::try_from(rows).ok()?, u32::try_from(columns).ok()?);
        let edit = CellMove::new(from, to, size, shift)?;

        Some(CellMove {
            from_quoted: quoted(sheet),
            to_quoted: quoted(to_sheet),
            ..edit
        })
    }

    /// Whether the block lies on a live sheet whose cells are all loaded
    /// over it.
    fn block_fits(
        &self,
        sheet: SheetHandle,
        (row, column): (usize, usize),
        (rows, columns): (usize, usize),
    ) -> bool {
        let Some(data) = self
            .sheets
            .get(sheet.index())
            .filter(|_| self.sheet_alive[sheet])
        else {
            return false;
        };
        let (sheet_rows, sheet_cols) = (data.cells.row_count(), data.cells.n_cols());
        let fits = rows > 0
            && columns > 0
            && row.checked_add(rows).is_some_and(|end| end <= sheet_rows)
            && column
                .checked_add(columns)
                .is_some_and(|end| end <= sheet_cols);
        let loaded = !data.cells.is_paged()
            || (row..row + rows).all(|source_row| {
                (column..column + columns)
                    .all(|source_column| data.cells.is_loaded(source_row, source_column))
            });
        fits && loaded
    }

    fn can_dirty(&self, at: BlockAt, edit: &CellMove) -> bool {
        self.sheets[at.sheet].cells.can_dirty_rect(
            at.row as usize,
            at.column as usize,
            edit.rows as usize,
            edit.columns as usize,
        )
    }

    /// Excel moves a spill range with its formula: every spill range that
    /// meets the source block has its formula in the block, and spills again
    /// where the formula lands.
    fn spills_inside(&self, edit: &CellMove) -> bool {
        let from = edit.from;
        let Some(rect) = DirtyRect::new(
            from.row as usize,
            from.column as usize,
            (from.row + edit.rows - 1) as usize,
            (from.column + edit.columns - 1) as usize,
        ) else {
            return false;
        };
        let spill = &self.sheets[from.sheet].spill;
        let mut inside = true;
        spill.for_each_anchor_intersecting(&[rect], |anchor| {
            inside &= edit.holds(from, from.sheet, anchor.0, anchor.1);
        });
        inside
    }

    /// A deletion that shifts cells up (or left) by more than the block it
    /// moves empties the deleted cells the block does not land on.
    fn clear_shift_gap(&mut self, edit: &CellMove, revision: Option<u64>) -> bool {
        let (from, to) = (edit.from, edit.to);
        let sheet = from.sheet;
        if !edit.is_shift() {
            return true;
        }
        if from.column == to.column {
            let start = to.row + edit.rows;
            if start >= from.row {
                return true;
            }
            let empty = vec![StyledCell::EMPTY; (from.row - start) as usize];
            return (from.column..from.column + edit.columns).all(|column| {
                let at = RangeWriteAt {
                    sheet,
                    start: (start as usize, column as usize),
                    revision,
                };
                self.write_moved_column(at, FxHashMap::default(), &empty)
            });
        }
        let start = to.column + edit.columns;
        let empty = vec![StyledCell::EMPTY; edit.rows as usize];
        (start..from.column).all(|column| {
            let at = RangeWriteAt {
                sheet,
                start: (from.row as usize, column as usize),
                revision,
            };
            self.write_moved_column(at, FxHashMap::default(), &empty)
        })
    }

    /// Read every column of the source block, then empty the source block and
    /// write the target column by column, so blocks that overlap move whole.
    /// See [`CellStore::write_moved_column`] for why the writer is shared.
    fn move_block_cells(&mut self, edit: &CellMove, revision: Option<u64>) -> bool {
        let mut moved_columns = Vec::with_capacity(edit.columns as usize);
        for column in 0..edit.columns {
            let mut moved = MovedColumn {
                slots: Vec::with_capacity(edit.rows as usize),
                sources: FxHashMap::default(),
            };
            for row in 0..edit.rows {
                self.read_cell_to_move(edit, (row, column), &mut moved);
            }
            moved_columns.push(moved);
        }

        let (from, to) = (edit.from, edit.to);
        let empty = vec![StyledCell::EMPTY; edit.rows as usize];
        let cleared = (from.column..from.column + edit.columns).all(|column| {
            let at = RangeWriteAt {
                sheet: from.sheet,
                start: (from.row as usize, column as usize),
                revision,
            };
            self.write_moved_column(at, FxHashMap::default(), &empty)
        });
        cleared
            && (to.column..).zip(moved_columns).all(|(column, moved)| {
                let at = RangeWriteAt {
                    sheet: to.sheet,
                    start: (to.row as usize, column as usize),
                    revision,
                };
                self.write_moved_column(at, moved.sources, &moved.slots)
            })
    }

    /// Read the cell at `offset` in the source block: its storage goes to
    /// the column's slots and, for a formula or reference cell, its entry at
    /// the target to its sources.
    fn read_cell_to_move(
        &self,
        edit: &CellMove,
        (row_offset, col_offset): (u32, u32),
        moved_column: &mut MovedColumn,
    ) {
        let MovedColumn { slots, sources } = moved_column;
        let (from, to) = (edit.from, edit.to);
        let data = &self.sheets[from.sheet];
        let (row, column) = (from.row + row_offset, from.column + col_offset);
        let index = data.cells.index(row as usize, column as usize);
        let kind = data.cells.source_kind_at(index);
        let style = data.cells.style_at(index);
        if kind != KIND_FORMULA {
            slots.push(StyledCell {
                kind,
                payload: data.cells.source_payload_at(index),
                style,
            });
            return;
        }

        let target = (to.row + row_offset, to.column + col_offset);
        let entry = cell_key(row as usize, column as usize)
            .and_then(|key| data.formulas.get(key, &self.formula_slots))
            .and_then(|entry| self.moved_entry(edit, entry, target));
        let Some(moved) = entry else {
            slots.push(StyledCell::empty(style));
            return;
        };
        slots.push(StyledCell::formula(style));
        sources.insert(target, moved);
    }

    /// The entry a formula or reference cell has at `target` after the move.
    /// Its references were moved already; a formula that changes sheet
    /// writes them as the target sheet reads them.
    fn moved_entry(
        &self,
        edit: &CellMove,
        entry: &FormulaEntry,
        (row, column): (u32, u32),
    ) -> Option<FormulaEntry> {
        if let Some(target) = entry.reference_target(edit.from.sheet) {
            return Some(FormulaEntry::reference(target));
        }
        let names = self.written_names();
        let text = if edit.from.sheet == edit.to.sheet {
            entry.source(&names).into_owned()
        } else {
            entry.source_with(&names, |ast| rehome_refs(ast, edit))
        };
        Some(self.parse_formula_entry(&text, edit.to.sheet, row, column))
    }
}
