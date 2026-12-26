use std::rc::Rc;

use rustc_hash::FxHashSet;
use sheetwrite_document::cells::Formula;
use sheetwrite_document::edit::CellInput;
use sheetwrite_document::edit::RuleAnswer;
use sheetwrite_document::edit::RuleValue;
use sheetwrite_document::edit::TriedCell;

use super::rule_formulas::{reads_single_cells, reads_whole_ranges};
use crate::calculate::cell_value;
use crate::calculate::formula_slots::FormulaResults;
use crate::calculate::matrix::range_from_ast;
use crate::calculate::settled_cell_value;
use crate::convert::usize_from_u32;
use crate::formula::formula_rewrite::translate_formula;
use crate::formula::ArrayLiteral;
use crate::formula::Ast;
use crate::formula::Func;
use crate::sheet::cells::encode_num;
use crate::sheet::cells::encode_str_id;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::value::types::CellRange;
use crate::value::types::Value;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_EMPTY;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;
use crate::view::window::CoveredCell;
use crate::view::window::FormulaRule;
use sheetwrite_base::value::CellError;

/// As many as Excel takes from a list's range.
const LIST_ENTRIES_MAX: usize = 32_767;

impl CellStore {
    /// See [`sheetwrite_document::edit::EditedWorkbook::rule_values`].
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

    /// Evaluates the formula while its cell holds the new value. Returns `None` when that can't be
    /// told on a sheet with a data source.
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
            self.sheets[sheet]
                .cells
                .restore_dense_slot(place_row, place_column, saved);
            return Some(result);
        }

        // Such a sheet can't show a value for a moment, so the formula gets it.
        let mut own_cell = OwnCell {
            sheet,
            at: (row, column),
            value,
            names: self.name_scope(sheet),
            is_told: true,
        };
        let mut seen = rule.seen_from(covered);
        own_cell.write_into(&mut seen, TakesValue::Yes);
        if !own_cell.is_told {
            return None;
        }

        let in_cell = FormulaRule::from_ast(seen);
        let place = CoveredCell::new((row, column), (row, column));
        Some(in_cell.result_at(self, sheet, place, results))
    }

    /// See [`sheetwrite_document::edit::EditedWorkbook::list_answers`].
    pub(super) fn list_answers(
        &self,
        sheet: SheetHandle,
        source: &Formula,
        written_at: (u32, u32),
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        // A list can be long, so it is read again only where it can be another one.
        let is_fixed = self.names_same_cells_everywhere(source, sheet);
        let is_same_after = |rows, columns| {
            is_fixed && translate_formula(source.as_str(), rows, columns) == source.as_str()
        };
        let (is_same_down, is_same_across) = (is_same_after(1, 0), is_same_after(0, 1));
        let mut last_read: Option<(ListPlace, List)> = None;

        cells
            .iter()
            .map(|tried| {
                let at = (tried.at.row.index(), tried.at.col.index());
                let differs_by = (
                    (!is_same_down).then_some(at.0),
                    (!is_same_across).then_some(at.1),
                );
                let (_, list) = match last_read.take() {
                    Some(read) if read.0 == differs_by => last_read.insert(read),
                    _ => {
                        let distance = |from: u32, to: u32| to.wrapping_sub(from).cast_signed();
                        let seen = translate_formula(
                            source.as_str(),
                            distance(written_at.0, at.0),
                            distance(written_at.1, at.1),
                        );
                        last_read.insert((differs_by, self.list_named_by(sheet, &seen, at)))
                    }
                };
                list.answer(&tried.value)
            })
            .collect()
    }

    /// Whether a source without relative references names the same cells in every
    /// cell. `ROW()` in it, or a name with a formula of its own, can differ.
    fn names_same_cells_everywhere(&self, source: &Formula, sheet: SheetHandle) -> bool {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "every other node differs only through its children"
        )]
        fn can_differ(node: &Ast, names: NameScope<'_>) -> bool {
            match node {
                Ast::Func(Func::Row | Func::Column, arguments, _) if arguments.is_empty() => true,
                Ast::Func(Func::Cell | Func::Single, ..) => true,
                Ast::DefinedName(..) => range_from_ast(node, names).is_none(),
                _ => node.any_child(&mut |child| can_differ(child, names)),
            }
        }

        let entry = self.parse_formula_entry(source.as_str(), sheet, 0, 0);
        let names = self.name_scope(sheet);
        entry.ast.is_some_and(|ast| !can_differ(&ast, names))
    }

    fn list_named_by(&self, sheet: SheetHandle, source: &str, at: (u32, u32)) -> List {
        let entry = self.parse_formula_entry(source, sheet, at.0, at.1);
        let Some(ast) = entry.ast else {
            return List::Entries(FxHashSet::default());
        };
        if let Some(range) = range_from_ast(&ast, self.name_scope(sheet)) {
            return self.list_in(&range);
        }

        // Such as `INDIRECT`, with which one list depends on another cell.
        match self.values_named_by(&ast, sheet, at) {
            Ok(values) => {
                let entries = values.iter().take(LIST_ENTRIES_MAX);
                if entries.clone().any(is_not_loaded) {
                    return List::NotLoaded;
                }
                List::Entries(entries.filter_map(key_of).collect())
            }
            Err(CellError::Loading | CellError::GettingData) => List::NotLoaded,
            Err(_) => List::Entries(FxHashSet::default()),
        }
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

type ListPlace = (Option<u32>, Option<u32>);

/// Excel compares the entries as texts, without regard to case.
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

struct OwnCell<'v> {
    sheet: SheetHandle,
    at: (u32, u32),
    value: &'v CellInput<'v>,
    names: NameScope<'v>,
    /// Whether the formula with the value says the same as the cell would.
    is_told: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TakesValue {
    Yes,
    /// The function wants the cell itself, or counts a text in a cell in another
    /// way than a written one.
    No,
}

impl OwnCell<'_> {
    /// Returns whether the formula names the cell.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "what isn't known to be safe can't be told"
    )]
    fn write_into(&mut self, node: &mut Ast, takes_value: TakesValue) -> bool {
        match node {
            Ast::Cell(..) | Ast::AbsCell(..) => self.write_in_place(node, takes_value),
            Ast::Range(..) | Ast::AbsRange(..) | Ast::DefinedName(..) | Ast::Structured(_) => {
                self.is_told &= self.is_beside(node);
                false
            }
            Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::InvalidRef
            | Ast::Array(_) => false,
            Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..) => {
                node.fold_children_mut(&mut |child| self.write_into(child, TakesValue::Yes))
            }
            Ast::Func(function, ..)
                if reads_single_cells(*function) || reads_whole_ranges(*function) =>
            {
                let called = *function;
                let mut place = 0;

                node.fold_children_mut(&mut |child| {
                    let argument = argument_takes_value(called, place);
                    place += 1;
                    self.write_into(child, argument)
                })
            }
            _ => {
                self.is_told = false;
                false
            }
        }
    }

    fn write_in_place(&mut self, node: &mut Ast, takes_value: TakesValue) -> bool {
        if self.is_beside(node) {
            return false;
        }
        if takes_value == TakesValue::No {
            self.is_told = false;
            return false;
        }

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
        true
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is a name or a table, which the store resolves"
    )]
    fn is_beside(&self, node: &Ast) -> bool {
        let (row, column) = self.at;
        match *node {
            Ast::Cell(own_row, own_column, _) => (own_row, own_column) != self.at,
            Ast::AbsCell(named, own_row, own_column, _) => {
                named.handle != self.sheet || (own_row, own_column) != self.at
            }
            Ast::Range(r0, c0, r1, c1, _) => {
                !((r0..=r1).contains(&row) && (c0..=c1).contains(&column))
            }
            _ => range_from_ast(node, self.names).is_some_and(|range| {
                range.sheet != self.sheet
                    || !(range.row_start..=range.row_end).contains(&row)
                    || !(range.col_start..=range.col_end).contains(&column)
            }),
        }
    }
}

/// `COUNTIF` compares with its second argument, and the lookups look for their
/// first.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the other functions take a value in every place or in none"
)]
const fn argument_takes_value(function: Func, place: usize) -> TakesValue {
    let is_value = match function {
        Func::CountIf | Func::CountIfs => place % 2 == 1,
        Func::Match | Func::VLookup | Func::HLookup => place != 1,
        _ => reads_single_cells(function),
    };

    if is_value {
        TakesValue::Yes
    } else {
        TakesValue::No
    }
}
