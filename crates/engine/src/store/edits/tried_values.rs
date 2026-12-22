//! Validation rules on values that an edit wants to write.

use std::rc::Rc;

use rustc_hash::FxHashSet;
use sheetwrite_document::{CellInput, Formula, RuleAnswer, RuleValue, TriedCell};

use crate::calc::{ArrayLiteral, Ast};
use crate::cells::{encode_num, encode_str_id};
use crate::convert::usize_from_u32;
use crate::eval::matrix::range_from_ast;
use crate::eval::{cell_value, settled_cell_value};
use crate::formula_rewrite::translate_formula;
use crate::formula_slots::FormulaResults;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, Value, KIND_BOOL, KIND_EMPTY, KIND_NUMBER, KIND_STRING};
use crate::window::{CoveredCell, FormulaRule};
use sheetwrite_base::CellError;

/// As many as Excel takes from a list's range.
const LIST_ENTRIES_MAX: usize = 32_767;

impl CellStore {
    /// See [`sheetwrite_document::EditedWorkbook::rule_values`].
    pub(super) fn rule_values(
        &mut self,
        sheet: SheetHandle,
        formula: &Formula,
        written_at: (u32, u32),
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        let Some(rule) = FormulaRule::new(self, formula.as_str(), sheet) else {
            return vec![RuleValue::Other; cells.len()];
        };

        let mut results = FormulaResults::default();
        cells
            .iter()
            .map(|tried| {
                let target = (tried.at.row.index(), tried.at.col.index());
                let covered = CoveredCell::new(target, written_at);
                self.value_with((sheet, &rule), covered, &tried.value, &mut results)
                    .map_or(RuleValue::NotLoaded, rule_value)
            })
            .collect()
    }

    /// What the formula gives while its cell holds the new value. `None` when that
    /// can't be told on a sheet with a data source.
    fn value_with(
        &mut self,
        (sheet, rule): (SheetHandle, &FormulaRule),
        covered: CoveredCell,
        value: &CellInput<'_>,
        results: &mut FormulaResults,
    ) -> Option<Value> {
        let (kind, payload) = match value {
            CellInput::Number(number) => (KIND_NUMBER, encode_num(*number)),
            CellInput::Bool(is_true) => (KIND_BOOL, encode_num(f64::from(u8::from(*is_true)))),
            CellInput::Text(text) => (KIND_STRING, encode_str_id(self.intern(text))),
            CellInput::Blank | CellInput::Formula(_) | CellInput::Error(_) => (KIND_EMPTY, 0),
        };
        let (row, column) = covered.target();
        let (place_row, place_column) = (usize_from_u32(row), usize_from_u32(column));

        let shown = self.sheets.get_mut(sheet.index()).and_then(|data| {
            data.cells
                .show_dense_trial(place_row, place_column, kind, payload)
        });
        if let Some(saved) = shown {
            let result = rule.result_at(self, sheet, covered, results);
            if let Some(data) = self.sheets.get_mut(sheet.index()) {
                data.cells
                    .restore_dense_slot(place_row, place_column, saved);
            }
            return Some(result);
        }

        // Such a sheet can't show a value for a moment, so the formula gets it.
        let mut own_cell = OwnCell {
            sheet,
            at: (row, column),
            value,
            is_in_range: false,
        };
        let mut seen = rule.seen_from(covered);
        own_cell.write_into(&mut seen);
        if own_cell.is_in_range {
            return None;
        }

        let in_cell = FormulaRule::from_ast(seen);
        let place = CoveredCell::new((row, column), (row, column));
        Some(in_cell.result_at(self, sheet, place, results))
    }

    /// See [`sheetwrite_document::EditedWorkbook::list_answers`].
    pub(super) fn list_answers(
        &self,
        sheet: SheetHandle,
        source: &Formula,
        written_at: (u32, u32),
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        // Without a relative reference, every cell has the same list.
        if translate_formula(source.as_str(), 1, 1) == source.as_str() {
            let list = self.list_named_by(sheet, source.as_str());
            return cells
                .iter()
                .map(|tried| list.answer(&tried.value))
                .collect();
        }

        let mut known: Option<(String, List)> = None;
        cells
            .iter()
            .map(|tried| {
                let distance = |from: u32, to: u32| to.wrapping_sub(from).cast_signed();
                let seen = translate_formula(
                    source.as_str(),
                    distance(written_at.0, tried.at.row.index()),
                    distance(written_at.1, tried.at.col.index()),
                );

                // Cells beside each other often have the same list.
                let list = match known.take() {
                    Some((text, list)) if text == seen => list,
                    _ => self.list_named_by(sheet, &seen),
                };
                let answer = list.answer(&tried.value);
                known = Some((seen, list));
                answer
            })
            .collect()
    }

    fn list_named_by(&self, sheet: SheetHandle, source: &str) -> List {
        let entry = self.parse_formula_entry(source, sheet, 0, 0);
        let named = entry
            .ast
            .and_then(|ast| range_from_ast(&ast, self.name_scope(sheet)));

        named.map_or_else(
            || List::Entries(FxHashSet::default()),
            |range| self.list_in(&range),
        )
    }

    fn list_in(&self, range: &CellRange) -> List {
        let mut entries = FxHashSet::default();
        let Some(data) = self.sheets.get(range.sheet.index()) else {
            return List::Entries(entries);
        };

        let row_end = usize_from_u32(range.row_end).min(data.cells.row_count().saturating_sub(1));
        let column_end = usize_from_u32(range.col_end).min(data.cells.n_cols().saturating_sub(1));
        let rows = usize_from_u32(range.row_start)..=row_end;
        let first_column = usize_from_u32(range.col_start);
        let places = rows.flat_map(|row| (first_column..=column_end).map(move |at| (row, at)));
        for (row, column) in places.take(LIST_ENTRIES_MAX) {
            let value = settled_cell_value(data, &self.strings, row, column, &self.formula_slots);
            if is_not_loaded(&value) {
                return List::NotLoaded;
            }
            entries.extend(key_of(&value));
        }

        List::Entries(entries)
    }
}

/// The entries of a list as Excel compares them: as texts, without regard to
/// case.
enum List {
    Entries(FxHashSet<String>),
    NotLoaded,
}

impl List {
    fn answer(&self, value: &CellInput<'_>) -> RuleAnswer {
        let Self::Entries(entries) = self else {
            return RuleAnswer::NotLoaded;
        };

        let tried = match value {
            CellInput::Number(number) => Value::Number(*number),
            CellInput::Bool(is_true) => Value::Bool(*is_true),
            CellInput::Text(text) => Value::text(&**text),
            CellInput::Blank | CellInput::Formula(_) | CellInput::Error(_) => Value::Blank,
        };
        if key_of(&tried).is_some_and(|key| entries.contains(&key)) {
            RuleAnswer::Passes
        } else {
            RuleAnswer::Fails
        }
    }
}

fn key_of(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.to_uppercase()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(true) => Some("TRUE".to_owned()),
        Value::Bool(false) => Some("FALSE".to_owned()),
        Value::Error(error) => Some(error.shown_text().to_owned()),
        Value::Blank => None,
    }
}

const fn is_not_loaded(value: &Value) -> bool {
    matches!(
        value,
        Value::Error(CellError::Loading | CellError::GettingData)
    )
}

fn rule_value(result: Value) -> RuleValue {
    match cell_value(result) {
        Value::Number(number) => RuleValue::Number(number),
        Value::Bool(true) => RuleValue::True,
        Value::Bool(false) => RuleValue::False,
        value if is_not_loaded(&value) => RuleValue::NotLoaded,
        Value::Text(_) | Value::Blank | Value::Error(_) => RuleValue::Other,
    }
}

/// The cell of a rule and its new value.
struct OwnCell<'v> {
    sheet: SheetHandle,
    at: (u32, u32),
    value: &'v CellInput<'v>,
    /// A range that the formula reads covers the cell.
    is_in_range: bool,
}

impl OwnCell<'_> {
    /// Puts the value where the formula names the cell.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is walked through its children"
    )]
    fn write_into(&mut self, node: &mut Ast) -> bool {
        let covers = |r0: u32, c0: u32, r1: u32, c1: u32| {
            (r0..=r1).contains(&self.at.0) && (c0..=c1).contains(&self.at.1)
        };

        let is_own = match *node {
            Ast::Cell(row, column, _) => (row, column) == self.at,
            Ast::AbsCell(named, row, column, _) => {
                named.handle == self.sheet && (row, column) == self.at
            }
            Ast::Range(r0, c0, r1, c1, _) => {
                self.is_in_range |= covers(r0, c0, r1, c1);
                false
            }
            Ast::AbsRange(named, r0, c0, r1, c1, _) => {
                self.is_in_range |= named.handle == self.sheet && covers(r0, c0, r1, c1);
                false
            }
            _ => return node.fold_children_mut(&mut |child| self.write_into(child)),
        };
        if is_own {
            *node = match self.value {
                CellInput::Number(number) => Ast::Num(*number),
                CellInput::Bool(is_true) => Ast::Bool(*is_true),
                CellInput::Text(text) => Ast::Str(text.as_ref().into()),
                // What an empty cell gives. A missing argument would be something else.
                CellInput::Blank | CellInput::Formula(_) | CellInput::Error(_) => {
                    Ast::Array(Box::new(ArrayLiteral {
                        columns: 1,
                        values: Rc::from([Value::Blank]),
                    }))
                }
            };
        }

        is_own
    }
}
