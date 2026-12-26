use sheetwrite_base::{Area, CellError, CellPos};
use sheetwrite_document::{
    BlockCell, CellBlock, CellOffset, DocumentObject, Link, ObjectType, ProtectedRange, SheetArea,
    SheetId,
};

use crate::cell_area::area_between;
use crate::cells::{payload_num, payload_str_id};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet::SheetData;
use crate::store::CellStore;
use crate::types::{
    string_from_pool_ref, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

pub(super) type Place = (u32, u32);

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

const fn link(object: &DocumentObject) -> Option<&Link> {
    if let DocumentObject::Link(own) = object {
        Some(own)
    } else {
        None
    }
}

const fn protected_range(object: &DocumentObject) -> Option<&ProtectedRange> {
    if let DocumentObject::ProtectedRange(own) = object {
        Some(own)
    } else {
        None
    }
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

    /// Row by row. A cell that shows a part of a spill holds nothing itself.
    pub(super) fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        let data = self.sheet_data(area)?;
        let [r0, c0, r1, c1] = places_of(area.area);
        let has_content = |row, column| {
            data.cells
                .loaded_source_at(row, column)
                .is_some_and(|(kind, _)| kind != KIND_EMPTY)
        };

        let mut found = None;
        let mut end = r1 + 1;
        for column in c0..=c1 {
            let mut filled = data.cells.filled_rows(column, r0..end);
            if let Some(row) = filled.find(|&row| has_content(row, column)) {
                found = Some((u32_from_usize(row), u32_from_usize(column)));
                // Only a cell further up can still come before it.
                end = row;
            }
        }
        found.and_then(|at| area_between(at, at)).map(Area::first)
    }

    /// Blank, and without a sparkline, a note, a link, or a merge or protected range that has
    /// all its cells there.
    pub(super) fn has_nothing(&self, area: &SheetArea) -> bool {
        let is_there = |own: Area| area.area.covers(own);
        let on_cells = |kind| self.objects_on(&area.sheet_id, kind, &[area.area]);
        let mut placed = [ObjectType::Note, ObjectType::Merge]
            .into_iter()
            .flat_map(on_cells)
            .filter_map(DocumentObject::only_place);
        let mut linked = on_cells(ObjectType::Link).into_iter().filter_map(link);
        let mut protected = on_cells(ObjectType::ProtectedRange)
            .into_iter()
            .filter_map(protected_range);

        self.first_cell_not_loaded(area).is_none()
            && self.first_content(area).is_none()
            && on_cells(ObjectType::SparklineGroup).is_empty()
            && !placed.any(is_there)
            && !linked.any(|own| own.areas.as_slice().iter().copied().any(is_there))
            && !protected.any(|own| own.areas.as_slice().iter().copied().all(is_there))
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
        self.sheets.get(self.tabs.with_id(&area.sheet_id)?.index())
    }

    /// A clear changes no other cells.
    pub(super) fn filled_cells(
        &self,
        sheet_id: &SheetId,
        area: Area,
    ) -> impl Iterator<Item = (u32, u32)> + '_ {
        let [r0, c0, r1, c1] = places_of(area);
        let sheet = self.tabs.with_id(sheet_id);
        let data = sheet.and_then(|handle| self.sheets.get(handle.index()));

        data.into_iter().flat_map(move |own| {
            let cells = &own.cells;
            let has_source = |row, column| {
                cells
                    .loaded_source_at(row, column)
                    .is_some_and(|(kind, _)| kind != KIND_EMPTY)
            };
            (c0..=c1).flat_map(move |column| {
                cells
                    .filled_rows(column, r0..r1 + 1)
                    .filter(move |row| has_source(*row, column))
                    .map(move |row| (u32_from_usize(row), u32_from_usize(column)))
            })
        })
    }
}
