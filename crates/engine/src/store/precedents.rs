//! These answer as Excel's Trace Precedents and Trace Dependents do.

use sheetwrite_base::{Area, CellPos, Col, Row};

use super::CellStore;
use crate::eval::{all_readers, direct_readers};
use crate::sheet_handle::SheetHandle;
use crate::types::{AbsCellKey, CellRange};

impl CellStore {
    /// Lists single cells first, then ranges, each with the handle of its sheet. Defined names and
    /// table references are given as the cells they stand for; what INDIRECT or OFFSET finds is not
    /// listed. A cell without a formula has none, also when a spill fills it.
    pub fn precedents(&self, sheet: u32, cell: CellPos) -> Vec<(u32, Area)> {
        let Some(entry) = self
            .sheets
            .get(SheetHandle::from_raw(sheet).index())
            .and_then(|data| data.formulas.get(local(cell), &self.formula_slots))
        else {
            return Vec::new();
        };

        let cells =
            entry.reads.cells.iter().map(|&read| {
                CellRange::new(read.sheet, read.row, read.column, read.row, read.column)
            });
        cells
            .chain(entry.reads.ranges.iter().copied())
            .filter_map(|range| Some((range.sheet.raw(), area(range)?)))
            .collect()
    }

    /// Lists the formulas that read it alone or in a range, in the order of sheets, rows and
    /// columns. The first call after an edit brings the dependency index up to date.
    pub fn dependents(&mut self, sheet: u32, cell: CellPos) -> Vec<(u32, CellPos)> {
        let handle = SheetHandle::from_raw(sheet);
        if !self.is_live(handle) {
            return Vec::new();
        }

        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let cells = [local(cell)];
        let mut readers: Vec<AbsCellKey> = direct_readers(index, handle, &cells)
            .into_iter()
            .filter_map(|id| self.formula_slots.location(id))
            .collect();
        readers.sort_unstable_by_key(|reader| (reader.sheet, reader.row, reader.column));

        readers
            .into_iter()
            .filter_map(|reader| Some((reader.sheet.raw(), position(reader.row, reader.column)?)))
            .collect()
    }

    /// The formulas that read one of the cells, also through other formulas and the cells that
    /// arrays fill, in no order. What INDIRECT or OFFSET finds is not followed.
    pub fn all_dependents(&mut self, cells: &[(u32, CellPos)]) -> Vec<(u32, CellPos)> {
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let keys = cells.iter().map(|&(sheet, cell)| {
            AbsCellKey::from_local(SheetHandle::from_raw(sheet), local(cell))
        });
        let readers = all_readers(&self.sheets, &self.formula_slots, index, keys);

        readers
            .keys(&self.formula_slots)
            .filter_map(|reader| Some((reader.sheet.raw(), position(reader.row, reader.column)?)))
            .collect()
    }
}

const fn local(cell: CellPos) -> (u32, u32) {
    (cell.row.index(), cell.col.index())
}

fn position(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

fn area(range: CellRange) -> Option<Area> {
    let first = position(range.row_start, range.col_start)?;
    let last = position(range.row_end, range.col_end)?;
    Some(Area::new(first, last))
}
