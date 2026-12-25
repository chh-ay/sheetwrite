//! Changes after which cells are in other places, or that change the document beside
//! the cells. Each is made alone, because the changes after it are written in terms of
//! what it leaves.
//!
//! Names, tables and pivots follow here, but the undo doesn't bring back what they
//! lost: they aren't objects of the document yet, and their owner sends them again.

mod sorts_and_cuts;

use std::collections::BTreeMap;

use sheetwrite_base::{Area, Axis, CellPos, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{
    BlockError, BlockParts, BlockSize, CellBlockBuilder, CellOffset, CellSource, Change,
    ChangeRefusal, DocumentChanges, MadeBy, NewFormula, NoRoom, ObjectChanges, ScatteredCells,
    SheetArea, SheetId,
};

use super::linked_sheets::changes_linked_workbooks;
use super::made_changes::no_memory;
use super::undo_record::cell_at;
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::blocks::BLOCK_OK;
use crate::store::lost_formulas::{CellBefore, MoveLosses};
use crate::store::CellStore;

/// Whether the change is made alone, with [`CellStore::make_structural_part`].
pub(super) const fn is_structural(change: &Change) -> bool {
    match change {
        Change::Shift { .. }
        | Change::CutToSheet { .. }
        | Change::Permute(_)
        | Change::Document(_) => true,
        Change::Cells { .. }
        | Change::ScatteredCells { .. }
        | Change::ClearCells(_)
        | Change::Styles { .. } => false,
    }
}

/// Whether other cells are in the places of the sheet after the change.
pub(super) const fn moves_cells(change: &Change) -> bool {
    is_structural(change) && !matches!(change, Change::Document(_))
}

/// Whether sheets come, go or get another name, tabs or those of linked workbooks.
pub(super) fn changes_sheets(change: &Change) -> bool {
    matches!(change, Change::Document(changes)
        if !changes.tabs.is_empty() || changes_linked_workbooks(changes))
}

const fn is_cut(change: &Change) -> bool {
    matches!(
        change,
        Change::CutToSheet { .. }
            | Change::Shift {
                shift: Shift::Cut(_),
                ..
            }
    )
}

#[derive(Debug)]
pub(super) struct MadePart<'c, T> {
    pub(super) made: T,
    /// What is left of the list.
    pub(super) rest: &'c [Change],
}

/// Makes the next part of a list. A part is one structural change, or the changes of
/// cells up to the next one, which are all checked before the first.
///
/// When the document refuses a move, it is made together with the objects behind it: a
/// table can only be cut onto another one if that one goes. They aren't tried together
/// first, because the two can come from different edits. Then the move back would have to
/// fit objects that it has never seen.
pub(super) fn make_next<'c, T>(
    changes: &'c [Change],
    mut make: impl FnMut(&'c [Change]) -> Result<T, ChangeRefusal>,
) -> Result<MadePart<'c, T>, ChangeRefusal> {
    let cell_count = changes
        .iter()
        .take_while(|change| !is_structural(change))
        .count();
    let (part, rest) = changes.split_at(cell_count.max(1).min(changes.len()));

    match (make(part), changes) {
        (Err(ChangeRefusal::Document(_)), [moved, Change::Document(_), rest @ ..])
            if is_cut(moved) =>
        {
            let made = make(&changes[..2])?;
            Ok(MadePart { made, rest })
        }
        (made, _) => Ok(MadePart { made: made?, rest }),
    }
}

impl CellStore {
    /// Makes a part of [`make_next`] that begins with a structural change, or nothing.
    /// Returns what undoes it, in its order: the change back, then objects and cells
    /// that this doesn't restore.
    pub(super) fn make_structural_part(
        &mut self,
        part: &[Change],
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let nothing = DocumentChanges::default();
        let (change, behind) = match part {
            [change] => (change, &nothing),
            [change, Change::Document(behind)]
                if behind.tabs.is_empty() && behind.patches.is_empty() =>
            {
                (change, behind)
            }
            _ => return Err(ChangeRefusal::NotMadeHere),
        };
        if behind.settings.is_empty() {
            return self.make_structural_change(change, &behind.objects, made_by);
        }

        // Nothing may be refused any more once the cells are moved.
        let mut sheet_ids = behind.settings.iter().map(|(sheet_id, _)| sheet_id);
        if let Some(gone) = sheet_ids.find(|id| self.tabs.with_id(id).is_none()) {
            return Err(ChangeRefusal::NoSuchSheet(gone.clone()));
        }
        let move_back = self.make_structural_change(change, &behind.objects, made_by)?;
        let settings = DocumentChanges {
            settings: behind.settings.clone(),
            ..DocumentChanges::default()
        };

        // They name the lines where they are after the move, so they are undone first.
        let mut undo = self.make_document_change(&settings, made_by)?;
        undo.extend(move_back);
        Ok(undo)
    }

    fn make_structural_change(
        &mut self,
        change: &Change,
        behind: &ObjectChanges,
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        match change {
            Change::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => self.make_cut([sheet; 2], *cut, behind, made_by),
            Change::CutToSheet {
                source,
                target,
                cut,
            } => self.make_cut([source, target], *cut, behind, made_by),
            Change::Shift {
                sheet,
                shift: Shift::Lines(shift),
            } => self.make_line_shift(sheet, *shift, made_by),
            Change::Permute(sort) => self.make_sort(sort, made_by),
            Change::Document(changes) => self.make_document_change(changes, made_by),
            Change::Shift {
                shift: Shift::Part(_),
                ..
            }
            | Change::Cells { .. }
            | Change::ScatteredCells { .. }
            | Change::ClearCells(_)
            | Change::Styles { .. } => Err(ChangeRefusal::NotMadeHere),
        }
    }

    /// Notes every result of the sheets whose cells the change moves, for an edit that
    /// may be taken back.
    pub(super) fn note_results_before_move(&mut self, change: &Change) {
        let sheet_ids = match change {
            Change::Shift { sheet, .. } => vec![sheet],
            Change::CutToSheet { source, target, .. } => vec![source, target],
            Change::Permute(sort) => vec![sort.sheet_id()],
            Change::Document(_)
            | Change::Cells { .. }
            | Change::ScatteredCells { .. }
            | Change::ClearCells(_)
            | Change::Styles { .. } => Vec::new(),
        };

        for sheet in sheet_ids.into_iter().filter_map(|id| self.tabs.with_id(id)) {
            let places = self.places_with_results(sheet);
            self.sheets[sheet]
                .cells
                .note_all_results(places.into_iter());
        }
    }

    /// Formulas, and the cells that spills and pivots fill.
    fn places_with_results(&self, sheet: SheetHandle) -> Vec<(usize, usize)> {
        let data = &self.sheets[sheet];
        let formulas = data.formulas.iter(&self.formula_slots);
        let mut places: Vec<_> = formulas
            .map(|((row, column), _)| (usize_from_u32(row), usize_from_u32(column)))
            .collect();

        let pivots = self.pivots.as_deref().into_iter();
        let filled = pivots
            .flat_map(|registry| registry.output_ranges(sheet))
            .chain(data.spill.installed_ranges());
        for range in filled {
            let rows = range.anchor.0..=range.row_end;
            places.extend(rows.flat_map(|row| {
                (range.anchor.1..=range.col_end)
                    .map(move |column| (usize_from_u32(row), usize_from_u32(column)))
            }));
        }

        places
    }

    fn make_document_change(
        &mut self,
        changes: &DocumentChanges,
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        if !changes.tabs.is_empty() {
            return self.make_tab_changes(changes, made_by);
        }

        let undo = self
            .change_document(changes.clone(), made_by)
            .map_err(ChangeRefusal::Document)?;
        let lost = self.follow_linked_workbooks(&undo, &|_| (1, 1))?;

        let mut all = vec![Change::Document(undo)];
        all.extend(lost);
        Ok(all)
    }

    fn make_line_shift(
        &mut self,
        sheet_id: &SheetId,
        shift: LineShift,
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let mut undo = vec![Change::Shift {
            sheet: sheet_id.clone(),
            shift: Shift::Lines(shift.reversed()),
        }];
        match shift {
            LineShift::Insert(lines) => {
                self.check_lines(sheet_id, sheet, lines.axis(), lines.first())?;
                let Some(lost) = self.shift_lines(sheet, lines, true, made_by) else {
                    return Err(self.why_not_moved());
                };
                undo.extend(self.formulas_back(lost)?);
            }
            LineShift::Remove(lines) => {
                let removed = self.area_of_lines(sheet_id, sheet, lines)?;
                let cells = removed
                    .map(|area| {
                        let block = self.block_before(sheet, area, BlockParts::ContentAndStyles)?;
                        Ok(Change::Cells {
                            sheet: sheet_id.clone(),
                            first: area.first(),
                            block: Box::new(block),
                        })
                    })
                    .transpose()
                    .map_err(no_memory)?;
                let Some(lost) = self.shift_lines(sheet, lines, false, made_by) else {
                    return Err(self.why_not_moved());
                };
                undo.extend(cells);
                undo.extend(self.formulas_back(lost)?);
            }
            LineShift::Move(moved) => {
                self.area_of_lines(sheet_id, sheet, moved.from())?;
                self.area_of_lines(sheet_id, sheet, moved.landing())?;
                undo.extend(self.move_lines(sheet, moved, made_by)?);
            }
        }

        undo.extend(self.document_back());
        Ok(undo)
    }

    /// The objects and settings that the last move changed and that the move back
    /// doesn't restore.
    fn document_back(&mut self) -> Option<Change> {
        self.take_document_back().map(Change::Document)
    }

    fn move_lines(
        &mut self,
        sheet: SheetHandle,
        moved: LineMove,
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let from = moved.from();
        let is_columns = from.axis() == Axis::Column;
        let losses = self.move_losses(
            sheet.raw(),
            is_columns,
            from.first(),
            from.count(),
            moved.landing().first(),
        );

        let undo = self.formulas_before(&losses)?;

        let (first, count) = first_and_count(from);
        let to = usize_from_u32(moved.landing().first());
        let status = if is_columns {
            self.move_cols(sheet.raw(), first, count, to, made_by)
        } else {
            self.move_rows(sheet.raw(), first, count, to, made_by)
        };
        if status == BLOCK_OK {
            Ok(undo)
        } else {
            Err(self.why_not_moved())
        }
    }

    /// The formulas that a move back would leave different, as they are now.
    fn formulas_before(&self, losses: &MoveLosses) -> Result<Vec<Change>, ChangeRefusal> {
        let mut places: BTreeMap<u32, Vec<CellPos>> = BTreeMap::new();
        for &[handle, row, column] in losses.cells().as_chunks().0 {
            if let Some(cell) = cell_at(row, column) {
                places.entry(handle).or_default().push(cell);
            }
        }
        let mut undo = Vec::with_capacity(places.len());
        for (handle, lost) in places {
            let on_sheet = SheetHandle::from_raw(handle);
            let cells = self
                .scattered_before(on_sheet, lost, BlockParts::Content)
                .map_err(no_memory)?;
            if let Some(sheet_id) = self.tabs.id(on_sheet).cloned() {
                undo.push(Change::ScatteredCells {
                    sheet: sheet_id,
                    cells,
                });
            }
        }

        Ok(undo)
    }

    /// Formulas that the change back doesn't restore, as they were.
    fn formulas_back(&self, lost: Vec<CellBefore>) -> Result<Vec<Change>, ChangeRefusal> {
        let mut by_sheet: BTreeMap<u32, Vec<CellBefore>> = BTreeMap::new();
        for cell in lost {
            by_sheet.entry(cell.at.sheet.raw()).or_default().push(cell);
        }

        let mut changes = Vec::with_capacity(by_sheet.len());
        for (sheet, cells) in by_sheet {
            // Nobody can undo an edit on a sheet that is gone.
            if let Some(sheet_id) = self.tabs.id(SheetHandle::from_raw(sheet)) {
                changes.push(Change::ScatteredCells {
                    sheet: sheet_id.clone(),
                    cells: scattered_formulas(&cells).map_err(no_memory)?,
                });
            }
        }

        Ok(changes)
    }

    /// Lines can be inserted at `first`, at most right behind the last one.
    fn check_lines(
        &self,
        sheet_id: &SheetId,
        sheet: SheetHandle,
        axis: Axis,
        first: u32,
    ) -> Result<(), ChangeRefusal> {
        if first == 0 {
            return Ok(());
        }

        let before = Lines::new(axis, first - 1, 1).ok_or(ChangeRefusal::NotMadeHere)?;
        self.area_of_lines(sheet_id, sheet, before).map(|_| ())
    }

    /// The cells of whole lines, when the sheet has all of them. `None` for the rows of a
    /// sheet without columns, or the other way round: they can be removed, too.
    fn area_of_lines(
        &self,
        sheet_id: &SheetId,
        sheet: SheetHandle,
        lines: Lines,
    ) -> Result<Option<Area>, ChangeRefusal> {
        let cells = &self.sheets[sheet].cells;
        let (length, across) = match lines.axis() {
            Axis::Row => (cells.row_count(), cells.n_cols()),
            Axis::Column => (cells.n_cols(), cells.row_count()),
        };
        let last_across = u32_from_usize(across.max(1) - 1);
        let corners = match lines.axis() {
            Axis::Row => ((lines.first(), 0), (lines.last(), last_across)),
            Axis::Column => ((0, lines.first()), (last_across, lines.last())),
        };
        let area = area_between(corners.0, corners.1).ok_or(ChangeRefusal::NotMadeHere)?;

        if usize_from_u32(lines.last()) < length {
            Ok((across > 0).then_some(area))
        } else {
            Err(ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            }))
        }
    }

    /// Called when a move changed nothing.
    fn why_not_moved(&mut self) -> ChangeRefusal {
        self.take_objects_refusal().map_or(
            ChangeRefusal::NoRoom(NoRoom::Memory),
            ChangeRefusal::Document,
        )
    }
}

const fn first_and_count(lines: Lines) -> (usize, usize) {
    (usize_from_u32(lines.first()), usize_from_u32(lines.count()))
}

fn scattered_formulas(cells: &[CellBefore]) -> Result<ScatteredCells, BlockError> {
    let row_count = u32::try_from(cells.len()).ok();
    let size = row_count.and_then(|count| BlockSize::new(count, 1));
    let mut block = CellBlockBuilder::new(size.ok_or(BlockError::TooLarge)?, BlockParts::Content)?;
    let mut places = Vec::with_capacity(cells.len());

    for (row, cell) in (0..).zip(cells) {
        let text = block.add_text(&cell.source)?;
        let formula = block.add_formula(NewFormula {
            text,
            held_spill: None,
            saved: None,
        })?;
        block.set_content(CellOffset { row, column: 0 }, CellSource::Formula(formula))?;

        let (sheet_row, sheet_column) = cell.at.local();
        places.extend(cell_at(sheet_row, sheet_column));
    }

    ScatteredCells::new(places, block.finish()).ok_or(BlockError::TooLarge)
}

#[cfg(test)]
mod carried_tests;
#[cfg(test)]
mod exact_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod with_objects_tests;
