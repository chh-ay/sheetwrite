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

use crate::calculate::graph::DirtyRect;
use crate::convert::usize_from_u32;
use crate::formula::sheet_name_needs_quotes;
use crate::formula::Ast;
use crate::formula::RangeFlags;
use crate::formula::SheetRef;
use crate::sheet::cells::StyledCell;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::edits::cell_area::area_at;
use crate::store::edits::cell_area::area_between;
use crate::store::edits::permute::MovedColumn;
use crate::store::lost_formulas::{CellFilter, MoveLosses};
use crate::store::objects::{status_of_move, ObjectMove};
use crate::store::{CellStore, RangeWriteAt, BLOCK_INVALID, BLOCK_OK, BLOCK_RESOURCE_LIMIT};
use crate::value::types::CellKey;
use crate::value::types::FormulaEntry;
use crate::value::types::KIND_FORMULA;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::Carried;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::CutAway;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;
use sheetwrite_document::document::ObjectChanges;
use sheetwrite_document::edit::MadeBy;

/// A block of cells that moves to another place, on its sheet or on another.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CellMove {
    from: SheetHandle,
    source: Area,
    to: SheetHandle,
    /// As large as `source`.
    target: Area,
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

/// The cells of two blocks of one size that lie in the same rows or columns,
/// and all between them.
fn span_of(block: Area, other: Area) -> Area {
    if block.first() <= other.first() {
        Area::new(block.first(), other.last())
    } else {
        Area::new(other.first(), block.last())
    }
}

const fn holds(area: Area, row: u32, column: u32) -> bool {
    area.lines(Axis::Row).contains(row) && area.lines(Axis::Column).contains(column)
}

impl CellMove {
    /// The move of `source` to `landing`, its new first cell; `shift` for
    /// Excel's Insert or Delete with Shift cells. `None` when the cells don't
    /// fit on the sheet. The text of a reference to either sheet has no quotes.
    pub(crate) fn new(
        from: SheetHandle,
        source: Area,
        to: SheetHandle,
        landing: CellPos,
        shift: bool,
    ) -> Option<Self> {
        let size = (
            source.lines(Axis::Row).count(),
            source.lines(Axis::Column).count(),
        );
        let target = area_at((landing.row.index(), landing.col.index()), size)?;
        let cut = Cut::new(source, landing).map(Shift::Cut)?;
        // A block shifted by nothing moves no lines: a cut to its own place.
        let follows = if shift {
            shifted_cells(source, landing).unwrap_or(cut)
        } else {
            cut
        };
        Some(Self {
            from,
            source,
            to,
            target,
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
            source: self.target,
            to: self.from,
            target: self.source,
            from_quoted: self.to_quoted,
            to_quoted: self.from_quoted,
            follows: self.follows.reversed(),
        }
    }

    /// Whether the cell is in the source block or the target block, or, for
    /// a shift, in the cells a deletion closes between them.
    pub(crate) fn touches(&self, sheet: SheetHandle, row: u32, column: u32) -> bool {
        if self.is_shift() {
            return sheet == self.from && holds(span_of(self.source, self.target), row, column);
        }
        sheet == self.from && holds(self.source, row, column)
            || sheet == self.to && holds(self.target, row, column)
    }

    const fn quoted(&self, sheet: SheetHandle) -> bool {
        if sheet.raw() == self.to.raw() {
            self.to_quoted
        } else {
            self.from_quoted
        }
    }

    /// Where a reference to `area` of `sheet` points after the move.
    pub(crate) fn fate(&self, sheet: SheetHandle, area: Area) -> Fate {
        let (from, to) = (self.from, self.to);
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

/// Write the references of a formula that moves from `edit.from` to `edit.to`
/// as that sheet reads them: a reference without a sheet name gains the source
/// sheet's name, and one to the target sheet drops it.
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
    let source = SheetRef { handle: edit.from };
    let placed = match &*node {
        Ast::Cell(row, column, flags) => {
            Ast::AbsCell(source, *row, *column, flags.with_quoted(edit.from_quoted))
        }
        Ast::AbsCell(sheet, row, column, flags) if sheet.handle == edit.to => {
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
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) if sheet.handle == edit.to => Ast::Range(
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

/// `None` for no cells and for cells past Excel's sheet.
fn area_of(row: usize, column: usize, rows: usize, columns: usize) -> Option<Area> {
    let first = (u32::try_from(row).ok()?, u32::try_from(column).ok()?);
    let size = (u32::try_from(rows).ok()?, u32::try_from(columns).ok()?);
    area_at(first, size)
}

fn cell_at(row: usize, column: usize) -> Option<CellPos> {
    area_of(row, column, 1, 1).map(Area::first)
}

impl CellStore {
    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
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
        let (Some(source), Some(landing)) =
            (area_of(row, column, rows, columns), cell_at(to_row, to_col))
        else {
            return BLOCK_INVALID;
        };
        let (from, to) = (
            SheetHandle::from_raw(sheet),
            SheetHandle::from_raw(to_sheet),
        );
        let Some(edit) = self.cell_move(from, source, to, landing, shift) else {
            return BLOCK_INVALID;
        };

        let no_changes = ObjectChanges::default();
        let objects = match edit.follows {
            Shift::Cut(cut) => ObjectMove::Cut(cut, &no_changes),
            // The grid's document says how large the sheet is, and nothing in it goes past that.
            Shift::Part(part) => match self.last_stored_cell(sheet) {
                Some(last_cell) => ObjectMove::ShiftPart(part, last_cell),
                None => return BLOCK_INVALID,
            },
            shift @ Shift::Lines(_) => ObjectMove::Shift(shift),
        };

        self.make_cell_move(&edit, objects, MadeBy::ThisPerson)
    }

    pub(crate) fn make_cell_move(
        &mut self,
        edit: &CellMove,
        objects: ObjectMove<'_>,
        made_by: MadeBy,
    ) -> u32 {
        if edit.from == edit.to && edit.source == edit.target {
            return BLOCK_OK;
        }

        let revision = self.edit.next_cell_revision();
        if !self.reserve_blocks(edit, revision) {
            return BLOCK_RESOURCE_LIMIT;
        }

        let sheets = [edit.from, edit.to];
        status_of_move(
            self.move_with_objects(sheets, objects, made_by, |store, _| {
                store.move_cell_references(edit);
                store.move_block_cells(edit, revision);
                store.clear_shift_gap(edit, revision);
                store.graph.invalidate();

                Some(())
            }),
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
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
    ) -> MoveLosses {
        let (Some(source), Some(landing)) =
            (area_of(row, column, rows, columns), cell_at(to_row, to_col))
        else {
            return MoveLosses::default();
        };
        let (from, to) = (
            SheetHandle::from_raw(sheet),
            SheetHandle::from_raw(to_sheet),
        );
        self.cell_move(from, source, to, landing, shift)
            .map_or_else(MoveLosses::default, |edit| self.losses_of(&edit))
    }
}

impl CellStore {
    /// The formulas beside both blocks that the move back would leave different.
    pub(crate) fn losses_of(&self, edit: &CellMove) -> MoveLosses {
        self.losses_beside(edit, &|sheet, row, column| edit.touches(sheet, row, column))
    }

    /// Without the cells that `is_saved` names.
    pub(crate) fn losses_beside(&self, edit: &CellMove, is_saved: &CellFilter<'_>) -> MoveLosses {
        let back = edit.reversed();
        self.losses_there_and_back(is_saved, &|ast, sheet| {
            move_cell_refs(ast, sheet, edit);
            move_cell_refs(ast, sheet, &back);
        })
    }

    /// The move of a block, when both blocks lie on live sheets; a shift
    /// also needs one sheet, one axis, and every cell between the blocks.
    #[inline(never)]
    pub(crate) fn cell_move(
        &self,
        from: SheetHandle,
        source: Area,
        to: SheetHandle,
        landing: CellPos,
        shift: bool,
    ) -> Option<CellMove> {
        let edit = CellMove::new(from, source, to, landing, shift)?;
        if !(self.block_fits(from, source) && self.block_fits(to, edit.target)) {
            return None;
        }
        if shift {
            let first = source.first();
            let one_axis = from == to && (first.row == landing.row || first.col == landing.col);
            if !(one_axis && self.block_fits(from, span_of(source, edit.target))) {
                return None;
            }
        }
        let quoted = |handle: SheetHandle| {
            self.tabs
                .names()
                .get(handle.index())
                .is_some_and(|name| sheet_name_needs_quotes(name))
        };

        Some(CellMove {
            from_quoted: quoted(from),
            to_quoted: quoted(to),
            ..edit
        })
    }

    /// A local edit needs its cells loaded; one another client made moves unread cells unread.
    fn block_fits(&self, sheet: SheetHandle, block: Area) -> bool {
        let Some(data) = self
            .sheets
            .get(sheet.index())
            .filter(|_| self.tabs.is_live(sheet))
        else {
            return false;
        };
        let [(row, column), (last_row, last_column)] = [block.first(), block.last()].map(|cell| {
            (
                usize_from_u32(cell.row.index()),
                usize_from_u32(cell.col.index()),
            )
        });
        last_row < data.cells.row_count()
            && last_column < data.cells.n_cols()
            && (self.edit.writes_saved_cells()
                || data
                    .cells
                    .range_fully_loaded(row, column, last_row, last_column))
    }

    /// Both blocks count together, so that the move changes every cell or none.
    fn reserve_blocks(&mut self, edit: &CellMove, dirty_revision: Option<u64>) -> bool {
        let Some(revision) = dirty_revision else {
            return true;
        };

        let (source, target) = (DirtyRect::of(edit.source), DirtyRect::of(edit.target));
        let cells = &mut self.sheets[edit.from].cells;
        // Cells that move back empty the gap they leave; others keep what lies between.
        if edit.is_shift() && edit.target.first() < edit.source.first() {
            return cells.prepare_dirty_rects(&[source.union(target)], revision);
        }
        if edit.from == edit.to {
            return cells.prepare_dirty_rects(&[source, target], revision);
        }
        cells.prepare_dirty_rects(&[source], revision)
            && self.sheets[edit.to]
                .cells
                .prepare_dirty_rects(&[target], revision)
    }

    /// A deletion that shifts cells up (or left) by more than the block it
    /// moves empties the deleted cells the block does not land on.
    fn clear_shift_gap(&mut self, edit: &CellMove, revision: Option<u64>) {
        if !edit.is_shift() {
            return;
        }

        let axis = if edit.source.first().col == edit.target.first().col {
            Axis::Row
        } else {
            Axis::Column
        };
        let start = edit.target.lines(axis).last() + 1;
        let count = edit.source.lines(axis).first().saturating_sub(start);
        if let Some(gap) = Lines::new(axis, start, count) {
            self.clear_area(edit.from, edit.source.with_lines(gap), revision);
        }
    }

    fn clear_area(&mut self, sheet: SheetHandle, area: Area, revision: Option<u64>) {
        let (rows, columns) = (area.lines(Axis::Row), area.lines(Axis::Column));
        let first_row = usize_from_u32(rows.first());
        let mut empty = MovedColumn::blank(usize_from_u32(rows.count()));
        for column in columns.first()..=columns.last() {
            let at = RangeWriteAt {
                sheet,
                start: (first_row, usize_from_u32(column)),
                revision,
            };
            self.write_moved_column(at, &mut empty);
        }
    }

    /// The whole block is read before any cell is written, so that blocks can overlap.
    fn move_block_cells(&mut self, edit: &CellMove, revision: Option<u64>) {
        let (rows, columns) = (
            edit.source.lines(Axis::Row),
            edit.source.lines(Axis::Column),
        );
        let row_count = usize_from_u32(rows.count());
        let mut moved_columns = Vec::with_capacity(usize_from_u32(columns.count()));
        for column in columns.first()..=columns.last() {
            let mut moved = MovedColumn::with_capacity(row_count);
            for row in rows.first()..=rows.last() {
                self.read_cell_to_move(edit, (row, column), &mut moved);
            }
            moved_columns.push(moved);
        }

        let landing = edit.target.first();
        self.clear_area(edit.from, edit.source, revision);
        for (column, moved) in (landing.col.index()..).zip(&mut moved_columns) {
            let at = RangeWriteAt {
                sheet: edit.to,
                start: (usize_from_u32(landing.row.index()), usize_from_u32(column)),
                revision,
            };
            self.write_moved_column(at, moved);
        }
    }

    /// Read `cell` of the source block: its storage goes to the column's slots
    /// and, for a formula, its entry at the target to its sources.
    fn read_cell_to_move(&self, edit: &CellMove, cell: CellKey, moved_column: &mut MovedColumn) {
        let data = &self.sheets[edit.from];
        let (row, column) = (usize_from_u32(cell.0), usize_from_u32(cell.1));
        if !data.cells.is_loaded(row, column) {
            moved_column.push_unread();
            return;
        }
        let MovedColumn { slots, sources, .. } = moved_column;
        let index = data.cells.index(row, column);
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

        let (first, landing) = (edit.source.first(), edit.target.first());
        let target = (
            cell.0 - first.row.index() + landing.row.index(),
            cell.1 - first.col.index() + landing.col.index(),
        );
        let entry = data
            .formulas
            .get(cell, &self.formula_slots)
            .map(|entry| self.moved_entry(edit, entry, target));
        let Some(moved) = entry else {
            slots.push(StyledCell::empty(style));
            return;
        };
        slots.push(StyledCell::formula(style));
        sources.insert(target, moved);
    }

    /// The entry of a formula at `target` after the move, whose references
    /// moved already. One that changes sheet writes them as the target sheet
    /// reads them.
    fn moved_entry(&self, edit: &CellMove, entry: &FormulaEntry, target: CellKey) -> FormulaEntry {
        let names = self.written_names();
        let text = if edit.from == edit.to {
            entry.source(&names).into_owned()
        } else {
            entry.source_with(&names, |ast| rehome_refs(ast, edit))
        };
        self.parse_formula_entry(&text, edit.to, target.0, target.1)
    }
}
