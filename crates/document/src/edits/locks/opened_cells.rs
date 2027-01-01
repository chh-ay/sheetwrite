//! Whether an edit or its undo opens cells that are closed. The workbook only takes [`Compared`]
//! changes, and only this module gives them, so nothing is made without asking.
//!
//! A lock can read cells on another sheet, and through other formulas. So what it says is
//! compared before and after, instead of looking for what it reads.

use sheetwrite_base::{Area, Axis, Lines, Shift};

use crate::area_index::AreaIndex;
use crate::change::edit_part::{EditPart, InPlaceChange};
use crate::change::{on_sheet, Change, ChangeRefusal, MoveChange};
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::locks::allowed_change::{AllowedChange, AllowedUndo};
use crate::edits::locks::closed_cells::{
    closed_cells, closed_ranges, lock_of_each_cell, Asked, LockOfEachCell,
};
use crate::edits::problems::{change_problem, opened_cells_problem};
use crate::edits::workbook::{EditableWorkbook, EditedSheet, ProtectedWorkbook, UndoableWorkbook};
use crate::formula::EndFromCell;
use crate::ids::SheetId;
use crate::problem::Problem;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::undo_step::each_place_after;
use crate::undo_step::when_made::WhenMade;
use crate::undo_steps::others_cells::OthersCells;

/// What is made while the locks are compared.
#[derive(Debug)]
pub struct Compared<T>(T);

impl<T> Compared<T> {
    #[must_use]
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// Makes the parts of one edit, and compares the locks once they are all made: a part alone could
/// open a cell for the next one. When an edit is refused, its parts can be made all the same, so
/// the workbook has to be taken back.
///
/// Nearly always empty, and then as small as it can be: every edit passes it on.
#[derive(Default)]
pub(in crate::edits) struct LocksOfEdit(Option<Box<ClosedCellsKept>>);

impl LocksOfEdit {
    pub(in crate::edits) const fn is_waiting(&self) -> bool {
        self.0.is_some()
    }

    /// Others follow, and nobody knows them yet.
    pub(in crate::edits) fn make_part(
        &mut self,
        changes: Vec<AllowedChange>,
        workbook: &mut dyn EditableWorkbook,
        given: &Permissions,
    ) -> Result<(), Box<Problem>> {
        if self.0.is_none() {
            self.0 = Some(Box::new(ClosedCellsKept::now(
                workbook,
                &Asked::for_edit(given),
            )));
        }
        self.make(changes, workbook)
    }

    pub(in crate::edits) fn make_last(
        mut self,
        changes: Vec<AllowedChange>,
        workbook: &mut dyn EditableWorkbook,
        given: &Permissions,
    ) -> Result<(), Box<Problem>> {
        let asked = Asked::for_edit(given);
        let is_open = self.is_waiting() || !workbook.closes_cells();
        let is_harmless = || {
            !change_what_formulas_read(&changes)
                && are_harmless(&moves_of(&changes), workbook, &asked)
        };
        if !is_open && !is_harmless() {
            self.0 = Some(Box::new(ClosedCellsKept::now(workbook, &asked)));
        }
        self.make(changes, workbook)?;
        if let Some(kept) = self.0 {
            let closed = kept.closed_since(workbook, &asked)?;
            workbook.note_closed_by_own_move(&closed);
        }
        Ok(())
    }

    fn make(
        &mut self,
        changes: Vec<AllowedChange>,
        workbook: &mut dyn EditableWorkbook,
    ) -> Result<(), Box<Problem>> {
        if changes.is_empty() {
            return Ok(());
        }
        if let Some(kept) = &mut self.0 {
            kept.follow(&moves_of(&changes));
            kept.can_open |= change_what_formulas_read(&changes);
        }
        let made = workbook.make(Compared(changes));
        made.map_err(|refusal| Box::new(change_problem(refusal)))
    }
}

fn moves_of(changes: &[AllowedChange]) -> Vec<&MoveChange> {
    let moves = changes.iter().filter_map(|allowed| match allowed.change() {
        Change::Move(moved) => Some(moved),
        Change::Cells(_) | Change::Document(_) => None,
    });
    moves.collect()
}

fn change_what_formulas_read(changes: &[AllowedChange]) -> bool {
    changes.iter().any(|allowed| match allowed.change() {
        Change::Document(changes) => changes.changes_what_formulas_read(),
        Change::Cells(_) | Change::Move(_) => false,
    })
}

/// The same for the parts of an undo. Moves that follow each other are compared together, because
/// one edit can have made them.
#[derive(Default)]
pub(in crate::edits) struct LocksOfUndo {
    kept: Option<ClosedCellsKept>,
    /// What the edits that are undone had closed themselves, where it is now. It may open again.
    own: Vec<SheetArea>,
}

impl LocksOfUndo {
    /// To be called for each part, before it is made.
    pub(in crate::edits) fn reach(&mut self, when_made: &WhenMade) {
        let closed = when_made.closed_by_own_move();
        if let Some(kept) = &mut self.kept {
            kept.forget(&closed);
        }
        let own = std::mem::take(&mut self.own).into_iter();
        self.own = in_order(own.chain(closed));
    }

    /// Says when the moves before this part have opened a cell. Then the workbook has to be
    /// taken back.
    #[inline(never)]
    pub(in crate::edits) fn make(
        &mut self,
        part: AllowedUndo,
        workbook: &mut impl UndoableWorkbook,
        given: &Permissions,
    ) -> Result<Option<Problem>, ChangeRefusal> {
        if let EditPart::Move(own) = part.part() {
            let asked = Asked::for_edit(given);
            let moves = [&own.moved];
            let is_open = self.kept.is_some() || !workbook.closes_cells();
            if !is_open && !are_harmless(&moves, workbook, &asked) {
                let mut kept = ClosedCellsKept::now(workbook, &asked);
                kept.forget(&self.own);
                self.kept = Some(kept);
            }
            let own_after = each_place_after(&moves, self.own.clone());
            if let Some(kept) = &mut self.kept {
                kept.follow(&moves);
                // They are closed, too, whoever did it.
                kept.can_open |= own_after != self.own;
            }
            self.own = own_after;
        } else {
            if let Some(problem) = self.finish(workbook, given) {
                return Ok(Some(problem));
            }
            let mut objects = part.part().in_place().filter_map(InPlaceChange::as_objects);
            if workbook.closes_cells() && objects.any(DocumentChanges::changes_what_formulas_read) {
                let mut kept = ClosedCellsKept::now(workbook, &Asked::for_edit(given));
                kept.forget(&self.own);
                kept.can_open = true;
                self.kept = Some(kept);
            }
        }
        workbook.make_undo(Compared(part))?;
        Ok(None)
    }

    /// The same for the last parts, when all are made.
    pub(in crate::edits) fn finish(
        &mut self,
        workbook: &mut impl UndoableWorkbook,
        given: &Permissions,
    ) -> Option<Problem> {
        let kept = self.kept.take()?;
        match kept.closed_since(workbook, &Asked::for_edit(given)) {
            Ok(closed) => {
                workbook.note_closed_by_own_move(&closed);
                None
            }
            Err(problem) => Some(*problem),
        }
    }
}

/// The cells that were closed before the first move, each where it is now.
struct ClosedCellsKept {
    /// With a protected range, or protected as a whole.
    sheets: Vec<EditedSheet>,
    /// Closed by ranges. No other cells can open.
    in_ranges: Vec<SheetArea>,
    /// Locked by a protected sheet. They stay locked wherever they go.
    on_sheets: Vec<SheetArea>,
    /// Whether a closed cell has another place, or a name or a table has changed. If not, the
    /// edit changed only cells that this person may write, and whoever may write what a lock
    /// reads may open it.
    can_open: bool,
}

impl ClosedCellsKept {
    fn now(workbook: &dyn ProtectedWorkbook, asked: &Asked<'_>) -> Self {
        let sheets = workbook.sheets_with_locks();
        let closed = sheets
            .iter()
            .flat_map(|sheet| closed_on(sheet, workbook, asked));
        let in_ranges = in_order(closed);
        let protected = sheets
            .iter()
            .filter(|sheet| workbook.sheet_protection(&sheet.sheet_id).is_some());
        let locked = protected.flat_map(|sheet| {
            let whole = on_sheet(&sheet.sheet_id, sheet.whole);
            let areas = workbook.locked_by_format(&whole).into_iter();
            areas.map(|area| on_sheet(&sheet.sheet_id, area))
        });
        let on_sheets = in_order(locked);
        Self {
            sheets,
            in_ranges,
            on_sheets,
            can_open: false,
        }
    }

    fn follow(&mut self, moves: &[&MoveChange]) {
        for cells in [&mut self.in_ranges, &mut self.on_sheets] {
            let after = each_place_after(moves, cells.clone());
            self.can_open |= after != *cells;
            *cells = after;
        }
    }

    fn forget(&mut self, cells: &[SheetArea]) {
        if !cells.is_empty() {
            self.in_ranges = without(&self.in_ranges, cells);
        }
    }

    /// The cells that closed meanwhile, or the problem when one has opened. Everything is
    /// calculated again by now.
    fn closed_since(
        &self,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Vec<SheetArea>, Box<Problem>> {
        let now = self
            .sheets
            .iter()
            .flat_map(|sheet| closed_on(sheet, workbook, asked));
        let closed = in_order(now);
        if self.can_open {
            let opened = without(&self.in_ranges, &closed);
            let problem = self.sheets.iter().find_map(|sheet| {
                let own = opened
                    .iter()
                    .filter(|cells| cells.sheet_id == sheet.sheet_id);
                let areas: Vec<Area> = own.map(|cells| cells.area).collect();
                opened_cells_problem(sheet, &areas)
            });
            if let Some(found) = problem {
                return Err(Box::new(found));
            }
        }
        Ok(without(&closed, &self.in_ranges))
    }
}

/// As [`each_place_after`] gives them.
fn in_order(cells: impl Iterator<Item = SheetArea>) -> Vec<SheetArea> {
    cells.collect::<OthersCells>().areas()
}

fn without(cells: &[SheetArea], others: &[SheetArea]) -> Vec<SheetArea> {
    let mut on_sheets: Vec<(&SheetId, AreaIndex)> = Vec::new();
    for SheetArea { sheet_id, .. } in others {
        if !on_sheets.iter().any(|(known, _)| *known == sheet_id) {
            let own = others.iter().filter(|other| other.sheet_id == *sheet_id);
            on_sheets.push((sheet_id, own.map(|other| other.area).collect()));
        }
    }
    let left = cells.iter().flat_map(|own| {
        let index = on_sheets.iter().find(|(known, _)| **known == own.sheet_id);
        let met = index
            .into_iter()
            .flat_map(|(_, areas)| areas.meeting(own.area));
        let rest = own.area.without_all(&met.collect::<Vec<_>>()).into_iter();
        rest.map(|area| on_sheet(&own.sheet_id, area))
    });
    left.collect()
}

/// Whether every lock surely says the same after these moves. Else the locks are compared.
fn are_harmless(
    moves: &[&MoveChange],
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> bool {
    if moves.is_empty() {
        return true;
    }
    let sheets = workbook.sheets_with_locks();
    let of_ranges = sheets.iter().flat_map(|sheet| {
        let ranges = closed_ranges(workbook, asked, &sheet.sheet_id, &[sheet.whole]).into_iter();
        ranges.map(|range| read_along(&range, &sheet.sheet_id, moves, workbook))
    });
    let read: Option<Vec<_>> = of_ranges.collect();
    // Asked once for all ranges: each of them can have a row of its own.
    read.is_some_and(|areas| !workbook.has_calculated_cells(&areas.concat()))
}

/// The cells that have to hold plain values, so that the lock surely says the same for each cell
/// after these moves. `None` when nothing proves that, and then the locks are compared. It is
/// proven when the lock reads only the row of its cell, on its own sheet, and each move is one of
/// these:
///
/// - **Whole rows come, go or move.** All that the lock reads goes with its cell. Columns aren't
///   here: a reference over several of them grows or shrinks.
/// - **Rows are sorted** together with the range and all that it reads, or beside both.
/// - **Cells move on other sheets.**
fn read_along(
    range: &ProtectedRange,
    sheet_id: &SheetId,
    moves: &[&MoveChange],
    workbook: &dyn ProtectedWorkbook,
) -> Option<Vec<SheetArea>> {
    let Ok(LockOfEachCell { references, .. }) = lock_of_each_cell(workbook, range) else {
        // The whole range is closed, before and after.
        return Some(Vec::new());
    };

    let own = range.areas.as_slice();
    let mut read = Vec::new();
    for reference in references {
        let is_elsewhere = reference.sheet_id.as_ref().is_some_and(|id| id != sheet_id);
        let is_beside = reference.rows.map(EndFromCell::distance) == [Some(0); 2];
        if is_elsewhere || !is_beside {
            return None;
        }
        for area in own {
            // The last cell can read another column than the first one.
            let [first, last] =
                [area.first(), area.last()].map(|cell| reference.seen_from(cell).columns);
            let columns = Lines::between(Axis::Column, first.first.line, last.last.line)?;
            read.push(area.with_lines(columns));
        }
    }

    let areas = own.iter().chain(&read);
    let columns: Vec<Lines> = areas.map(|area| area.lines(Axis::Column)).collect();
    let is_proven = moves.iter().all(|moved| match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Lines(lines),
        } => sheet != sheet_id || lines.axis() == Axis::Row,
        MoveChange::Shift { sheet, .. } => sheet != sheet_id,
        MoveChange::CutToSheet { source, target, .. } => ![source, target].contains(&sheet_id),
        MoveChange::Permute(sort) => {
            sort.sheet_id() != sheet_id || goes_or_stays(&columns, sort.columns())
        }
    });
    let cells = read.into_iter().map(|area| on_sheet(sheet_id, area));
    is_proven.then(|| cells.collect())
}

/// Whether all of these columns are among the sorted ones, or none is.
fn goes_or_stays(columns: &[Lines], sorted: &[Lines]) -> bool {
    let meets = |own: &Lines| sorted.iter().any(|lines| lines.meets(*own));
    let covers = |own: &Lines| sorted.iter().any(|lines| lines.covers(*own));
    columns.iter().all(covers) || !columns.iter().any(meets)
}

fn closed_on(
    sheet: &EditedSheet,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<SheetArea> {
    let sheet_id = &sheet.sheet_id;
    let ranges = closed_ranges(workbook, asked, sheet_id, &[sheet.whole]);
    let closed = ranges
        .iter()
        .flat_map(|range| closed_cells(workbook, sheet_id, range, &[sheet.whole], asked));
    closed.map(|cells| on_sheet(sheet_id, cells.area)).collect()
}
