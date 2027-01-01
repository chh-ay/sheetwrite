//! Moves, after which cells are in other places, and changes of the document beside the
//! cells.
//!
//! Names, tables and pivots follow a move here, but its undo doesn't bring back what they
//! lost: they aren't objects of the document yet, and their owner sends them again.

mod pushed_cells;
mod sorts_and_cuts;

use std::borrow::Cow;
use std::collections::BTreeMap;

use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, Axis, CellPos, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{
    BlockError, BlockParts, BlockSize, CellBlockBuilder, CellChange, CellOffset, CellSource,
    ChangeRefusal, DocumentChanges, EditPart, InPlaceChange, MadeBy, MoveChange, MovePart,
    NewFormula, NoRoom, ObjectChanges, ObjectKey, ScatteredCells, SheetId,
};

use crate::cell_area::{area_between, cell_at};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::lost_formulas::{CellBefore, MoveLosses};
use crate::store::objects::REFUSED_BY_OBJECT;
use crate::store::tables::WithoutTable;
use crate::store::{CellStore, BLOCK_RESOURCE_LIMIT};

const fn is_cut(moved: &MoveChange) -> bool {
    matches!(
        moved,
        MoveChange::CutToSheet { .. }
            | MoveChange::Shift {
                shift: Shift::Cut(_),
                ..
            }
    )
}

pub(super) struct MadeMove<'p> {
    /// The move back, with what it doesn't restore behind it.
    pub(super) back: MovePart,
    /// What still has to be made behind the move.
    pub(super) left: Cow<'p, [InPlaceChange]>,
    /// The objects that came together with it. Their cells come behind it.
    pub(super) arrived: Vec<ObjectKey>,
}

/// A move back that brings back everything by itself.
pub(super) const fn back_by(moved: MoveChange) -> MovePart {
    MovePart {
        before: Vec::new(),
        moved,
        after: Vec::new(),
    }
}

impl CellStore {
    /// Makes only the move of the part.
    ///
    /// When the document refuses a cut, it is made together with the objects that come or go
    /// behind it: a table can only be cut onto another one if that one goes. Objects that only
    /// change are there either way, so their new fields still follow.
    pub(super) fn make_move_of<'p>(
        &mut self,
        part: &'p MovePart,
        made_by: MadeBy,
    ) -> Result<MadeMove<'p>, ChangeRefusal> {
        let alone = self.make_move(&part.moved, &ObjectChanges::default(), made_by);
        match (alone, part.after.as_slice()) {
            (
                Err(ChangeRefusal::Document(_)),
                [InPlaceChange::Objects(behind) | InPlaceChange::FollowedObjects(behind), left @ ..],
            ) if is_cut(&part.moved) && behind.tabs.is_empty() && behind.settings.is_empty() => {
                let back = self.make_move(&part.moved, &behind.objects, made_by)?;
                let patches = DocumentChanges {
                    patches: behind.patches.clone(),
                    ..DocumentChanges::default()
                };
                let changed =
                    (!patches.is_empty()).then_some(InPlaceChange::FollowedObjects(patches));
                let after_the_move = changed.into_iter().chain(left.iter().cloned());
                let arrived = behind.objects.iter().filter(|(_, own)| own.is_some());
                Ok(MadeMove {
                    back,
                    left: after_the_move.collect(),
                    arrived: arrived.map(|(key, _)| key.clone()).collect(),
                })
            }
            (made, left) => Ok(MadeMove {
                back: made?,
                left: Cow::Borrowed(left),
                arrived: Vec::new(),
            }),
        }
    }

    /// Only a cut takes `behind`.
    fn make_move(
        &mut self,
        moved: &MoveChange,
        behind: &ObjectChanges,
        made_by: MadeBy,
    ) -> Result<MovePart, ChangeRefusal> {
        match moved {
            MoveChange::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => self.make_cut(sheet, sheet, *cut, behind, made_by),
            MoveChange::CutToSheet {
                source,
                target,
                cut,
            } => self.make_cut(source, target, *cut, behind, made_by),
            MoveChange::Shift {
                sheet,
                shift: Shift::Lines(shift),
            } => self.make_line_shift(sheet, *shift, made_by),
            MoveChange::Shift {
                sheet,
                shift: Shift::Part(part),
            } => self.make_part_shift(sheet, *part, made_by),
            MoveChange::Permute(sort) => self.make_sort(sort, made_by),
        }
    }

    /// Writes what making a part gave. The part is made, so this can't be refused.
    pub(super) fn write_part_back(&mut self, back: &EditPart) {
        match back {
            EditPart::InPlace(changes) => {
                self.write_in_place_back(changes, WithoutTable::ItsCells);
            }
            EditPart::Move(part) => {
                self.write_in_place_back(&part.before, WithoutTable::Nothing);
                let made = self.make_move_of(part, MadeBy::TakingBack);
                let left = match made {
                    Ok(own) => own.left,
                    Err(refusal) => unreachable!("a move that was made goes back: {refusal:?}"),
                };
                self.write_in_place_back(&left, WithoutTable::Nothing);
            }
        }
    }

    fn write_in_place_back(&mut self, changes: &[InPlaceChange], without: WithoutTable) {
        for change in changes {
            match change {
                InPlaceChange::Cells(cells) => self.write_cells_back(cells),
                InPlaceChange::Objects(objects) | InPlaceChange::FollowedObjects(objects) => {
                    let made = self.make_document_change(objects, MadeBy::TakingBack, without);
                    assert!(made.is_ok(), "objects that were there come back: {made:?}");
                }
            }
        }
    }

    /// Notes every result of the sheets whose cells the change moves, for an edit that
    /// may be taken back.
    pub(super) fn note_results_before_move(&mut self, moved: &MoveChange) {
        for sheet in self.sheets_of_move(moved) {
            let places = self.places_with_results(sheet);
            self.sheets[sheet]
                .cells
                .note_all_results(places.into_iter());
        }
    }

    fn sheets_of_move(&self, moved: &MoveChange) -> Vec<SheetHandle> {
        let sheet_ids = match moved {
            MoveChange::Shift { sheet, .. } => vec![sheet],
            MoveChange::CutToSheet { source, target, .. } => vec![source, target],
            MoveChange::Permute(sort) => vec![sort.sheet_id()],
        };
        let sheets = sheet_ids.into_iter();
        sheets.filter_map(|id| self.tabs.with_id(id)).collect()
    }

    /// The sheets of a move on which no cell waits to be saved, so none does after a move
    /// that the server has made.
    pub(super) fn saved_sheets_of(&self, moved: &MoveChange) -> Vec<SheetHandle> {
        let mut sheets = self.sheets_of_move(moved);
        sheets.retain(|&sheet| {
            let cells = &self.sheets[sheet].cells;
            cells.has_unsaved_marks() && cells.unsaved_places().next().is_none()
        });
        sheets
    }

    pub(super) fn mark_sheets_saved(&mut self, sheets: &[SheetHandle]) {
        for &sheet in sheets {
            let cells = &mut self.sheets[sheet].cells;
            let moved: Vec<_> = cells.unsaved_places().collect();
            cells.mark_saved(moved);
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

    /// Returns what takes it back: the objects first, then the formulas that they don't
    /// restore.
    pub(super) fn make_document_change(
        &mut self,
        changes: &DocumentChanges,
        made_by: MadeBy,
        without: WithoutTable,
    ) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        if !changes.tabs.is_empty() {
            return Err(ChangeRefusal::NotMadeHere);
        }

        let undo = self
            .change_document(changes.clone(), made_by, without)
            .map_err(ChangeRefusal::Document)?;
        let mut back = vec![undo.changes.into()];
        back.extend(self.formulas_back(undo.lost_formulas)?);
        Ok(back)
    }

    /// Formulas that the change back doesn't restore, as they were.
    fn formulas_back(&self, lost: Vec<CellBefore>) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let mut by_sheet: BTreeMap<u32, Vec<CellBefore>> = BTreeMap::new();
        for cell in lost {
            by_sheet.entry(cell.at.sheet.raw()).or_default().push(cell);
        }

        let mut changes = Vec::with_capacity(by_sheet.len());
        for (sheet, cells) in by_sheet {
            // Nobody can undo an edit on a sheet that is gone.
            if let Some(sheet_id) = self.tabs.id(SheetHandle::from_raw(sheet)) {
                changes.push(InPlaceChange::Cells(CellChange::FollowedFormulas {
                    sheet: sheet_id.clone(),
                    cells: scattered_formulas(&cells)?,
                }));
            }
        }
        Ok(changes)
    }

    fn make_line_shift(
        &mut self,
        sheet_id: &SheetId,
        shift: LineShift,
        made_by: MadeBy,
    ) -> Result<MovePart, ChangeRefusal> {
        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let mut back = back_by(MoveChange::Shift {
            sheet: sheet_id.clone(),
            shift: Shift::Lines(shift.reversed()),
        });
        // Everything the way back needs is kept before the first line moves, because a
        // move that has begun can't fail.
        match shift {
            LineShift::Insert(lines) => {
                self.check_lines(sheet_id, sheet, lines.axis(), lines.first())?;
                self.check_room_for_lines(sheet, lines)?;
            }
            LineShift::Remove(lines) => {
                let removed = self.area_of_lines(sheet_id, sheet, lines)?;
                let cells = removed
                    .map(|area| self.area_before(sheet_id, sheet, area))
                    .transpose()?;
                back.after.extend(cells.map(InPlaceChange::from));
            }
            LineShift::Move(moved) => {
                self.area_of_lines(sheet_id, sheet, moved.from())?;
                self.area_of_lines(sheet_id, sheet, moved.landing())?;
            }
        }
        let losses = self.shift_losses(sheet, shift);
        back.after.extend(self.formulas_before(&losses)?);

        let (lines, is_insert) = match shift {
            LineShift::Insert(lines) => (lines, true),
            LineShift::Remove(lines) => (lines, false),
            LineShift::Move(moved) => {
                let status = self.move_lines(sheet, moved, made_by);
                return self.finish_move(status, back);
            }
        };
        let kept: FxHashSet<[u32; 3]> = losses.cells().as_chunks().0.iter().copied().collect();
        let is_new = |cell: &CellBefore| {
            let (row, column) = cell.at.local();
            !kept.contains(&[cell.at.sheet.raw(), row, column])
        };
        let moved = self
            .shift_lines(sheet, lines, is_insert, made_by)
            .map(|lost| lost.into_iter().filter(is_new).collect());
        self.finish_with_lost(moved, back)
    }

    /// What the move back doesn't restore of the objects that the last move changed.
    fn objects_back(&mut self) -> Option<InPlaceChange> {
        let changes = self.take_moved_objects()?.into_way_back();
        (!changes.is_empty()).then_some(InPlaceChange::FollowedObjects(changes))
    }

    fn move_lines(&mut self, sheet: SheetHandle, moved: LineMove, made_by: MadeBy) -> u32 {
        let from = moved.from();
        let (first, count) = first_and_count(from);
        let to = usize_from_u32(moved.landing().first());

        match from.axis() {
            Axis::Column => self.move_cols(sheet.raw(), first, count, to, made_by),
            Axis::Row => self.move_rows(sheet.raw(), first, count, to, made_by),
        }
    }

    /// The formulas that a move back would leave different, as they are now.
    fn formulas_before(&self, losses: &MoveLosses) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let mut places: BTreeMap<u32, Vec<CellPos>> = BTreeMap::new();
        for &[handle, row, column] in losses.cells().as_chunks().0 {
            if let Some(cell) = cell_at(row, column) {
                places.entry(handle).or_default().push(cell);
            }
        }
        let mut undo = Vec::with_capacity(places.len());
        for (handle, lost) in places {
            let on_sheet = SheetHandle::from_raw(handle);
            let cells = self.scattered_before(on_sheet, lost, BlockParts::Content)?;
            if let Some(sheet_id) = self.tabs.id(on_sheet).cloned() {
                undo.push(InPlaceChange::Cells(CellChange::FollowedFormulas {
                    sheet: sheet_id,
                    cells,
                }));
            }
        }

        Ok(undo)
    }

    /// Gives the sheet the lines before `first`, where others are inserted.
    fn check_lines(
        &mut self,
        sheet_id: &SheetId,
        sheet: SheetHandle,
        axis: Axis,
        first: u32,
    ) -> Result<(), ChangeRefusal> {
        if first == 0 {
            return Ok(());
        }

        let before = Lines::new(axis, first - 1, 1)
            .ok_or(ChangeRefusal::Fault("the line before an insert"))?;
        self.area_of_lines(sheet_id, sheet, before).map(|_| ())
    }

    /// Whoever plans an insert lets blank lines fall off a full sheet first. Somebody else
    /// can't know which ones are blank here.
    fn check_room_for_lines(&self, sheet: SheetHandle, new: Lines) -> Result<(), ChangeRefusal> {
        let cells = &self.sheets[sheet].cells;
        let (last_row, last_column) = (cells.row_count().max(1) - 1, cells.n_cols().max(1) - 1);
        let count = usize_from_u32(new.count());
        let last = match new.axis() {
            Axis::Row => (cells.row_count() + count - 1, last_column),
            Axis::Column => (last_row, cells.n_cols() + count - 1),
        };

        self.size_to_hold(sheet, last)
            .map(drop)
            .map_err(ChangeRefusal::NoRoom)
    }

    /// The cells of whole lines, for which the sheet makes room. `None` for the rows of a
    /// sheet without columns, or the other way round: they can be removed, too.
    fn area_of_lines(
        &mut self,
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
        let area = area_between(corners.0, corners.1)
            .ok_or(ChangeRefusal::Fault("the cells of whole lines"))?;

        if usize_from_u32(lines.last()) >= length {
            self.sheet_with(sheet_id, area)?;
        }
        Ok((across > 0).then_some(area))
    }

    /// What the status of a move says that changed nothing.
    fn why_not_moved(&mut self, status: u32) -> ChangeRefusal {
        match (status, self.take_objects_refusal()) {
            (REFUSED_BY_OBJECT, Some(refusal)) => ChangeRefusal::Document(refusal),
            (BLOCK_RESOURCE_LIMIT, _) => ChangeRefusal::NoRoom(NoRoom::Memory),
            _ => ChangeRefusal::Fault("a move that was checked"),
        }
    }
}

const fn first_and_count(lines: Lines) -> (usize, usize) {
    (usize_from_u32(lines.first()), usize_from_u32(lines.count()))
}

#[cfg(test)]
mod carried_tests;
#[cfg(test)]
mod exact_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod with_objects_tests;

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
