//! Only for the trial with the engine in two files: stands in for opening a document, until
//! that is written. It reads no formula and calculates nothing.

use sheetwrite_document::SheetId;

use super::bulk_load::{RowBlock, SheetLoad};
use super::CellStore;
use crate::cells::{encode_num, StyledCell};
use crate::types::{KIND_NUMBER, KIND_STRING};

impl CellStore {
    /// Adds the sheet `name` with `columns` columns. Row by row, a cell is the next of `numbers`,
    /// or the next line of `texts` where that number isn't finite. `false` when it can't.
    pub fn trial_open(
        &mut self,
        id: &str,
        name: &str,
        columns: usize,
        numbers: &[f64],
        texts: &str,
    ) -> bool {
        let Some(sheet_id) = SheetId::new(id) else {
            return false;
        };
        if columns == 0 {
            return false;
        }

        let mut load = SheetLoad::new(numbers.len().next_multiple_of(columns));
        let mut block = RowBlock::default();
        let mut lines = texts.lines();
        for row in numbers.chunks(columns) {
            for &number in row {
                let (kind, payload) = if number.is_finite() {
                    (KIND_NUMBER, encode_num(number))
                } else {
                    (KIND_STRING, load.text(lines.next().unwrap_or_default()))
                };
                block.push_cell(StyledCell {
                    kind,
                    payload,
                    style: 0,
                });
            }
            block.end_row();
        }
        if load.append(block).is_err() {
            return false;
        }

        let Ok(sheet) = self.add_sheet_for(columns, load.rows(), None) else {
            return false;
        };
        let Some(name_key) = self.tabs.admitted_name_key(sheet, name) else {
            return false;
        };
        if !self.objects.name_sheet(&sheet_id, None, name) {
            return false;
        }

        self.tabs.rename(sheet, sheet_id, name, name_key);
        load.attach(self, sheet, &[0]).is_ok()
    }
}
