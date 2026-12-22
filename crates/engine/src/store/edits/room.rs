//! Whether everything that a list of writes needs fits, before the first of them.

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::Area;
use sheetwrite_document::{CellBlock, CellStep, NoRoom, SheetId};

use super::held_cells::{cells_of, Place};
use crate::convert::usize_from_u32;
use crate::store::CellStore;

/// A cell counts once, however often the list writes it.
#[derive(Default)]
pub(super) struct NeededRoom<'s> {
    unsaved: FxHashMap<&'s SheetId, UnsavedCells>,
    formula_count: usize,
}

/// On a sheet with a data source.
#[derive(Default)]
struct UnsavedCells {
    new: FxHashSet<Place>,
    /// With those that were unsaved before, and at least as many as there are.
    written_count: usize,
}

impl CellStore {
    pub(super) fn check_room_for(&self, steps: &[CellStep]) -> Result<(), NoRoom> {
        let mut room = NeededRoom::default();

        for step in steps {
            match step {
                CellStep::Write { area, block } => {
                    let written = cells_of(area.area);
                    self.add_written(&mut room, &area.sheet_id, written)?;
                    self.add_formulas(&mut room, block)?;
                }
                CellStep::Clear(area) => self.add_cleared(&mut room, &area.sheet_id, area.area)?,
            }
        }

        Ok(())
    }

    pub(super) fn add_cleared<'s>(
        &self,
        room: &mut NeededRoom<'s>,
        sheet_id: &'s SheetId,
        area: Area,
    ) -> Result<(), NoRoom> {
        self.add_written(room, sheet_id, self.filled_cells(sheet_id, area))
    }

    pub(super) fn add_formulas(
        &self,
        room: &mut NeededRoom<'_>,
        block: &CellBlock,
    ) -> Result<(), NoRoom> {
        room.formula_count += block.content().map_or(0, |content| content.formula_count());

        if self.formula_slots.can_allocate_all(room.formula_count) {
            Ok(())
        } else {
            Err(NoRoom::Formulas)
        }
    }

    pub(super) fn add_written<'s>(
        &self,
        room: &mut NeededRoom<'s>,
        sheet_id: &'s SheetId,
        written: impl Iterator<Item = Place>,
    ) -> Result<(), NoRoom> {
        let sheet = self.sheet_with_id(sheet_id);
        let data = sheet.and_then(|handle| self.sheets.get(handle.index()));
        let Some((cells, count_max)) =
            data.and_then(|own| Some((&own.cells, own.cells.unsaved_cells_max()?)))
        else {
            return Ok(());
        };

        let held_count = cells.paged_stats().map_or(0, |stats| stats.dirty_cells);
        let of_sheet = room.unsaved.entry(sheet_id).or_default();
        for (row, column) in written {
            of_sheet.written_count += 1;
            if cells.is_cell_dirty(usize_from_u32(row), usize_from_u32(column)) {
                continue;
            }

            of_sheet.new.insert((row, column));
            if held_count + of_sheet.new.len() > count_max {
                return Err(NoRoom::UnsavedCells { count_max });
            }
        }

        Ok(())
    }

    /// Once this succeeds, no write of the list can fail. It fails only without
    /// memory.
    pub(super) fn reserve_room(&mut self, room: &NeededRoom<'_>, revision: u64) -> bool {
        room.unsaved.iter().all(|(sheet_id, unsaved)| {
            let sheet = self.sheet_with_id(sheet_id);
            let data = sheet.and_then(|handle| self.sheets.get_mut(handle.index()));

            data.is_some_and(|own| {
                own.cells
                    .reserve_unsaved(unsaved.new.len(), unsaved.written_count, revision)
            })
        })
    }
}
