//! Which new values break a validation rule. Formulas and errors aren't checked,
//! as in Excel. Rules read the cells as the earlier edits of the list left them,
//! with the new value in its own cell.

use std::iter::repeat;

use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

use crate::cells::block_area::cells_of;
use crate::cells::formula::Formula;
use crate::cells::scalar_value::ScalarValue;
use crate::document::ids::SheetId;
use crate::edit::edits::cell_input::CellInput;
use crate::edit::edits::workbook::EditedWorkbook;
use crate::edit::edits::workbook::RuleAnswer;
use crate::edit::edits::workbook::RuleValue;
use crate::edit::edits::workbook::TriedCell;
use crate::record::write_number;
use crate::rule::comparison::RuleComparison;
use crate::rule::comparison::RuleOperand;
use crate::rule::validation_rule::CheckboxCondition;
use crate::rule::validation_rule::ComparedCondition;
use crate::rule::validation_rule::ListItems;
use crate::rule::validation_rule::ValidationCondition;
use crate::rule::validation_rule::ValidationRule;

/// So many cells are asked about at once. A rule can cover a whole sheet, and
/// then all its cells together would need too much memory.
const ASKED_CELL_COUNT_MAX: usize = 65_536;

/// Cells that lie together in one column and get the same answer.
pub(super) struct CheckedCells {
    pub(super) area: Area,
    pub(super) answer: RuleAnswer,
}

/// A rule that says something about a wrong value.
#[derive(Clone, Copy)]
pub(super) struct ActiveRule<'w> {
    pub(super) rule: &'w ValidationRule,
    pub(super) condition: &'w ValidationCondition,
}

/// What the cells hold after the edit.
#[derive(Clone, Copy)]
pub(super) enum NewContent<'a> {
    Cleared,
    /// `None` for a cell that gets nothing.
    Values(&'a dyn Fn(CellPos) -> Option<CellInput<'a>>),
}

impl<'w> ActiveRule<'w> {
    pub(super) fn new(rule: &'w ValidationRule) -> Option<Self> {
        let condition = rule.condition.as_ref()?;
        (!rule.alert.is_off).then_some(Self { rule, condition })
    }
}

/// The cells of the pieces whose new content doesn't pass.
pub(super) fn failing_cells(
    workbook: &dyn EditedWorkbook,
    sheet_id: &SheetId,
    active: ActiveRule<'_>,
    pieces: &[Area],
    content: NewContent<'_>,
) -> Vec<CheckedCells> {
    let ActiveRule { rule, condition } = active;
    let own = rule.areas.as_slice();
    let places = pieces
        .iter()
        .flat_map(|piece| own.iter().filter_map(|cells| cells.intersection(*piece)));

    let value_at = match content {
        // A clear can cover a whole sheet, so this looks at no single cell.
        NewContent::Cleared => {
            return places
                .filter(|_| rule.refuses_blank && refuses_cleared(condition))
                .map(|area| CheckedCells {
                    area,
                    answer: RuleAnswer::Fails,
                })
                .collect();
        }
        NewContent::Values(value_at) => value_at,
    };
    let mut cells = places
        .flat_map(cells_of)
        .filter_map(|at| value_at(at).map(|value| TriedCell { at, value }))
        .filter(|cell| match cell.value {
            CellInput::Formula(_) | CellInput::Error(_) => false,
            CellInput::Blank => rule.refuses_blank,
            CellInput::Number(_) | CellInput::Bool(_) | CellInput::Text(_) => true,
        });

    let mut failing = Vec::new();
    loop {
        let tried: Vec<TriedCell<'_>> = cells.by_ref().take(ASKED_CELL_COUNT_MAX).collect();
        if tried.is_empty() {
            return failing;
        }

        let check = Check {
            workbook,
            sheet_id,
            written_at: rule.areas.first_cell(),
            tried: &tried,
        };
        add_failing(&mut failing, &tried, check.answers(condition));
    }
}

/// A formula isn't asked about a clear.
const fn refuses_cleared(condition: &ValidationCondition) -> bool {
    match condition {
        ValidationCondition::Formula(_) => false,
        ValidationCondition::List(list) => !list.allows_others,
        ValidationCondition::WholeNumber(_)
        | ValidationCondition::Decimal(_)
        | ValidationCondition::Date(_)
        | ValidationCondition::Time(_)
        | ValidationCondition::TextLength(_)
        | ValidationCondition::Checkbox(_) => true,
    }
}

/// One question about many cells.
struct Check<'c, 'v> {
    workbook: &'c dyn EditedWorkbook,
    sheet_id: &'c SheetId,
    written_at: CellPos,
    tried: &'c [TriedCell<'v>],
}

impl Check<'_, '_> {
    /// One for each tried cell.
    fn answers(&self, condition: &ValidationCondition) -> Vec<RuleAnswer> {
        let number = |cell: &TriedCell<'_>| match cell.value {
            CellInput::Number(number) => Some(number),
            CellInput::Blank
            | CellInput::Bool(_)
            | CellInput::Text(_)
            | CellInput::Formula(_)
            | CellInput::Error(_) => None,
        };

        match condition {
            ValidationCondition::List(list) if list.allows_others => {
                vec![RuleAnswer::Passes; self.tried.len()]
            }
            ValidationCondition::List(list) => match &list.items {
                ListItems::Values(values) => self.in_values(values.as_slice()),
                ListItems::Source(source) => {
                    self.workbook
                        .list_answers(self.sheet_id, source, self.written_at, self.tried)
                }
            },
            ValidationCondition::WholeNumber(compared) => self.compared(compared, |cell| {
                number(cell).filter(|value| value.fract() == 0.0)
            }),
            ValidationCondition::Decimal(compared)
            | ValidationCondition::Date(compared)
            | ValidationCondition::Time(compared) => self.compared(compared, number),
            ValidationCondition::TextLength(compared) => {
                self.compared(compared, |cell| text_length(&cell.value))
            }
            ValidationCondition::Formula(formula) => {
                let results = self.values_of(formula);
                results.into_iter().map(passes).collect()
            }
            ValidationCondition::Checkbox(checkbox) => {
                let fits = self.tried.iter();
                fits.map(|cell| answer(is_of_checkbox(checkbox, &cell.value)))
                    .collect()
            }
        }
    }

    fn values_of(&self, formula: &Formula) -> Vec<RuleValue> {
        self.workbook
            .rule_values(self.sheet_id, formula, self.written_at, self.tried)
    }

    fn in_values(&self, values: &[ScalarValue]) -> Vec<RuleAnswer> {
        let mut keys: Vec<String> = values.iter().filter_map(key_of_item).collect();
        keys.sort_unstable();

        let tried = self.tried.iter();
        tried
            .map(|cell| {
                let key = list_key(&cell.value);
                answer(key.is_some_and(|own| keys.binary_search(&own).is_ok()))
            })
            .collect()
    }

    /// `measure` gives what is compared, or `None` for a value of the wrong kind.
    fn compared(
        &self,
        condition: &ComparedCondition,
        measure: impl Fn(&TriedCell<'_>) -> Option<f64>,
    ) -> Vec<RuleAnswer> {
        let measured: Vec<Option<f64>> = self.tried.iter().map(measure).collect();
        let Some(comparison) = &condition.comparison else {
            let kinds = measured.into_iter();
            return kinds.map(|value| answer(value.is_some())).collect();
        };

        let [least, most] = operands(comparison).map(|operand| operand.map(|one| self.bounds(one)));
        measured
            .into_iter()
            .enumerate()
            .map(|(place, measured_value)| {
                let Some(value) = measured_value else {
                    return RuleAnswer::Fails;
                };
                let bounds = [&least, &most].map(|bounds| bounds.as_ref().map(|own| own.at(place)));
                if bounds.contains(&Some(None)) {
                    return RuleAnswer::Fails;
                }

                let [first, second] = bounds.map(Option::flatten);
                compare(comparison, value, first, second)
            })
            .collect()
    }

    fn bounds(&self, operand: &RuleOperand) -> Bounds {
        match operand {
            RuleOperand::Number(number) => Bounds::Same(number.get()),
            RuleOperand::Formula(formula) => Bounds::PerCell(self.values_of(formula)),
        }
    }
}

/// What values are compared with.
enum Bounds {
    Same(f64),
    /// In the order of the tried cells.
    PerCell(Vec<RuleValue>),
}

impl Bounds {
    /// `None` when the workbook gave no answer for the cell.
    fn at(&self, place: usize) -> Option<RuleValue> {
        match self {
            Self::Same(number) => Some(RuleValue::Number(*number)),
            Self::PerCell(values) => values.get(place).copied(),
        }
    }
}

const fn answer(passes: bool) -> RuleAnswer {
    if passes {
        RuleAnswer::Passes
    } else {
        RuleAnswer::Fails
    }
}

fn passes(value: RuleValue) -> RuleAnswer {
    match value {
        RuleValue::True => RuleAnswer::Passes,
        RuleValue::Number(number) => answer(number != 0.0),
        RuleValue::False | RuleValue::Other => RuleAnswer::Fails,
        RuleValue::NotLoaded => RuleAnswer::NotLoaded,
    }
}

const fn operands(comparison: &RuleComparison) -> [Option<&RuleOperand>; 2] {
    match comparison {
        RuleComparison::Equal(value)
        | RuleComparison::NotEqual(value)
        | RuleComparison::Less(value)
        | RuleComparison::LessOrEqual(value)
        | RuleComparison::Greater(value)
        | RuleComparison::GreaterOrEqual(value) => [Some(value), None],
        RuleComparison::Between(bounds) | RuleComparison::NotBetween(bounds) => {
            [Some(&bounds.least), Some(&bounds.most)]
        }
    }
}

/// Whether a value and a bound are as a comparison wants them.
type Holds = fn(&f64, &f64) -> bool;

/// A bound that is no number lets every value pass.
fn compare(
    comparison: &RuleComparison,
    value: f64,
    least: Option<RuleValue>,
    most: Option<RuleValue>,
) -> RuleAnswer {
    let bounds = [least, most];
    if bounds.contains(&Some(RuleValue::NotLoaded)) {
        return RuleAnswer::NotLoaded;
    }

    let [first, second] = bounds.map(|bound| match bound {
        Some(RuleValue::Number(number)) => Some(number),
        _ => None,
    });
    let with_first = |holds: Holds| first.is_none_or(|bound| holds(&value, &bound));
    let is_between = first
        .zip(second)
        .map(|(low, high)| (low..=high).contains(&value));

    answer(match comparison {
        RuleComparison::Equal(_) => with_first(f64::eq),
        RuleComparison::NotEqual(_) => with_first(f64::ne),
        RuleComparison::Less(_) => with_first(f64::lt),
        RuleComparison::LessOrEqual(_) => with_first(f64::le),
        RuleComparison::Greater(_) => with_first(f64::gt),
        RuleComparison::GreaterOrEqual(_) => with_first(f64::ge),
        RuleComparison::Between(_) => is_between.unwrap_or(true),
        RuleComparison::NotBetween(_) => !is_between.unwrap_or(false),
    })
}

/// Excel measures a number by the digits it shows without a format.
fn text_length(value: &CellInput<'_>) -> Option<f64> {
    let count = match value {
        CellInput::Text(text) => text.encode_utf16().count(),
        CellInput::Number(number) => number_text(*number).len(),
        CellInput::Blank | CellInput::Bool(_) | CellInput::Formula(_) | CellInput::Error(_) => {
            return None
        }
    };

    u32::try_from(count).ok().map(f64::from)
}

pub(super) fn number_text(number: f64) -> String {
    let mut text = String::new();
    write_number(&mut text, number);
    text
}

/// Excel compares the entries of a list as texts, without regard to case.
fn list_key(value: &CellInput<'_>) -> Option<String> {
    match value {
        CellInput::Text(text) => Some(text.to_uppercase()),
        CellInput::Number(number) => Some(number_text(*number)),
        CellInput::Bool(is_true) => Some(if *is_true { "TRUE" } else { "FALSE" }.to_owned()),
        CellInput::Blank | CellInput::Formula(_) | CellInput::Error(_) => None,
    }
}

fn key_of_item(item: &ScalarValue) -> Option<String> {
    match item {
        ScalarValue::Null => None,
        ScalarValue::Logical(is_true) => list_key(&CellInput::Bool(*is_true)),
        ScalarValue::Number(number) => list_key(&CellInput::Number(number.get())),
        ScalarValue::Text(text) => list_key(&CellInput::Text(text.as_str().into())),
    }
}

fn is_of_checkbox(checkbox: &CheckboxCondition, value: &CellInput<'_>) -> bool {
    let choices = [(&checkbox.checked, true), (&checkbox.unchecked, false)];

    choices.into_iter().any(|(own, usual)| match (own, value) {
        (None, CellInput::Bool(given)) => *given == usual,
        (Some(ScalarValue::Logical(one)), CellInput::Bool(given)) => one == given,
        (Some(ScalarValue::Number(one)), CellInput::Number(given)) => {
            one.get().to_bits() == given.to_bits()
        }
        (Some(ScalarValue::Text(one)), CellInput::Text(given)) => one.as_str() == given,
        _ => false,
    })
}

/// Adds the cells that don't pass, as runs down a column. A cell that nobody
/// answered for doesn't pass.
fn add_failing(runs: &mut Vec<CheckedCells>, tried: &[TriedCell<'_>], answers: Vec<RuleAnswer>) {
    let all = answers.into_iter().chain(repeat(RuleAnswer::Fails));

    for (cell, answer) in tried.iter().zip(all) {
        if answer == RuleAnswer::Passes {
            continue;
        }

        let above = runs.last_mut().filter(|run| {
            let last = run.area.last();
            run.answer == answer
                && last.col == cell.at.col
                && last.row.index() + 1 == cell.at.row.index()
        });
        match above {
            Some(run) => run.area = Area::new(run.area.first(), cell.at),
            None => runs.push(CheckedCells {
                area: Area::new(cell.at, cell.at),
                answer,
            }),
        }
    }
}
