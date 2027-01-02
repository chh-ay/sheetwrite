//! Makes changes to cells, and gives back what undoes them.

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    BlockCell, BlockCells, BlockError, BlockParts, CellBlock, CellChange, CellOffset, Change,
    ChangeRefusal, NoRoom, ObjectChanges, ScatteredCells, SheetArea, SheetId, StyleRuns, Undo,
};

use super::cells_before::parts_of;
use super::held_cells::{cells_of, Place};
use super::room::{NeededRoom, UnsavedLimit};
use crate::cell_area::area_between;
use crate::cells::{encode_num, encode_str_id, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::graph::{DirtyRect, MAX_DIRTY_RECTS};
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::{prepare_rect_write, CellSourceWrite, CellStore, RangeWriteAt};
use crate::types::{
    FormulaEntry, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

/// The undo is made the same way as the changes, and gives the redo.
#[derive(Debug)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`Workbook::arrive` will read what is sent")
)]
pub(crate) struct MadeChanges {
    /// The last part first.
    pub undo: Undo,
    /// Marks of spills that a new edit needed, made already and in the undo. They are
    /// sent behind its changes.
    pub added: Option<Change>,
    /// Those that changed, as they are now.
    pub changed_objects: ObjectChanges,
    /// The sheets whose settings changed, or moved with rows or columns.
    pub changed_settings: Vec<SheetId>,
    /// A data source that has saved the cells says so with this number.
    pub revision: u64,
}

/// Changes that can be made on the store as it is now.
pub(super) struct CheckedChanges<'c> {
    writes: Vec<CellWrite<'c>>,
    room: NeededRoom<'c>,
}

/// A change whose cells are on a sheet that exists.
struct CellWrite<'c> {
    sheet_id: &'c SheetId,
    sheet: SheetHandle,
    cells: WrittenCells<'c>,
}

type PlacesOnSheet = (SheetHandle, Vec<Place>);

/// Fewer cells are marked one by one. After one marked area, the sheet's other marks are areas
/// too, and more than [`MAX_DIRTY_RECTS`] of them are joined over cells that haven't changed.
const CELLS_IN_RUNS_MIN: usize = 1_000;

/// Cells that lie one below the other, each run as one area. `None` for too many runs.
fn runs_down(places: impl Iterator<Item = Place>) -> Option<Vec<DirtyRect>> {
    let mut runs: Vec<DirtyRect> = Vec::new();
    for (row, column) in places {
        let above = |run: &&mut DirtyRect| run.col_end == column && run.row_end + 1 == row;
        if let Some(run) = runs.last_mut().filter(above) {
            run.row_end = row;
            continue;
        }
        if runs.len() == MAX_DIRTY_RECTS {
            return None;
        }
        runs.push(DirtyRect::cell((row, column)));
    }

    Some(runs)
}

enum WrittenCells<'c> {
    Block(Area, &'c CellBlock),
    Scattered(&'c ScatteredCells),
    Followed(&'c ScatteredCells),
    /// Those of the area that aren't blank become blank.
    Cleared(Area),
    Styles(&'c StyleRuns),
}

impl CellStore {
    /// Whether these changes to cells could be made now. It changes nothing.
    ///
    /// # Errors
    ///
    /// Why they can't be made.
    pub fn check_changes(&self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let only_cells: Vec<_> = changes
            .iter()
            .map(|change| match change {
                Change::Cells(cells) => Ok(cells),
                Change::Move(_) | Change::Document(_) => {
                    Err(ChangeRefusal::Fault("a check of cells"))
                }
            })
            .collect::<Result<_, _>>()?;
        self.checked(&only_cells, UnsavedLimit::OfThisList)?;
        Ok(())
    }

    pub(super) fn checked<'c>(
        &self,
        changes: &[&'c CellChange],
        limit: UnsavedLimit,
    ) -> Result<CheckedChanges<'c>, ChangeRefusal> {
        let writes: Vec<_> = changes
            .iter()
            .map(|&change| self.cell_write(change))
            .collect::<Result<_, _>>()?;
        self.check_kept_content(&writes)?;
        let room = self
            .room_for(&writes, limit)
            .map_err(ChangeRefusal::NoRoom)?;

        Ok(CheckedChanges { writes, room })
    }

    /// Gives the sheets of a checked list the size that it needs.
    pub(super) fn grow_for(&mut self, checked: &CheckedChanges<'_>) -> Result<(), ChangeRefusal> {
        self.grow_sheets(&checked.room)
            .map_err(ChangeRefusal::NoRoom)
    }

    /// Each holds what its cells have before the first write, so an undo gives the
    /// same in every order.
    pub(super) fn changes_back(
        &self,
        checked: &CheckedChanges<'_>,
    ) -> Result<Vec<CellChange>, ChangeRefusal> {
        let mut undo = Vec::with_capacity(checked.writes.len());
        for write in &checked.writes {
            undo.extend(self.change_back(write)?);
        }

        Ok(undo)
    }

    /// Writes all of them, or none when there is no memory. It doesn't calculate.
    pub(super) fn write_checked(
        &mut self,
        checked: &CheckedChanges<'_>,
        revision: u64,
    ) -> Result<(), ChangeRefusal> {
        if !self.reserve_room(&checked.room, revision) {
            return Err(ChangeRefusal::NoRoom(NoRoom::Memory));
        }
        for write in &checked.writes {
            self.write_cells(write);
        }

        Ok(())
    }

    /// Writes what the cells held before. It needs no check.
    pub(super) fn write_cells_back(&mut self, change: &CellChange) {
        let Ok(write) = self.cell_write(change) else {
            unreachable!("the change was made on this sheet")
        };
        // A move rewrites formulas on other sheets, whose results nobody noted.
        self.note_results_in(&write);
        self.write_cells(&write);
    }

    /// A write drops the result of a formula in its cells.
    pub(super) fn note_results_of(&mut self, checked: &CheckedChanges<'_>) {
        for write in &checked.writes {
            self.note_results_in(write);
        }
    }

    /// Cells that hold just what the server has once these changes are written. When it only
    /// has the style, a cell that waits to be saved goes on waiting.
    pub(super) fn cells_saved_by(&self, checked: &CheckedChanges<'_>) -> Vec<PlacesOnSheet> {
        let waiting = |write: &&CellWrite<'_>| self.sheets[write.sheet].cells.has_unsaved_marks();
        let writes = checked.writes.iter().filter(waiting);

        let saved = writes.map(|write| {
            let cells = &self.sheets[write.sheet].cells;
            let is_saved = |&(row, column): &Place| {
                !cells.is_unsaved(usize_from_u32(row), usize_from_u32(column))
            };

            let places = match write.cells {
                WrittenCells::Block(area, block) if block.content().is_some() => {
                    cells_of(area).collect()
                }
                WrittenCells::Block(area, _) => cells_of(area).filter(is_saved).collect(),
                WrittenCells::Scattered(all) | WrittenCells::Followed(all) => {
                    let places = all.places().iter().copied().map(place);
                    let has_content = all.block().content().is_some();
                    places.filter(|at| has_content || is_saved(at)).collect()
                }
                WrittenCells::Cleared(area) => self.filled_cells(write.sheet_id, area).collect(),
                WrittenCells::Styles(styles) => {
                    let places = styled_cells(styles).map(|(at, _)| at);
                    places.filter(is_saved).collect()
                }
            };
            (write.sheet, places)
        });
        saved.collect()
    }

    fn note_results_in(&mut self, write: &CellWrite<'_>) {
        match write.cells {
            WrittenCells::Block(area, _) => self.note_results_at(write.sheet, cells_of(area)),
            WrittenCells::Scattered(cells) | WrittenCells::Followed(cells) => {
                let places = cells.places().iter().copied().map(place);
                self.note_results_at(write.sheet, places);
            }
            WrittenCells::Cleared(area) => {
                let filled: Vec<Place> = self.filled_cells(write.sheet_id, area).collect();
                self.note_results_at(write.sheet, filled);
            }
            WrittenCells::Styles(_) => {}
        }
    }

    fn note_results_at(&mut self, sheet: SheetHandle, places: impl IntoIterator<Item = Place>) {
        let cells = &mut self.sheets[sheet].cells;
        for (row, column) in places {
            let index = cells.index(usize_from_u32(row), usize_from_u32(column));
            cells.note_result(index);
        }
    }

    pub(super) fn stop_noting(&mut self) {
        self.forget_unsaved_cells();
        for sheet in &mut self.sheets {
            sheet.cells.forget_replaced_results();
            sheet.spill.forget_changes();
        }
        if let Some(registry) = self.pivots.as_deref_mut() {
            registry.forget_changes();
        }
    }

    fn cell_write<'c>(&self, change: &'c CellChange) -> Result<CellWrite<'c>, ChangeRefusal> {
        let (sheet_id, cells) = match change {
            CellChange::Block { sheet, cells } => {
                self.check_inside(sheet, cells.area())?;
                (sheet, WrittenCells::Block(cells.area(), cells.block()))
            }
            CellChange::ScatteredCells { sheet, cells } => {
                self.check_scattered(sheet, cells)?;
                (sheet, WrittenCells::Scattered(cells))
            }
            CellChange::FollowedFormulas { sheet, cells } => {
                self.check_scattered(sheet, cells)?;
                (sheet, WrittenCells::Followed(cells))
            }
            CellChange::ClearCells(area) => {
                self.check_inside(&area.sheet_id, area.area)?;
                (&area.sheet_id, WrittenCells::Cleared(area.area))
            }
            CellChange::Styles { sheet, styles } => {
                self.check_inside(sheet, styles.area())?;
                (sheet, WrittenCells::Styles(styles))
            }
        };

        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;
        Ok(CellWrite {
            sheet_id,
            sheet,
            cells,
        })
    }

    fn check_scattered(
        &self,
        sheet_id: &SheetId,
        cells: &ScatteredCells,
    ) -> Result<(), ChangeRefusal> {
        let mut places = cells.places().iter();
        places.try_for_each(|&at| self.check_inside(sheet_id, Area::new(at, at)))
    }

    pub(super) fn check_inside(&self, sheet_id: &SheetId, area: Area) -> Result<(), ChangeRefusal> {
        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let (row, column) = place(area.last());
        let cells = &self.sheets[sheet].cells;
        if cells.is_inside(usize_from_u32(row), usize_from_u32(column)) {
            Ok(())
        } else {
            Err(ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            }))
        }
    }

    /// A write of styles leaves the content of its cells, so it must be known. An
    /// unsaved cell keeps all of it, and saving would replace the source's.
    fn check_kept_content(&self, writes: &[CellWrite<'_>]) -> Result<(), ChangeRefusal> {
        let not_loaded = writes.iter().find_map(|write| {
            let cells = &self.sheets[write.sheet].cells;
            let is_unknown = |&(row, column): &Place| {
                !cells.is_loaded(usize_from_u32(row), usize_from_u32(column))
            };

            let first = match write.cells {
                WrittenCells::Block(area, block) if block.content().is_none() => {
                    cells_of(area).find(is_unknown)
                }
                WrittenCells::Scattered(all) | WrittenCells::Followed(all)
                    if all.block().content().is_none() =>
                {
                    all.places().iter().copied().map(place).find(is_unknown)
                }
                WrittenCells::Styles(styles) => {
                    styled_cells(styles).map(|(at, _)| at).find(is_unknown)
                }
                WrittenCells::Block(..)
                | WrittenCells::Scattered(_)
                | WrittenCells::Followed(_)
                | WrittenCells::Cleared(_) => None,
            }?;

            Some(SheetArea {
                sheet_id: write.sheet_id.clone(),
                area: area_between(first, first)?,
            })
        });

        not_loaded.map_or(Ok(()), |area| Err(ChangeRefusal::NotLoaded(area)))
    }

    fn room_for<'c>(
        &self,
        writes: &[CellWrite<'c>],
        limit: UnsavedLimit,
    ) -> Result<NeededRoom<'c>, NoRoom> {
        let mut room = NeededRoom::new(limit);

        for write in writes {
            match write.cells {
                WrittenCells::Block(area, block) => {
                    room.reach(write.sheet, [area]);
                    self.add_written(&mut room, write.sheet_id, cells_of(area))?;
                    self.add_formulas(&mut room, block)?;
                }
                WrittenCells::Scattered(cells) | WrittenCells::Followed(cells) => {
                    let single_cells = cells.places().iter().map(|&at| Area::new(at, at));
                    room.reach(write.sheet, single_cells);
                    let places = cells.places().iter().copied().map(place);
                    self.add_written(&mut room, write.sheet_id, places)?;
                    self.add_formulas(&mut room, cells.block())?;
                }
                WrittenCells::Cleared(area) => self.add_cleared(&mut room, write.sheet_id, area)?,
                WrittenCells::Styles(styles) => {
                    room.reach(write.sheet, [styles.area()]);
                    let places = styled_cells(styles).map(|(at, _)| at);
                    self.add_written(&mut room, write.sheet_id, places)?;
                }
            }
        }

        self.check_sizes(&room)?;
        Ok(room)
    }

    /// Whether this would leave everything as it is.
    pub(crate) fn is_already(&self, undo: &Undo) -> bool {
        undo.changes_nothing(|cells| {
            let Ok(write) = self.cell_write(cells) else {
                return false;
            };
            matches!(self.change_back(&write), Ok(Some(now)) if now == *cells)
        })
    }

    /// `None` for a clear of cells that are blank already.
    fn change_back(&self, write: &CellWrite<'_>) -> Result<Option<CellChange>, BlockError> {
        let sheet = write.sheet_id.clone();

        let (places, parts) = match write.cells {
            WrittenCells::Block(area, block) => {
                let before = self.block_before(write.sheet, area, parts_of(block))?;
                let cells = BlockCells::new(area, before).ok_or(BlockError::OutsideBlock)?;
                return Ok(Some(CellChange::Block { sheet, cells }));
            }
            WrittenCells::Scattered(cells) => (cells.places().to_vec(), parts_of(cells.block())),
            WrittenCells::Followed(cells) => {
                let places = cells.places().to_vec();
                let cells = self.scattered_before(write.sheet, places, BlockParts::Content)?;
                return Ok(Some(CellChange::FollowedFormulas { sheet, cells }));
            }
            WrittenCells::Cleared(area) => {
                let filled = self.filled_cells(write.sheet_id, area);
                let places = filled.filter_map(|at| area_between(at, at).map(Area::first));
                (places.collect(), BlockParts::Content)
            }
            WrittenCells::Styles(styles) => {
                let held = self
                    .style_runs(write.sheet, styles.area())
                    .ok_or(BlockError::TooLarge)?;
                let pairs = held.styles().zip(styles.styles());
                let before = StyleRuns::new(styles.area(), pairs.map(|(old, new)| new.and(old)));
                return Ok(Some(CellChange::Styles {
                    sheet,
                    styles: before.ok_or(BlockError::TooLarge)?,
                }));
            }
        };
        if places.is_empty() {
            return Ok(None);
        }

        let cells = self.scattered_before(write.sheet, places, parts)?;
        Ok(Some(CellChange::ScatteredCells { sheet, cells }))
    }

    /// Needs reserved room, and then it can't fail.
    fn write_cells(&mut self, write: &CellWrite<'_>) {
        match write.cells {
            WrittenCells::Block(area, block) => self.write_block(write.sheet, area, block),
            WrittenCells::Scattered(cells) | WrittenCells::Followed(cells) => {
                self.write_scattered(write.sheet, cells);
            }
            WrittenCells::Styles(styles) => {
                let revision = self.edit.next_cell_revision();
                let cells = &mut self.sheets[write.sheet].cells;

                for (at, style) in styled_cells(styles) {
                    let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
                    let is_written = cells.write_style(row, column, style, revision);
                    assert!(is_written, "room for the style is reserved");
                }
            }
            WrittenCells::Cleared(area) => {
                let filled: Vec<Place> = self.filled_cells(write.sheet_id, area).collect();
                let mode = self.mark_runs(write.sheet, filled.len(), filled.iter().copied());

                for at in filled {
                    let cell = StyledCell {
                        style: self.held_style(write.sheet, at),
                        ..StyledCell::EMPTY
                    };
                    self.write_one(write.sheet, at, cell, None, mode);
                }
            }
        }
    }

    /// Needs reserved room, and then it can't fail.
    pub(in crate::store) fn write_block(
        &mut self,
        sheet: SheetHandle,
        area: Area,
        block: &CellBlock,
    ) {
        let first = place(area.first());
        let size = block.size();
        let mut sources = FxHashMap::default();
        let mut not_loaded = Vec::new();
        let mut written = Vec::with_capacity(cells_of(area).size_hint().0);

        for at in cells_of(area) {
            let offset = CellOffset {
                row: at.0 - first.0,
                column: at.1 - first.1,
            };
            let (cell, source) = self.stored_cell(sheet, at, block, offset);
            sources.extend(source.map(|entry| (at, entry)));
            if is_not_loaded(block, offset) {
                not_loaded.push(at);
            }
            written.push(cell);
        }

        let revision = self.edit.next_cell_revision();
        let row_count = usize_from_u32(size.rows.get());
        let is_written = self.replace_range_sources(
            RangeWriteAt {
                sheet,
                start: (usize_from_u32(first.0), usize_from_u32(first.1)),
                revision,
            },
            (row_count, usize_from_u32(size.columns.get())),
            sources,
            |row, column| {
                let cell = written.get(column * row_count + row);
                cell.copied().unwrap_or(StyledCell::EMPTY)
            },
        );
        assert!(is_written, "room for the block is reserved");

        self.unload(sheet, &not_loaded);
    }

    /// Marks many cells as changed with a few areas, and says how they are then written.
    /// Otherwise each cell is marked when it is written.
    fn mark_runs(
        &mut self,
        sheet: SheetHandle,
        count: usize,
        places: impl Iterator<Item = Place>,
    ) -> WriteMode {
        let revision = self.edit.next_cell_revision();
        let found = (count >= CELLS_IN_RUNS_MIN).then(|| runs_down(places));
        let Some(runs) = found.flatten() else {
            return WriteMode::Edit { revision };
        };

        for run in runs {
            prepare_rect_write(&mut self.sheets[sheet], run);
        }
        WriteMode::RangeEdit { revision }
    }

    fn write_scattered(&mut self, sheet: SheetHandle, cells: &ScatteredCells) {
        let mut not_loaded = Vec::new();
        let places = cells.places();
        let loaded = (0..).zip(places).filter_map(|(row, &cell_pos)| {
            let offset = CellOffset { row, column: 0 };
            (!is_not_loaded(cells.block(), offset)).then(|| place(cell_pos))
        });
        let mode = self.mark_runs(sheet, places.len(), loaded);

        for (row, &cell_pos) in (0..).zip(places) {
            let at = place(cell_pos);
            let offset = CellOffset { row, column: 0 };
            if is_not_loaded(cells.block(), offset) {
                not_loaded.push(at);
                continue;
            }

            let (cell, source) = self.stored_cell(sheet, at, cells.block(), offset);
            self.write_one(sheet, at, cell, source, mode);
        }

        self.unload(sheet, &not_loaded);
    }

    fn write_one(
        &mut self,
        sheet: SheetHandle,
        at: Place,
        cell: StyledCell,
        source: Option<FormulaEntry>,
        mode: WriteMode,
    ) {
        let is_written = self.replace_cell_source(CellSourceWrite {
            sheet,
            row: usize_from_u32(at.0),
            column: usize_from_u32(at.1),
            kind: cell.kind,
            payload: cell.payload,
            style: cell.style,
            source,
            mode,
        });
        assert!(is_written, "room for the cell is reserved");
    }

    fn held_style(&self, sheet: SheetHandle, (row, column): Place) -> u32 {
        let cells = &self.sheets[sheet].cells;
        cells.style_at(cells.index(usize_from_u32(row), usize_from_u32(column)))
    }

    /// A cell of the block as the store keeps it. A part that the block doesn't
    /// hold stays as it is in the sheet.
    fn stored_cell(
        &mut self,
        sheet: SheetHandle,
        place: Place,
        block: &CellBlock,
        offset: CellOffset,
    ) -> (StyledCell, Option<FormulaEntry>) {
        let own_style = block.styles().and_then(|styles| styles.style(offset));
        let style = own_style.unwrap_or_else(|| self.held_style(sheet, place));

        let Some(content) = block.content().and_then(|all| all.cell(offset)) else {
            let data = &self.sheets[sheet];
            let held = data
                .cells
                .loaded_source_at(usize_from_u32(place.0), usize_from_u32(place.1));
            let (kind, payload) = held.unwrap_or((KIND_EMPTY, 0));
            let cell = StyledCell {
                kind,
                payload,
                style,
            };
            let formula = data.formulas.get(place, &self.formula_slots);
            return (cell, formula.cloned());
        };

        let mut source = None;
        let (kind, payload) = match content {
            BlockCell::Blank | BlockCell::NotLoaded => (KIND_EMPTY, 0),
            BlockCell::Number(number) => (KIND_NUMBER, encode_num(number)),
            BlockCell::Bool(is_true) => (KIND_BOOL, encode_num(f64::from(u8::from(is_true)))),
            BlockCell::Text(text) => (KIND_STRING, encode_str_id(self.intern(text))),
            BlockCell::Error(error) => (KIND_ERROR, u64::from(u32_from_usize(error.slot()))),
            BlockCell::Formula(formula) => {
                source = Some(self.parse_formula_entry(formula.text(), sheet, place.0, place.1));
                (KIND_FORMULA, 0)
            }
        };
        let cell = StyledCell {
            kind,
            payload,
            style,
        };
        (cell, source)
    }

    /// These cells weren't known before the change that is taken back.
    fn unload(&mut self, sheet: SheetHandle, places: &[Place]) {
        if let Some(data) = self.sheets.get_mut(sheet.index()) {
            for &(row, column) in places {
                data.cells
                    .unload_cell(usize_from_u32(row), usize_from_u32(column));
            }
        }
    }
}

const fn place(at: CellPos) -> Place {
    (at.row.index(), at.col.index())
}

/// The cells that get a style, with it.
fn styled_cells(styles: &StyleRuns) -> impl Iterator<Item = (Place, u32)> + '_ {
    let cells = cells_of(styles.area()).zip(styles.styles());
    cells.filter_map(|(at, style)| Some((at, style?)))
}

fn is_not_loaded(block: &CellBlock, offset: CellOffset) -> bool {
    let cell = block.content().and_then(|content| content.cell(offset));
    matches!(cell, Some(BlockCell::NotLoaded))
}

#[cfg(test)]
pub(crate) mod tests;
