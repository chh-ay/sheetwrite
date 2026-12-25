//! Whether everything that a list of writes needs fits, before the first of them.

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::Area;
use sheetwrite_document::{BlockParts, CellBlock, NoRoom, SheetId};

use super::held_cells::Place;
use crate::cell_area::area_between;
use crate::convert::usize_from_u32;
use crate::graph::DirtyRect;
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::CellStore;

/// The last row and the last column that a list writes to.
type LastLines = (usize, usize);

/// When the limit of unsaved cells is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UnsavedLimit {
    OfThisList,
    /// The list is one part of an edit, and a later part can take cells away.
    OfWholeEdit,
}

/// A cell counts once, however often the list writes it.
pub(super) struct NeededRoom<'s> {
    unsaved: FxHashMap<&'s SheetId, UnsavedCells>,
    last_lines: FxHashMap<SheetHandle, LastLines>,
    limit: UnsavedLimit,
    formula_count: usize,
}

impl NeededRoom<'_> {
    pub(super) fn new(limit: UnsavedLimit) -> Self {
        Self {
            unsaved: FxHashMap::default(),
            last_lines: FxHashMap::default(),
            limit,
            formula_count: 0,
        }
    }

    pub(super) fn reach(&mut self, sheet: SheetHandle, written: impl IntoIterator<Item = Area>) {
        let (last_row, last_column) = self.last_lines.entry(sheet).or_default();

        for area in written {
            let [_, _, row, column] = corners(area);
            *last_row = row.max(*last_row);
            *last_column = column.max(*last_column);
        }
    }
}

/// On a sheet with a data source.
#[derive(Default)]
struct UnsavedCells {
    new: FxHashSet<Place>,
    /// With those that were unsaved before, and at least as many as there are.
    written_count: usize,
}

impl CellStore {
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
        let sheet = self.tabs.with_id(sheet_id);
        let data = sheet.and_then(|handle| self.sheets.get(handle.index()));
        let Some((cells, count_max)) =
            data.and_then(|own| Some((&own.cells, own.cells.unsaved_cells_max()?)))
        else {
            return Ok(());
        };

        let held_count = cells.paged_stats().map_or(0, |stats| stats.dirty_cells);
        let is_limited = room.limit == UnsavedLimit::OfThisList;
        let of_sheet = room.unsaved.entry(sheet_id).or_default();
        for (row, column) in written {
            of_sheet.written_count += 1;
            if cells.is_cell_dirty(usize_from_u32(row), usize_from_u32(column)) {
                continue;
            }

            of_sheet.new.insert((row, column));
            if is_limited && held_count + of_sheet.new.len() > count_max {
                return Err(NoRoom::UnsavedCells { count_max });
            }
        }

        Ok(())
    }

    pub(super) fn check_sizes(&self, room: &NeededRoom<'_>) -> Result<(), NoRoom> {
        for (&sheet, &last) in &room.last_lines {
            self.size_to_hold(sheet, last)?;
        }

        Ok(())
    }

    /// Before anything reads or writes the cells of a list whose sizes are checked. A
    /// larger sheet shows the same, so it stays when the list is taken back.
    pub(super) fn grow_sheets(&mut self, room: &NeededRoom<'_>) -> Result<(), NoRoom> {
        for (&sheet, &last) in &room.last_lines {
            self.grow_to_hold(sheet, last)?;
        }

        Ok(())
    }

    /// Once this succeeds, no write of the list can fail. It fails only without
    /// memory.
    pub(super) fn reserve_room(&mut self, room: &NeededRoom<'_>, revision: u64) -> bool {
        room.unsaved.iter().all(|(sheet_id, unsaved)| {
            let sheet = self.tabs.with_id(sheet_id);
            let data = sheet.and_then(|handle| self.sheets.get_mut(handle.index()));

            data.is_some_and(|own| {
                own.cells
                    .reserve_unsaved(unsaved.new.len(), unsaved.written_count, revision)
            })
        })
    }
}

/// The cells that an edit is about to write.
#[derive(Clone, Copy, Debug)]
pub(in crate::store) enum EditedCells<'p> {
    Area(Area),
    Places(&'p [(usize, usize)]),
    /// All that are loaded. Those that hold nothing need no undo.
    Cleared(Area),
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

        if mode == WriteMode::Load {
            Ok(())
        } else {
            self.record_before(sheet, cells, parts)
        }
    }
}

pub(super) fn corners(area: Area) -> [usize; 4] {
    let (first, last) = (area.first(), area.last());
    [
        first.row.index(),
        first.col.index(),
        last.row.index(),
        last.col.index(),
    ]
    .map(usize_from_u32)
}

pub(super) const fn rect_of(area: Area) -> DirtyRect {
    let (first, last) = (area.first(), area.last());
    DirtyRect {
        row_start: first.row.index(),
        col_start: first.col.index(),
        row_end: last.row.index(),
        col_end: last.col.index(),
    }
}
