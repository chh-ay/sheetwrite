//! Makes changes to cells, and gives back what undoes them.

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    AllowedChange, BlockCell, BlockError, BlockParts, BlockSize, CellBlock, CellOffset, Change,
    ChangeRefusal, MadeBy, NoRoom, ScatteredCells, SheetArea, SheetId, StyleRuns, Undo,
};

use super::cells_before::parts_of;
use super::held_cells::{cells_of, Place};
use super::room::{NeededRoom, UnsavedLimit};
use super::structural_changes::{is_structural, make_next};
use crate::cell_area::area_between;
use crate::cells::{encode_num, encode_str_id, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::{CellSourceWrite, CellStore, RangeWriteAt};
use crate::types::{
    FormulaEntry, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

/// The undo is made the same way as the changes, and gives the redo.
#[derive(Debug)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`Workbook::undo` will read them, the next step")
)]
pub(crate) struct MadeChanges {
    pub undo: Undo,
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

enum WrittenCells<'c> {
    Block(Area, &'c CellBlock),
    Scattered(&'c ScatteredCells),
    /// Those of the area that aren't blank become blank.
    Cleared(Area),
    Styles(&'c StyleRuns),
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`Workbook::undo` will use it, the next step")
)]
impl CellStore {
    /// Makes all the changes in their order, or none of them, and calculates.
    ///
    /// The undo holds what is in the cells now, so a redo brings back what someone
    /// else wrote there in the meantime.
    ///
    /// # Errors
    ///
    /// Why nothing was changed.
    pub(crate) fn make_changes(
        &mut self,
        allowed: Vec<AllowedChange>,
    ) -> Result<MadeChanges, ChangeRefusal> {
        let mut list = allowed.iter().map(AllowedChange::change);
        if list.clone().any(is_structural) || self.writes_headers(&mut list) {
            let mut steps = self.changes_in_steps();
            steps.make(allowed)?;
            return steps.finish();
        }
        let changes: Vec<_> = allowed
            .into_iter()
            .map(AllowedChange::into_change)
            .collect();
        self.make_cell_changes(&changes)
    }

    /// Makes an undo or a redo. It may do what an edit may not: a row that was moved
    /// into a table can leave it again.
    ///
    /// # Errors
    ///
    /// Why nothing was changed.
    pub(crate) fn make_undo(&mut self, undo: &Undo) -> Result<MadeChanges, ChangeRefusal> {
        if undo.changes().iter().any(is_structural) || self.writes_headers(undo.changes()) {
            let mut steps = self.changes_in_steps();
            steps.make_undo(undo)?;
            return steps.finish();
        }
        self.make_cell_changes(undo.changes())
    }

    fn make_cell_changes(&mut self, changes: &[Change]) -> Result<MadeChanges, ChangeRefusal> {
        let checked = self.checked(changes, UnsavedLimit::OfThisList)?;
        let undo = self.changes_back(&checked)?;

        let revision = self.begin_mutation();
        let written = self.write_checked(&checked, revision);
        self.commit_sources();

        written.map(|()| MadeChanges {
            undo: Undo::new(undo),
            revision,
        })
    }
}

impl CellStore {
    /// Whether [`Self::make_changes`] would make these changes now. It changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// Why they can't be made.
    pub fn check_changes(&self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        self.checked(changes, UnsavedLimit::OfThisList)?;
        Ok(())
    }

    pub(super) fn checked<'c>(
        &self,
        changes: impl IntoIterator<Item = &'c Change>,
        limit: UnsavedLimit,
    ) -> Result<CheckedChanges<'c>, ChangeRefusal> {
        let writes: Vec<_> = changes
            .into_iter()
            .map(|change| self.cell_write(change))
            .collect::<Result<_, _>>()?;
        self.check_kept_content(&writes)?;
        let room = self
            .room_for(&writes, limit)
            .map_err(ChangeRefusal::NoRoom)?;

        Ok(CheckedChanges { writes, room })
    }

    /// Each holds what its cells have before the first write, so an undo gives the
    /// same in every order.
    pub(super) fn changes_back(
        &self,
        checked: &CheckedChanges<'_>,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let mut undo = Vec::with_capacity(checked.writes.len());
        for write in &checked.writes {
            undo.extend(self.change_back(write).map_err(no_memory)?);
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
            return Err(NO_MEMORY);
        }
        for write in &checked.writes {
            self.write_cells(write);
        }

        Ok(())
    }

    /// Writes what [`Self::changes_back`] gave for changes that are made. It needs no
    /// check: the cells held this before.
    pub(super) fn write_back(&mut self, undo: &[Change]) {
        let mut left = undo;
        while let [_, after_first @ ..] = left {
            let made = make_next(left, |part| self.write_part_back(part));
            debug_assert!(made.is_ok(), "the change was made on this sheet: {made:?}");
            left = made.map_or(after_first, |part| part.rest);
        }
    }

    fn write_part_back(&mut self, part: &[Change]) -> Result<(), ChangeRefusal> {
        if part.first().is_some_and(is_structural) {
            self.make_structural_part(part, MadeBy::Undo)?;
        } else {
            self.write_cells_back(part);
        }
        Ok(())
    }

    fn write_cells_back(&mut self, changes: &[Change]) {
        for change in changes {
            let checked = self.cell_write(change);
            debug_assert!(checked.is_ok(), "the change was made on this sheet");
            if let Ok(write) = checked {
                // A move rewrites formulas on other sheets, whose results nobody noted.
                self.note_results_in(&write);
                self.write_cells(&write);
            }
        }
    }

    /// A write drops the result of a formula in its cells.
    pub(super) fn note_results_of(&mut self, checked: &CheckedChanges<'_>) {
        for write in &checked.writes {
            self.note_results_in(write);
        }
    }

    fn note_results_in(&mut self, write: &CellWrite<'_>) {
        let places: Vec<Place> = match write.cells {
            WrittenCells::Block(area, _) | WrittenCells::Cleared(area) => cells_of(area).collect(),
            WrittenCells::Scattered(cells) => cells.places().iter().copied().map(place).collect(),
            WrittenCells::Styles(_) => Vec::new(),
        };

        let cells = &mut self.sheets[write.sheet].cells;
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

    fn cell_write<'c>(&self, change: &'c Change) -> Result<CellWrite<'c>, ChangeRefusal> {
        let (sheet_id, cells) = match change {
            Change::Cells {
                sheet,
                first,
                block,
            } => {
                let area = self.area_on_sheet(sheet, *first, block.size())?;
                (sheet, WrittenCells::Block(area, block))
            }
            Change::ScatteredCells { sheet, cells } => {
                for &place in cells.places() {
                    self.check_inside(sheet, Area::new(place, place))?;
                }
                (sheet, WrittenCells::Scattered(cells))
            }
            Change::ClearCells(area) => {
                self.check_inside(&area.sheet_id, area.area)?;
                (&area.sheet_id, WrittenCells::Cleared(area.area))
            }
            Change::Styles { sheet, styles } => {
                self.check_inside(sheet, styles.area())?;
                (sheet, WrittenCells::Styles(styles))
            }
            Change::Shift { .. }
            | Change::CutToSheet { .. }
            | Change::Permute(_)
            | Change::Document(_) => return Err(ChangeRefusal::NotMadeHere),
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

    fn area_on_sheet(
        &self,
        sheet_id: &SheetId,
        first: CellPos,
        size: BlockSize,
    ) -> Result<Area, ChangeRefusal> {
        let start = place(first);
        let end = (
            start.0.saturating_add(size.rows.get() - 1),
            start.1.saturating_add(size.columns.get() - 1),
        );

        let area = area_between(start, end).ok_or_else(|| {
            ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area: Area::new(first, first),
            })
        })?;
        self.check_inside(sheet_id, area)?;
        Ok(area)
    }

    pub(super) fn check_inside(&self, sheet_id: &SheetId, area: Area) -> Result<(), ChangeRefusal> {
        let sheet = self.tabs.with_id(sheet_id);
        let data = sheet.and_then(|handle| self.sheets.get(handle.index()));
        let cells = data
            .map(|own| &own.cells)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let (row, column) = place(area.last());
        if cells.contains_cell(usize_from_u32(row), usize_from_u32(column)) {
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
                WrittenCells::Scattered(all) if all.block().content().is_none() => {
                    all.places().iter().copied().map(place).find(is_unknown)
                }
                WrittenCells::Styles(styles) => {
                    styled_cells(styles).map(|(at, _)| at).find(is_unknown)
                }
                WrittenCells::Block(..) | WrittenCells::Scattered(_) | WrittenCells::Cleared(_) => {
                    None
                }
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
                    self.add_written(&mut room, write.sheet_id, cells_of(area))?;
                    self.add_formulas(&mut room, block)?;
                }
                WrittenCells::Scattered(cells) => {
                    let places = cells.places().iter().copied().map(place);
                    self.add_written(&mut room, write.sheet_id, places)?;
                    self.add_formulas(&mut room, cells.block())?;
                }
                WrittenCells::Cleared(area) => self.add_cleared(&mut room, write.sheet_id, area)?,
                WrittenCells::Styles(styles) => {
                    let places = styled_cells(styles).map(|(at, _)| at);
                    self.add_written(&mut room, write.sheet_id, places)?;
                }
            }
        }

        Ok(room)
    }

    /// `None` for a clear of cells that are blank already.
    fn change_back(&self, write: &CellWrite<'_>) -> Result<Option<Change>, BlockError> {
        let sheet = write.sheet_id.clone();

        let (places, parts) = match write.cells {
            WrittenCells::Block(area, block) => {
                let before = self.block_before(write.sheet, area, parts_of(block))?;
                return Ok(Some(Change::Cells {
                    sheet,
                    first: area.first(),
                    block: Box::new(before),
                }));
            }
            WrittenCells::Scattered(cells) => (cells.places().to_vec(), parts_of(cells.block())),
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
                return Ok(Some(Change::Styles {
                    sheet,
                    styles: before.ok_or(BlockError::TooLarge)?,
                }));
            }
        };
        if places.is_empty() {
            return Ok(None);
        }

        let cells = self.scattered_before(write.sheet, places, parts)?;
        Ok(Some(Change::ScatteredCells { sheet, cells }))
    }

    /// Needs reserved room, and then it can't fail.
    fn write_cells(&mut self, write: &CellWrite<'_>) {
        match write.cells {
            WrittenCells::Block(area, block) => self.write_block(write.sheet, area, block),
            WrittenCells::Scattered(cells) => self.write_scattered(write.sheet, cells),
            WrittenCells::Styles(styles) => {
                let revision = self.edit.next_cell_revision();
                let cells = &mut self.sheets[write.sheet].cells;

                for (at, style) in styled_cells(styles) {
                    let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
                    let is_written = cells.write_style(row, column, style, revision);
                    debug_assert!(is_written, "room for the style is reserved");
                }
            }
            WrittenCells::Cleared(area) => {
                let filled: Vec<Place> = self.filled_cells(write.sheet_id, area).collect();

                for at in filled {
                    let cell = StyledCell {
                        style: self.held_style(write.sheet, at),
                        ..StyledCell::EMPTY
                    };
                    self.write_one(write.sheet, at, cell, None);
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
        debug_assert!(is_written, "room for the block is reserved");

        self.unload(sheet, &not_loaded);
    }

    fn write_scattered(&mut self, sheet: SheetHandle, cells: &ScatteredCells) {
        let mut not_loaded = Vec::new();

        for (row, &cell_pos) in (0..).zip(cells.places()) {
            let at = place(cell_pos);
            let offset = CellOffset { row, column: 0 };
            if is_not_loaded(cells.block(), offset) {
                not_loaded.push(at);
                continue;
            }

            let (cell, source) = self.stored_cell(sheet, at, cells.block(), offset);
            self.write_one(sheet, at, cell, source);
        }

        self.unload(sheet, &not_loaded);
    }

    fn write_one(
        &mut self,
        sheet: SheetHandle,
        at: Place,
        cell: StyledCell,
        source: Option<FormulaEntry>,
    ) {
        let revision = self.edit.next_cell_revision();
        let is_written = self.replace_cell_source(CellSourceWrite {
            sheet,
            row: usize_from_u32(at.0),
            column: usize_from_u32(at.1),
            kind: cell.kind,
            payload: cell.payload,
            style: cell.style,
            source,
            mode: WriteMode::Edit { revision },
        });
        debug_assert!(is_written, "room for the cell is reserved");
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

const NO_MEMORY: ChangeRefusal = ChangeRefusal::NoRoom(NoRoom::Memory);

pub(super) const fn no_memory(_: BlockError) -> ChangeRefusal {
    NO_MEMORY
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
pub(in crate::store) mod tests;
