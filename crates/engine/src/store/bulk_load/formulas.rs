use super::super::{CellSourceWrite, CellStore};
use crate::cells::encode_str_id;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::types::{CellKey, FormulaEntry, KIND_EMPTY, KIND_FORMULA, KIND_STRING};

/// What a file last calculated. Circular formulas keep it, as in Excel.
#[derive(Debug)]
pub(crate) enum SavedResult {
    Value(u8, u64),
    Text(String),
}

impl From<(u8, u64)> for SavedResult {
    fn from((kind, payload): (u8, u64)) -> Self {
        Self::Value(kind, payload)
    }
}

#[derive(Debug)]
pub(crate) struct LoadedFormula {
    pub(crate) at: CellKey,
    /// `None` leaves the saved result as a plain value.
    pub(crate) entry: Option<FormulaEntry>,
    pub(crate) style: u32,
    pub(crate) saved: Option<SavedResult>,
}

impl CellStore {
    /// Reads a formula against the sheets, names and tables that are there now.
    pub(crate) fn parse_file_formula(
        &self,
        text: &str,
        sheet: SheetHandle,
        (row, column): CellKey,
    ) -> FormulaEntry {
        self.parse_formula_entry(text, sheet, row, column)
    }

    /// `None` where the moved text has to be parsed.
    pub(crate) fn moved_formula(
        &self,
        entry: &FormulaEntry,
        sheet: SheetHandle,
        (rows, columns): (i32, i32),
    ) -> Option<FormulaEntry> {
        entry.translated(self.name_scope(sheet), i64::from(rows), i64::from(columns))
    }

    /// Belongs between `begin_page_load` and `commit_sources`.
    pub(crate) fn load_formula(&mut self, sheet: SheetHandle, formula: LoadedFormula) -> bool {
        let row = usize_from_u32(formula.at.0);
        let column = usize_from_u32(formula.at.1);
        let saved = match formula.saved {
            Some(SavedResult::Text(text)) => (KIND_STRING, encode_str_id(self.intern(&text))),
            Some(SavedResult::Value(kind, payload)) => (kind, payload),
            None => (KIND_EMPTY, 0),
        };
        let is_formula = formula.entry.is_some();
        let (kind, payload) = if is_formula { (KIND_FORMULA, 0) } else { saved };

        let is_written = self.replace_cell_source(CellSourceWrite {
            sheet,
            row,
            column,
            kind,
            payload,
            style: formula.style,
            source: formula.entry,
            revision: None,
            hydrating: true,
        });
        if is_written && is_formula && saved.0 != KIND_EMPTY {
            self.show_saved_value(sheet, (row, column), saved);
        }

        is_written
    }
}
