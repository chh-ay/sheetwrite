//! What each formula gives alone: calculated from the values that the other
//! cells show. A sheet is right when every formula shows that, whatever was
//! calculated first.

use super::array::ast_produces_array;
use super::matrix::EvalMatrix;
use super::place::FormulaOriginGuard;
use super::{cell_value, not_loaded, EvalPass};
use crate::formula_slots::{FormulaId, FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::tests::support::shown;
use crate::types::{AbsCellKey, FormulaError, Value};

/// Functions that give another result each time they run.
const CHANGING: [&str; 9] = [
    "NOW(",
    "TODAY(",
    "RAND(",
    "RANDBETWEEN(",
    "RANDARRAY(",
    "CELL(",
    "INFO(",
    "WEBSERVICE(",
    "RTD(",
];

/// The formulas looked at, and a line for each that shows something else than
/// it gives alone.
#[derive(Default)]
pub(crate) struct AloneCheck {
    pub(crate) checked: usize,
    pub(crate) wrong: Vec<String>,
}

impl CellStore {
    /// Whether `id` shows 0 because of a circular reference. A spill whose loop
    /// closes through another formula shows its own result beside that 0.
    fn is_0_of_a_loop(&self, id: FormulaId, key: AbsCellKey) -> bool {
        let spills = &self.sheets[key.sheet].spill;
        let mut through_spills = self.circular.spill_loops().iter().flatten();
        self.circular.formulas().contains(id)
            || (spills.installed(key.local()).is_none() && through_spills.any(|&other| other == id))
    }

    /// Checks every formula but those that show 0 because of a circular
    /// reference and those that change on their own.
    pub(crate) fn check_alone(&self) -> AloneCheck {
        let mut check = AloneCheck::default();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if !self.is_live(sheet) {
                continue;
            }
            for id in data.formulas.ids() {
                let Some(key) = self.formula_slots.location(id) else {
                    continue;
                };
                let (row, column) = (key.row as usize, key.column as usize);
                let source = self.formula_source(sheet.raw(), row, column);
                let source = source.unwrap_or_default();
                let upper = source.to_uppercase();
                let changes = CHANGING.iter().any(|name| upper.contains(name));
                if changes || self.is_0_of_a_loop(id, key) {
                    continue;
                }

                check.checked += 1;
                if let Some(difference) = self.difference_alone(id, key) {
                    let at = format!("{}!R{}C{}", sheet.raw(), row + 1, column + 1);
                    check.wrong.push(format!("{at} {source}: {difference}"));
                }
            }
        }
        check
    }

    fn difference_alone(&self, id: FormulaId, key: AbsCellKey) -> Option<String> {
        let result = self.result_alone(id, key)?;
        let sheet = key.sheet.raw();
        let (row, column) = (key.row as usize, key.column as usize);
        let anchor = shown(self, sheet, row, column);
        let matrix = match result {
            Ok(matrix) => matrix,
            Err(error) => {
                let error = error.shown_text();
                return (anchor != error).then(|| format!("shows {anchor}, alone {error}"));
            }
        };

        let is_array = matrix.values.len() > 1;
        if anchor == FormulaError::Spill.shown_text() && is_array {
            let is_free = |at: usize| {
                let (down, right) = (at / matrix.columns, at % matrix.columns);
                at == 0 || shown(self, sheet, row + down, column + right).is_empty()
            };
            let has_blockers = self.sheets[key.sheet].spill.has_blockers()
                || SpillRange::new(key.local(), matrix.rows, matrix.columns)
                    .is_none_or(|range| self.spill_meets_table(key.sheet, range));
            let fits = !has_blockers && (0..matrix.values.len()).all(is_free);
            return fits.then(|| "shows #SPILL!, but nothing is in its way".to_owned());
        }

        matrix.values.iter().enumerate().find_map(|(at, value)| {
            let (down, right) = (at / matrix.columns, at % matrix.columns);
            let shows = shown(self, sheet, row + down, column + right);
            let alone = text_of(value);
            (!is_same(&shows, &alone))
                .then(|| format!("+{down},{right} shows {shows:?}, alone {alone:?}"))
        })
    }

    /// `None` while the formula waits for cells that aren't loaded.
    fn result_alone(
        &self,
        id: FormulaId,
        key: AbsCellKey,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        let entry = self.formula_slots.get(id)?;
        let Some(ast) = &entry.ast else {
            return Some(Err(entry.source_error().unwrap_or(FormulaError::Value)));
        };
        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();
        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };

        let _origin = FormulaOriginGuard::push(key.local());
        let calculation = not_loaded::Calculation::start();
        let resolved = self.resolve_spill_refs(ast, key.sheet, &mut pass, 0);
        let is_array = ast_produces_array(&resolved, pass.shapes(self.name_scope(key.sheet)));
        let array = is_array
            .then(|| self.eval_dynamic_array(&resolved, key.sheet, &mut pass, 0))
            .flatten();
        let result = array.unwrap_or_else(|| {
            match cell_value(self.eval_ast(&resolved, key.sheet, &mut pass, 0)) {
                Value::Error(error) => Err(error),
                value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                    Ok(EvalMatrix::new(1, 1, vec![value]))
                }
            }
        });
        (!calculation.waits()).then_some(result)
    }
}

/// As [`shown`] writes a cell with this value.
fn text_of(value: &Value) -> String {
    match value {
        Value::Number(number) => number.to_string(),
        Value::Text(text) => text.to_string(),
        Value::Bool(is_true) => if *is_true { "TRUE" } else { "FALSE" }.to_owned(),
        Value::Blank => String::new(),
        Value::Error(error) => error.shown_text().to_owned(),
    }
}

/// An empty element of an array shows as 0, and a sum over the same cells can
/// differ in its last digits when it was added up in another order.
fn is_same(shows: &str, alone: &str) -> bool {
    if shows == alone || (shows == "0" && alone.is_empty()) {
        return true;
    }
    match (shows.parse::<f64>(), alone.parse::<f64>()) {
        (Ok(shows), Ok(alone)) => {
            (shows - alone).abs() <= 1e-9 * shows.abs().max(alone.abs()).max(1.0)
        }
        _ => false,
    }
}
