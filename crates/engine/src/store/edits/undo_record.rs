//! What the cells of an edit held, recorded just before they are written.

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{BlockError, BlockParts, Change, NoRoom, SheetId, StyleRuns, Undo};

use super::held_cells::cells_of;
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::graph::DirtyRect;
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::CellStore;
use crate::types::KIND_EMPTY;

/// The cells that an edit is about to write.
#[derive(Clone, Copy, Debug)]
pub(in crate::store) enum EditedCells<'p> {
    Area(Area),
    Places(&'p [(usize, usize)]),
    /// All that are loaded. Those that hold nothing need no undo.
    Cleared(Area),
}

#[derive(Debug, Default)]
pub(in crate::store) struct UndoRecord {
    /// The first write comes first.
    changes: Vec<Change>,
    has_unloaded_cells: bool,
}

/// What [`CellStore::take_undo`] gives.
#[derive(Debug)]
pub struct RecordedUndo {
    pub undo: Undo,
    /// The edit also covered cells that weren't loaded, so the undo doesn't say
    /// what they held.
    pub has_unloaded_cells: bool,
}

/// The cells of a block that starts at a cell. `None` for a block without cells.
pub(in crate::store) fn block_cells<'p>(
    start: (usize, usize),
    (rows, columns): (usize, usize),
) -> Option<EditedCells<'p>> {
    let index = |line: usize| u32::try_from(line).ok();
    let last = (
        index((start.0 + rows).checked_sub(1)?)?,
        index((start.1 + columns).checked_sub(1)?)?,
    );
    let area = area_between((index(start.0)?, index(start.1)?), last)?;

    (rows > 0 && columns > 0).then_some(EditedCells::Area(area))
}

impl CellStore {
    /// From now on, each write of a block, a clear, a change of styles and a
    /// restored range records what its cells held. Page loads don't. Writes of
    /// single cells and moves aren't recorded.
    pub fn record_undo(&mut self) {
        self.undo_record = Some(Box::default());
    }

    pub(in crate::store) const fn is_recording_undo(&self) -> bool {
        self.undo_record.is_some()
    }

    pub fn stop_recording_undo(&mut self) {
        self.undo_record = None;
    }

    /// What undoes the writes since the last call, and goes on recording. `None`
    /// when there were none.
    pub fn take_undo(&mut self) -> Option<RecordedUndo> {
        let record = self.undo_record.as_deref_mut()?;
        if record.changes.is_empty() && !record.has_unloaded_cells {
            return None;
        }

        let UndoRecord {
            mut changes,
            has_unloaded_cells,
        } = std::mem::take(record);
        changes.reverse();
        Some(RecordedUndo {
            undo: Undo::new(changes),
            has_unloaded_cells,
        })
    }

    /// Makes room for an edit and records its undo. After it, none of the writes can
    /// fail. `parts` are those that the edit writes.
    pub(in crate::store) fn prepare_edit(
        &mut self,
        sheet: SheetHandle,
        cells: EditedCells<'_>,
        parts: BlockParts,
        mode: WriteMode,
    ) -> Result<(), NoRoom> {
        if let WriteMode::Edit {
            revision: Some(revision),
        }
        | WriteMode::RangeEdit {
            revision: Some(revision),
        } = mode
        {
            let storage = &mut self.sheets[sheet].cells;
            let has_room = match cells {
                EditedCells::Places(places) => storage.prepare_dirty_cells(places, revision),
                EditedCells::Area(area) => storage.prepare_dirty_rect(rect_of(area), revision),
                EditedCells::Cleared(area) => {
                    let [r0, c0, r1, c1] = corners(area);
                    storage.prepare_dirty_writes(
                        (r0, c0),
                        (r1, c1),
                        revision,
                        |own, row, column| own.is_loaded(row, column),
                    )
                }
            };
            if !has_room {
                return Err(match self.sheets[sheet].cells.unsaved_cells_max() {
                    Some(count_max) => NoRoom::UnsavedCells { count_max },
                    None => NoRoom::Memory,
                });
            }
        }

        if self.undo_record.is_none() || mode == WriteMode::Load {
            return Ok(());
        }
        // A sheet that is gone has no id, and nobody undoes an edit there.
        let Some(sheet_id) = self.tabs.id(sheet).cloned() else {
            return Ok(());
        };
        let change = self
            .cells_before(sheet, &sheet_id, cells, parts)
            .map_err(|error| {
                debug_assert_eq!(error, BlockError::TooLarge, "the cells can be read");
                NoRoom::Memory
            })?;
        let has_unloaded_cells = self.covers_unloaded(sheet, cells);
        if let Some(record) = &mut self.undo_record {
            record.changes.extend(change);
            record.has_unloaded_cells |= has_unloaded_cells;
        }

        Ok(())
    }

    fn covers_unloaded(&self, sheet: SheetHandle, cells: EditedCells<'_>) -> bool {
        let storage = &self.sheets[sheet].cells;
        match cells {
            EditedCells::Area(area) | EditedCells::Cleared(area) => {
                let [r0, c0, r1, c1] = corners(area);
                !storage.range_fully_loaded(r0, c0, r1, c1)
            }
            EditedCells::Places(places) => places
                .iter()
                .any(|&(row, column)| !storage.is_loaded(row, column)),
        }
    }

    fn cells_before(
        &self,
        sheet: SheetHandle,
        sheet_id: &SheetId,
        cells: EditedCells<'_>,
        parts: BlockParts,
    ) -> Result<Option<Change>, BlockError> {
        let own_id = || sheet_id.clone();
        let places = match cells {
            EditedCells::Area(area) | EditedCells::Cleared(area) if parts == BlockParts::Styles => {
                let styles = self.style_runs(sheet, area).ok_or(BlockError::TooLarge)?;
                return Ok(Some(Change::Styles {
                    sheet: own_id(),
                    styles,
                }));
            }
            EditedCells::Area(area) => {
                return Ok(Some(Change::Cells {
                    sheet: own_id(),
                    first: area.first(),
                    block: Box::new(self.block_before(sheet, area, parts)?),
                }));
            }
            EditedCells::Places(places) => places
                .iter()
                .filter_map(|&(row, column)| cell_at(u32_from_usize(row), u32_from_usize(column)))
                .collect(),
            EditedCells::Cleared(area) => {
                let changed = self.cells_a_clear_changes(sheet, area, parts);
                let [r0, c0, r1, c1] = corners(area);
                let cell_count = (r1 - r0 + 1) * (c1 - c0 + 1);
                // A block holds no places, so it is smaller when it is mostly full.
                let is_mostly_full = changed.len() >= cell_count.div_ceil(2);
                if is_mostly_full && !self.covers_unloaded(sheet, cells) {
                    return self.cells_before(sheet, sheet_id, EditedCells::Area(area), parts);
                }
                changed
            }
        };
        if places.is_empty() {
            return Ok(None);
        }

        Ok(Some(Change::ScatteredCells {
            sheet: own_id(),
            cells: self.scattered_before(sheet, places, parts)?,
        }))
    }

    fn cells_a_clear_changes(
        &self,
        sheet: SheetHandle,
        area: Area,
        parts: BlockParts,
    ) -> Vec<CellPos> {
        let storage = &self.sheets[sheet].cells;
        let clears_styles = parts != BlockParts::Content;
        let holds_something = |at: &(u32, u32)| {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            let held = storage.loaded_source_at(row, column);
            held.is_some_and(|(kind, _)| {
                kind != KIND_EMPTY
                    || (clears_styles && storage.style_at(storage.index(row, column)) != 0)
            })
        };

        cells_of(area)
            .filter(holds_something)
            .filter_map(|(row, column)| cell_at(row, column))
            .collect()
    }

    pub(super) fn style_runs(&self, sheet: SheetHandle, area: Area) -> Option<StyleRuns> {
        let storage = &self.sheets[sheet].cells;
        let styles = cells_of(area).map(|at| {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            storage
                .is_loaded(row, column)
                .then(|| storage.style_at(storage.index(row, column)))
        });

        StyleRuns::new(area, styles)
    }
}

fn cell_at(row: u32, column: u32) -> Option<CellPos> {
    area_between((row, column), (row, column)).map(Area::first)
}

fn corners(area: Area) -> [usize; 4] {
    let (first, last) = (area.first(), area.last());
    [
        first.row.index(),
        first.col.index(),
        last.row.index(),
        last.col.index(),
    ]
    .map(usize_from_u32)
}

const fn rect_of(area: Area) -> DirtyRect {
    let (first, last) = (area.first(), area.last());
    DirtyRect {
        row_start: first.row.index(),
        col_start: first.col.index(),
        row_end: last.row.index(),
        col_end: last.col.index(),
    }
}

#[cfg(test)]
mod tests;
