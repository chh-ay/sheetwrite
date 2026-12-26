use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::CellStore;
use crate::calculate::all_readers;
use crate::sheet::sheet_handle::SheetHandle;
use crate::value::types::AbsCellKey;

impl CellStore {
    /// The formulas that read one of the cells, also through other formulas and the cells that
    /// arrays fill, in no order. What INDIRECT or OFFSET finds is not followed.
    pub fn all_dependents(&mut self, cells: &[(u32, CellPos)]) -> Vec<(u32, CellPos)> {
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let keys = cells.iter().map(|&(sheet, cell)| {
            let local = (cell.row.index(), cell.col.index());
            AbsCellKey::from_local(SheetHandle::from_raw(sheet), local)
        });
        let readers = all_readers(&self.sheets, &self.formula_slots, index, keys);

        readers
            .keys(&self.formula_slots)
            .filter_map(|reader| Some((reader.sheet.raw(), position(reader.row, reader.column)?)))
            .collect()
    }
}

fn position(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}
