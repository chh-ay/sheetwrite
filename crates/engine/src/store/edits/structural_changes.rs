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

use super::made_changes::no_memory;
use super::undo_record::cell_at;
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::blocks::BLOCK_OK;
use crate::store::lost_formulas::{CellBefore, MoveLosses};
use crate::store::objects::WithMove;
use crate::store::CellStore;

/// Whether the change is made alone, with [`CellStore::make_structural_change`].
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

/// Whether objects that change right behind this one are checked together with it.
/// Inserted and removed lines never bring objects onto each other, and a sheet with many
/// objects would pay for all of them.
const fn takes_objects_along(change: &Change) -> bool {
    match change {
        Change::Shift { shift, .. } => !matches!(
            shift,
            Shift::Lines(LineShift::Insert(_) | LineShift::Remove(_))
        ),
        Change::CutToSheet { .. } | Change::Permute(_) => true,
        Change::Document(_)
        | Change::Cells { .. }
        | Change::ScatteredCells { .. }
        | Change::ClearCells(_)
        | Change::Styles { .. } => false,
    }
}

/// The parts that are made one after the other: changes of cells that are all checked
/// before the first one, or one structural change, perhaps with the objects behind it.
pub(super) fn parts(changes: &[Change]) -> impl Iterator<Item = &[Change]> {
    changes.chunk_by(|left, right| {
        let are_cells = !is_structural(left) && !is_structural(right);
        are_cells || (takes_objects_along(left) && matches!(right, Change::Document(_)))
    })
}

const fn only_objects(changes: &DocumentChanges) -> Result<&ObjectChanges, ChangeRefusal> {
    if changes.tabs.is_empty() && changes.settings.is_empty() {
        Ok(&changes.objects)
    } else {
        Err(ChangeRefusal::NotMadeHere)
    }
}

impl CellStore {
    /// Makes one of the [`parts`] that begins with a structural change, or nothing.
    /// Returns what undoes it, in its order: the change back, then objects and cells
    /// that this doesn't restore.
    pub(super) fn make_structural_part(
        &mut self,
        part: &[Change],
        brings_back: bool,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let (change, behind) = match part {
            [change] => (change, None),
            [change, Change::Document(behind)] => (change, Some(only_objects(behind)?)),
            _ => return Err(ChangeRefusal::NotMadeHere),
        };

        let with_move = WithMove {
            objects: behind.cloned().unwrap_or_default(),
            brings_back,
            by_peer: false,
        };
        self.make_structural_change(change, with_move)
    }

    fn make_structural_change(
        &mut self,
        change: &Change,
        with_move: WithMove,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        match change {
            Change::Shift {
                sheet,
                shift: Shift::Lines(shift),
            } => self.make_line_shift(sheet, *shift, with_move),
            Change::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => self.make_cut(sheet, sheet, *cut, with_move),
            Change::CutToSheet {
                source,
                target,
                cut,
            } => self.make_cut(source, target, *cut, with_move),
            Change::Permute(sort) => self.make_sort(sort, with_move),
            Change::Document(changes) => self.make_document_change(changes),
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
    ) -> Result<Vec<Change>, ChangeRefusal> {
        self.change_objects_alone(only_objects(changes)?.clone())
            .map(|undo| vec![undo])
    }

    fn change_objects_alone(&mut self, changes: ObjectChanges) -> Result<Change, ChangeRefusal> {
        let undo = self
            .change_document_objects(changes)
            .map_err(ChangeRefusal::Document)?;
        Ok(Change::Document(undo.into()))
    }

    fn make_line_shift(
        &mut self,
        sheet_id: &SheetId,
        shift: LineShift,
        with_move: WithMove,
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
                let (first, count) = first_and_count(lines);
                self.set_with_next_move(with_move);
                let Some(lost) = self.insert_lines(sheet, lines.axis(), first, count) else {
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
                let (first, count) = first_and_count(lines);
                self.set_with_next_move(with_move);
                let Some(lost) = self.remove_lines(sheet, lines.axis(), first, count) else {
                    return Err(self.why_not_moved());
                };
                undo.extend(cells);
                undo.extend(self.formulas_back(lost)?);
            }
            LineShift::Move(moved) => {
                self.area_of_lines(sheet_id, sheet, moved.from())?;
                self.area_of_lines(sheet_id, sheet, moved.landing())?;
                undo.extend(self.move_lines(sheet, moved, with_move)?);
            }
        }

        // Right behind the change back, so that both are checked together.
        undo.splice(1..1, self.objects_back()?);
        Ok(undo)
    }

    /// The objects that the last move changed and that the move back doesn't restore.
    fn objects_back(&mut self) -> Result<Option<Change>, ChangeRefusal> {
        // The move left all cells in place, so its objects are still to be changed.
        let left = self.take_with_move().objects;
        if !left.is_empty() {
            return self.change_objects_alone(left).map(Some);
        }

        let objects = self.take_objects_back();
        Ok(objects.map(|changes| Change::Document(changes.into())))
    }

    fn move_lines(
        &mut self,
        sheet: SheetHandle,
        moved: LineMove,
        with_move: WithMove,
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
        self.set_with_next_move(with_move);
        // Another person's document has the move already, so a merge gives way here.
        let status = if is_columns {
            self.move_cols(sheet.raw(), first, count, to, MadeBy::Peer)
        } else {
            self.move_rows(sheet.raw(), first, count, to, MadeBy::Peer)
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
        // It can fail before it asks the objects.
        self.take_with_move();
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
mod arrival_tests;
#[cfg(test)]
mod carried_tests;
#[cfg(test)]
mod exact_tests;
#[cfg(test)]
mod random_tables_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod with_objects_tests;
