//! Makes changes to cells, and gives back what undoes them.

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellError, CellPos};
use sheetwrite_document::{
    BlockCell, BlockError, BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset,
    CellSource, Change, ChangeRefusal, NewFormula, NoRoom, ScatteredCells, SheetArea, SheetId,
    TextId, Undo,
};

use super::held_cells::{cells_of, CountedCells};
use crate::cell_move::area_between;
use crate::cells::{encode_num, encode_str_id, payload_num, payload_str_id, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::{CellSourceWrite, CellStore, RangeWriteAt};
use crate::types::{
    string_from_pool_ref, FormulaEntry, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
    KIND_NUMBER, KIND_STRING,
};

type Place = (u32, u32);

/// The same cells before and after.
struct CellChange {
    before: Change,
    after: Change,
}

impl CellStore {
    /// Makes all the changes in their order, or none of them, and calculates.
    ///
    /// What comes back is made the same way, and gives the redo. Both are read from
    /// the cells while they change, so they never repeat something that another
    /// person has written over since.
    ///
    /// # Errors
    ///
    /// Why nothing was changed.
    pub fn make_changes(&mut self, changes: Vec<Change>) -> Result<Undo, ChangeRefusal> {
        self.check_changes(&changes)?;

        self.begin_mutation();
        let mut undo = Vec::with_capacity(changes.len());
        let mut outcome = Ok(());
        for change in changes {
            match self.make_change(change) {
                Ok(before) => undo.extend(before),
                Err(refusal) => {
                    outcome = Err(refusal);
                    break;
                }
            }
        }
        undo.reverse();

        if outcome.is_err() {
            for change in std::mem::take(&mut undo) {
                // These cells have room and formulas already, so this can't fail.
                let taken_back = self.make_change(change);
                debug_assert!(taken_back.is_ok(), "{taken_back:?}");
            }
        }
        self.commit_sources();

        outcome.map(|()| Undo::new(undo))
    }

    fn check_changes(&self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let mut counted = CountedCells::default();

        for change in changes {
            match change {
                Change::Cells {
                    sheet,
                    first,
                    block,
                } => {
                    let area = self.area_on_sheet(sheet, *first, block.size())?;
                    self.check_room_on_sheet(sheet, cells_of(area), &mut counted)
                }
                Change::ScatteredCells { sheet, cells } => {
                    for &place in cells.places() {
                        self.area_on_sheet(sheet, place, ONE_CELL)?;
                    }
                    let places = cells.places().iter().copied().map(indices);
                    self.check_room_on_sheet(sheet, places, &mut counted)
                }
                Change::ClearCells(area) => {
                    self.check_inside(&area.sheet_id, area.area)?;
                    self.check_room_on_sheet(&area.sheet_id, self.filled_cells(area), &mut counted)
                }
                Change::Shift { .. }
                | Change::CutToSheet { .. }
                | Change::Grow { .. }
                | Change::Shrink { .. }
                | Change::Permute { .. }
                | Change::Objects(_) => return Err(ChangeRefusal::NotOnlyCells),
            }
            .map_err(ChangeRefusal::NoRoom)?;
        }

        Ok(())
    }

    fn area_on_sheet(
        &self,
        sheet_id: &SheetId,
        first: CellPos,
        size: BlockSize,
    ) -> Result<Area, ChangeRefusal> {
        let start = indices(first);
        let end = (
            start.0.saturating_add(size.rows.get() - 1),
            start.1.saturating_add(size.columns.get() - 1),
        );
        let outside = || {
            ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area: Area::new(first, first),
            })
        };

        let area = area_between(start, end).ok_or_else(outside)?;
        self.check_inside(sheet_id, area)?;
        Ok(area)
    }

    fn check_inside(&self, sheet_id: &SheetId, area: Area) -> Result<(), ChangeRefusal> {
        let sheet = self.sheet_with_id(sheet_id);
        let data = sheet.and_then(|handle| self.sheets.get(handle.index()));
        let cells = data
            .map(|own| &own.cells)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let (row, column) = indices(area.last());
        if cells.contains_cell(usize_from_u32(row), usize_from_u32(column)) {
            Ok(())
        } else {
            Err(ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            }))
        }
    }

    /// Returns what puts the cells back; `None` when nothing was there to change.
    /// A refusal leaves the cells as they were.
    fn make_change(&mut self, change: Change) -> Result<Option<Change>, ChangeRefusal> {
        let Some(CellChange { before, after }) = self.as_cell_change(change)? else {
            return Ok(None);
        };

        if let Err(refusal) = self.write_change(&after) {
            // A part may be written. What was there has room and formulas already.
            let taken_back = self.write_change(&before);
            debug_assert!(taken_back.is_ok(), "{taken_back:?}");
            return Err(refusal);
        }

        Ok(Some(before))
    }

    fn as_cell_change(&self, change: Change) -> Result<Option<CellChange>, ChangeRefusal> {
        let (before, after) = match change {
            Change::Cells {
                sheet,
                first,
                block,
            } => {
                let handle = self.live_sheet(&sheet)?;
                let area = self.area_on_sheet(&sheet, first, block.size())?;
                let held = self.block_of(handle, area, block.styles().is_some())?;
                let before = Change::Cells {
                    sheet: sheet.clone(),
                    first,
                    block: Box::new(held),
                };
                let after = Change::Cells {
                    sheet,
                    first,
                    block,
                };
                (before, after)
            }
            Change::ScatteredCells { sheet, cells } => {
                let handle = self.live_sheet(&sheet)?;
                let before = Change::ScatteredCells {
                    cells: self.cells_at(handle, cells.places())?,
                    sheet: sheet.clone(),
                };
                (before, Change::ScatteredCells { sheet, cells })
            }
            Change::ClearCells(area) => {
                let handle = self.live_sheet(&area.sheet_id)?;
                let filled = self.filled_cells(&area);
                let places: Vec<CellPos> = filled
                    .filter_map(|at| area_between(at, at).map(Area::first))
                    .collect();
                let Some(size) = column_size(places.len()) else {
                    return Ok(None);
                };

                let sheet = area.sheet_id;
                let blank = CellBlockBuilder::new(size, BlockParts::Content).map_err(no_memory)?;
                let before = Change::ScatteredCells {
                    cells: self.cells_at(handle, &places)?,
                    sheet: sheet.clone(),
                };
                let cells = scattered(places, blank.finish())?;
                (before, Change::ScatteredCells { sheet, cells })
            }
            Change::Shift { .. }
            | Change::CutToSheet { .. }
            | Change::Grow { .. }
            | Change::Shrink { .. }
            | Change::Permute { .. }
            | Change::Objects(_) => return Err(ChangeRefusal::NotOnlyCells),
        };

        Ok(Some(CellChange { before, after }))
    }

    fn write_change(&mut self, change: &Change) -> Result<(), ChangeRefusal> {
        match change {
            Change::Cells {
                sheet,
                first,
                block,
            } => {
                let handle = self.live_sheet(sheet)?;
                let area = self.area_on_sheet(sheet, *first, block.size())?;
                self.write_block(handle, area, block)
            }
            Change::ScatteredCells { sheet, cells } => {
                let handle = self.live_sheet(sheet)?;
                self.write_scattered(handle, cells)
            }
            Change::ClearCells(_)
            | Change::Shift { .. }
            | Change::CutToSheet { .. }
            | Change::Grow { .. }
            | Change::Shrink { .. }
            | Change::Permute { .. }
            | Change::Objects(_) => Err(ChangeRefusal::NotOnlyCells),
        }
    }

    fn live_sheet(&self, sheet_id: &SheetId) -> Result<SheetHandle, ChangeRefusal> {
        self.sheet_with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
    }

    fn block_of(
        &self,
        sheet: SheetHandle,
        area: Area,
        has_styles: bool,
    ) -> Result<CellBlock, ChangeRefusal> {
        let first = indices(area.first());
        let last = indices(area.last());
        let size = BlockSize::new(last.0 - first.0 + 1, last.1 - first.1 + 1);
        let parts = if has_styles {
            BlockParts::ContentAndStyles
        } else {
            BlockParts::Content
        };

        let places = cells_of(area).map(|(row, column)| {
            let offset = CellOffset {
                row: row - first.0,
                column: column - first.1,
            };
            (offset, (row, column))
        });
        self.read_cells(sheet, size.ok_or(NO_MEMORY)?, parts, places)
            .map_err(no_memory)
    }

    fn cells_at(
        &self,
        sheet: SheetHandle,
        places: &[CellPos],
    ) -> Result<ScatteredCells, ChangeRefusal> {
        let size = column_size(places.len()).ok_or(NO_MEMORY)?;
        let numbered = (0..).zip(places).map(|(row, at)| {
            let offset = CellOffset { row, column: 0 };
            (offset, indices(*at))
        });

        let block = self
            .read_cells(sheet, size, BlockParts::Content, numbered)
            .map_err(no_memory)?;
        scattered(places.to_vec(), block)
    }

    /// What the cells hold themselves. The size of a spill goes with its formula.
    fn read_cells(
        &self,
        sheet: SheetHandle,
        size: BlockSize,
        parts: BlockParts,
        places: impl Iterator<Item = (CellOffset, Place)>,
    ) -> Result<CellBlock, BlockError> {
        let mut block = CellBlockBuilder::new(size, parts)?;
        let Some(data) = self.sheets.get(sheet.index()) else {
            return Ok(block.finish());
        };
        let names = self.written_names();
        let mut known_texts: FxHashMap<u32, TextId> = FxHashMap::default();

        for (offset, place) in places {
            let (row, column) = (usize_from_u32(place.0), usize_from_u32(place.1));
            if parts == BlockParts::ContentAndStyles {
                let index = data.cells.index(row, column);
                block.set_style(offset, data.cells.style_at(index))?;
            }

            let Some((kind, payload)) = data.cells.loaded_source_at(row, column) else {
                block.set_content(offset, CellSource::NotLoaded)?;
                continue;
            };
            let source = match kind {
                KIND_NUMBER => CellSource::Number(payload_num(payload)),
                KIND_BOOL => CellSource::Bool(payload_num(payload) != 0.0),
                KIND_ERROR => {
                    CellError::from_stored(payload).map_or(CellSource::Blank, CellSource::Error)
                }
                KIND_STRING => {
                    let id = payload_str_id(payload);
                    let text_id = match known_texts.get(&id) {
                        Some(known) => *known,
                        None => {
                            let text = string_from_pool_ref(&self.strings, id);
                            block.add_text(text.unwrap_or_default())?
                        }
                    };
                    known_texts.insert(id, text_id);
                    CellSource::Text(text_id)
                }
                KIND_FORMULA => {
                    let entry = data.formulas.get(place, &self.formula_slots);
                    let text = entry.map(|own| own.source(&names)).unwrap_or_default();
                    let held = data.spill.installed(place).and_then(|spill| {
                        BlockSize::new(spill.row_end - place.0 + 1, spill.col_end - place.1 + 1)
                    });
                    let text_id = block.add_text(&text)?;
                    CellSource::Formula(block.add_formula(NewFormula {
                        text: text_id,
                        held_spill: held,
                        saved: None,
                    })?)
                }
                _ => CellSource::Blank,
            };
            block.set_content(offset, source)?;
        }

        Ok(block.finish())
    }

    fn write_block(
        &mut self,
        sheet: SheetHandle,
        area: Area,
        block: &CellBlock,
    ) -> Result<(), ChangeRefusal> {
        let first = indices(area.first());
        let size = block.size();
        let mut sources = FxHashMap::default();
        let mut not_loaded = Vec::new();
        let mut written = Vec::new();
        written
            .try_reserve_exact(cells_of(area).size_hint().0)
            .map_err(|_| NO_MEMORY)?;

        for place in cells_of(area) {
            let offset = CellOffset {
                row: place.0 - first.0,
                column: place.1 - first.1,
            };
            let (cell, source) = self.stored_cell(sheet, place, block, offset);
            sources.extend(source.map(|entry| (place, entry)));
            if is_not_loaded(block, offset) {
                not_loaded.push(place);
            }
            written.push(cell);
        }

        let revision = self.local_dirty_revision();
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
        self.unload(sheet, &not_loaded);

        if is_written {
            Ok(())
        } else {
            Err(ChangeRefusal::NoRoom(NoRoom::Formulas))
        }
    }

    fn write_scattered(
        &mut self,
        sheet: SheetHandle,
        cells: &ScatteredCells,
    ) -> Result<(), ChangeRefusal> {
        let revision = self.local_dirty_revision();
        let mut not_loaded = Vec::new();

        for (row_offset, &at) in (0..).zip(cells.places()) {
            let place = indices(at);
            let offset = CellOffset {
                row: row_offset,
                column: 0,
            };
            if is_not_loaded(cells.block(), offset) {
                not_loaded.push(place);
                continue;
            }

            let (cell, source) = self.stored_cell(sheet, place, cells.block(), offset);
            let is_written = self.replace_cell_source(CellSourceWrite {
                sheet,
                row: usize_from_u32(place.0),
                column: usize_from_u32(place.1),
                kind: cell.kind,
                payload: cell.payload,
                style: cell.style,
                source,
                revision,
                hydrating: false,
            });
            if !is_written {
                return Err(ChangeRefusal::NoRoom(NoRoom::Formulas));
            }
        }

        self.unload(sheet, &not_loaded);
        Ok(())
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
        let (row, column) = (usize_from_u32(place.0), usize_from_u32(place.1));
        let held = self.sheets.get(sheet.index()).map(|data| {
            let index = data.cells.index(row, column);
            (
                data.cells.loaded_source_at(row, column),
                data.cells.style_at(index),
                data.formulas.get(place, &self.formula_slots).cloned(),
            )
        });
        let (held_source, held_style, held_formula) = held.unwrap_or((None, 0, None));
        let own_style = block.styles().and_then(|styles| styles.style(offset));
        let style = own_style.unwrap_or(held_style);

        let Some(content) = block.content().and_then(|all| all.cell(offset)) else {
            let (kind, payload) = held_source.unwrap_or((KIND_EMPTY, 0));
            let cell = StyledCell {
                kind,
                payload,
                style,
            };
            return (cell, held_formula);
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

const ONE_CELL: BlockSize = BlockSize {
    rows: std::num::NonZeroU32::MIN,
    columns: std::num::NonZeroU32::MIN,
};

const fn indices(at: CellPos) -> Place {
    (at.row.index(), at.col.index())
}

fn column_size(count: usize) -> Option<BlockSize> {
    BlockSize::new(u32::try_from(count).ok()?, 1)
}

fn scattered(places: Vec<CellPos>, block: CellBlock) -> Result<ScatteredCells, ChangeRefusal> {
    ScatteredCells::new(places, block).ok_or(NO_MEMORY)
}

const fn no_memory(_: BlockError) -> ChangeRefusal {
    NO_MEMORY
}

fn is_not_loaded(block: &CellBlock, offset: CellOffset) -> bool {
    let cell = block.content().and_then(|content| content.cell(offset));
    matches!(cell, Some(BlockCell::NotLoaded))
}

#[cfg(test)]
mod tests;
