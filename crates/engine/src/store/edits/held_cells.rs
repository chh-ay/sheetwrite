//! What cells hold now, compared with what an edit writes.

use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, CellError, CellPos};
use sheetwrite_document::{BlockCell, CellBlock, CellOffset, CellStep, NoRoom, SheetArea, SheetId};

use crate::cell_move::area_between;
use crate::cells::{payload_num, payload_str_id};
use crate::convert::usize_from_u32;
use crate::sheet::SheetData;
use crate::store::CellStore;
use crate::types::{
    string_from_pool_ref, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

type CountedCells<'s> = FxHashSet<(&'s SheetId, (u32, u32))>;

/// Down each column.
pub(super) fn cells_of(area: Area) -> impl Iterator<Item = (u32, u32)> {
    let rows = area.first().row.index()..=area.last().row.index();
    let columns = area.first().col.index()..=area.last().col.index();

    columns.flat_map(move |column| rows.clone().map(move |row| (row, column)))
}

fn places_of(area: Area) -> [usize; 4] {
    let (first, last) = (area.first(), area.last());
    [
        first.row.index(),
        first.col.index(),
        last.row.index(),
        last.col.index(),
    ]
    .map(usize_from_u32)
}

impl CellStore {
    pub(super) fn first_cell_not_loaded(&self, area: &SheetArea) -> Option<CellPos> {
        let data = self.sheet_data(area)?;
        let [r0, c0, r1, c1] = places_of(area.area);
        if data.cells.range_fully_loaded(r0, c0, r1, c1) {
            return None;
        }

        let unloaded = cells_of(area.area).find(|&(row, column)| {
            !data
                .cells
                .is_loaded(usize_from_u32(row), usize_from_u32(column))
        });
        unloaded
            .and_then(|at| area_between(at, at))
            .map(Area::first)
    }

    /// A cell that shows a part of a spill holds nothing itself.
    pub(super) fn is_area_blank(&self, area: &SheetArea) -> bool {
        let Some(data) = self.sheet_data(area) else {
            return false;
        };
        let [r0, c0, r1, c1] = places_of(area.area);

        data.cells.range_fully_loaded(r0, c0, r1, c1)
            && (c0..=c1).all(|column| {
                let mut filled = data
                    .cells
                    .filled_rows(column, r0)
                    .take_while(|row| *row <= r1);
                filled.all(|row| {
                    data.cells.source_kind_at(data.cells.index(row, column)) == KIND_EMPTY
                })
            })
    }

    pub(super) fn holds_block(&self, area: &SheetArea, block: &CellBlock) -> bool {
        let (Some(data), Some(content)) = (self.sheet_data(area), block.content()) else {
            return false;
        };
        let first = area.area.first();

        cells_of(area.area).all(|(row, column)| {
            let offset = CellOffset {
                row: row - first.row.index(),
                column: column - first.col.index(),
            };
            content
                .cell(offset)
                .is_some_and(|cell| self.holds_cell(data, (row, column), cell))
        })
    }

    fn holds_cell(
        &self,
        data: &SheetData,
        (row, column): (u32, u32),
        wanted: BlockCell<'_>,
    ) -> bool {
        let held = data
            .cells
            .loaded_source_at(usize_from_u32(row), usize_from_u32(column));
        let Some((kind, payload)) = held else {
            return false;
        };

        match wanted {
            BlockCell::Blank => kind == KIND_EMPTY,
            BlockCell::Number(number) => {
                kind == KIND_NUMBER && payload_num(payload).to_bits() == number.to_bits()
            }
            BlockCell::Bool(is_true) => {
                kind == KIND_BOOL && (payload_num(payload) != 0.0) == is_true
            }
            BlockCell::Text(text) => {
                kind == KIND_STRING
                    && string_from_pool_ref(&self.strings, payload_str_id(payload)) == Some(text)
            }
            BlockCell::Error(error) => {
                kind == KIND_ERROR && CellError::from_stored(payload) == Some(error)
            }
            BlockCell::Formula(formula) => {
                let entry = data.formulas.get((row, column), &self.formula_slots);
                kind == KIND_FORMULA
                    && entry.is_some_and(|own| own.source(&self.written_names()) == formula.text())
            }
            BlockCell::NotLoaded => false,
        }
    }

    pub(super) fn sheet_data(&self, area: &SheetArea) -> Option<&SheetData> {
        self.sheets.get(self.sheet_with_id(&area.sheet_id)?.index())
    }

    pub(super) fn check_room_for(&self, steps: &[CellStep]) -> Result<(), NoRoom> {
        let mut counted = FxHashSet::default();
        steps
            .iter()
            .try_for_each(|step| self.check_room_on_sheet(step.area(), &mut counted))
    }

    /// `counted` has the cells of the earlier steps: a cell counts once.
    fn check_room_on_sheet<'s>(
        &self,
        area: &'s SheetArea,
        counted: &mut CountedCells<'s>,
    ) -> Result<(), NoRoom> {
        let Some(cells) = self.sheet_data(area).map(|data| &data.cells) else {
            return Ok(());
        };
        let Some(count_max) = cells.unsaved_cells_max() else {
            return Ok(());
        };

        let of_sheet = counted.iter().filter(|(id, _)| **id == area.sheet_id);
        let held = cells.paged_stats().map_or(0, |stats| stats.dirty_cells);
        let mut count = held + of_sheet.count();
        let is_unsaved =
            |(row, column)| cells.is_cell_dirty(usize_from_u32(row), usize_from_u32(column));

        // A clear can name millions of cells, so this stops at the first too many.
        for cell in cells_of(area.area).filter(|cell| !is_unsaved(*cell)) {
            count += usize::from(counted.insert((&area.sheet_id, cell)));
            if count > count_max {
                return Err(NoRoom::UnsavedCells { count_max });
            }
        }

        Ok(())
    }
}
