//! What is left of a change when a sheet that its formulas name got another name before it,
//! or was removed.

use sheetwrite_base::Area;

use super::after_earlier_lines::AfterEarlier;
use super::left_cells::LeftCells;
use super::Change;
use crate::cell_block::builder::BlockError;
use crate::formula::{FormulaSheetNames, NamedSheet};
use crate::ids::SheetId;

struct AfterName<'a> {
    sheet: NamedSheet<'a>,
    formulas: &'a dyn FormulaSheetNames,
}

impl Change {
    /// # Errors
    ///
    /// When there is no room for the longer formulas.
    pub(crate) fn after_name(
        &self,
        sheet: NamedSheet<'_>,
        formulas: &dyn FormulaSheetNames,
    ) -> Result<AfterEarlier, BlockError> {
        AfterName { sheet, formulas }.left_of(self)
    }
}

/// No cell has moved.
impl LeftCells for AfterName<'_> {
    fn parts(&self, _sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        vec![(area, area)]
    }

    fn formula(&self, _sheet: &SheetId, text: &str) -> String {
        self.sheet.in_formula(text, self.formulas)
    }
}
