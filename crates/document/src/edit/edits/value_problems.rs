//! What the planner tells people about values that a validation rule doesn't take.

use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

use crate::cells::formula::Formula;
use crate::cells::formula::FormulaReferences;
use crate::cells::scalar_value::ScalarValue;
use crate::document::object_type::ObjectType;
use crate::edit::edits::cell_input::CellInput;
use crate::edit::edits::problems::PLACES_LISTED_MAX;
use crate::edit::edits::target::Target;
use crate::edit::edits::validation::number_text;
use crate::edit::edits::validation::ActiveRule;
use crate::edit::edits::validation::CheckedCells;
use crate::edit::edits::validation::NewContent;
use crate::edit::edits::workbook::RuleAnswer;
use crate::problem::{Problem, ProblemCode, ProblemObject, ProblemSeverity};
use crate::rule::comparison::RuleComparison;
use crate::rule::comparison::RuleOperand;
use crate::rule::validation_rule::AlertStyle;
use crate::rule::validation_rule::ListItems;
use crate::rule::validation_rule::ValidationCondition;

const LIST_VALUES_SHOWN_MAX: usize = 5;
const TEXT_CHARS_SHOWN_MAX: usize = 40;

pub(super) fn value_problems(
    active: ActiveRule<'_>,
    target: &Target<'_>,
    places: &[CheckedCells],
    content: NewContent<'_>,
    formulas: &dyn FormulaReferences,
) -> Vec<Problem> {
    let problem_at = |place: &CheckedCells| {
        let rule_in_cell = RuleInCell {
            active,
            at: place.area.first(),
            formulas,
        };
        rule_in_cell.problem(target, place, content)
    };

    match places {
        [first, ..] if places.len() > PLACES_LISTED_MAX => {
            vec![problem_at(first).in_places(u32_from_usize(places.len()))]
        }
        _ => places.iter().map(problem_at).collect(),
    }
}

/// A rule as one of its cells reads it.
struct RuleInCell<'r> {
    active: ActiveRule<'r>,
    at: CellPos,
    formulas: &'r dyn FormulaReferences,
}

impl RuleInCell<'_> {
    fn problem(
        &self,
        target: &Target<'_>,
        place: &CheckedCells,
        content: NewContent<'_>,
    ) -> Problem {
        let rule = self.active.rule;
        let reference = target.reference(place.area);
        let given = match content {
            NewContent::Cleared => None,
            NewContent::Values(value_at) => value_at(self.at),
        };
        let given_text = given.as_ref().map_or_else(|| "nothing".to_owned(), shown);
        let allowed = self.allowed();
        let is_refused = rule.alert.style == AlertStyle::Stop;

        let problem = if place.answer == RuleAnswer::NotLoaded {
            let message = format!(
                "Whether {reference} takes {given_text} depends on cells that aren't loaded yet."
            );
            let unknown = Problem::new(ProblemCode::NotLoaded, message);
            if is_refused {
                unknown
            } else {
                unknown
                    .as_warning()
                    .with_hint("Load the cells to check the value. The rule doesn't refuse it.")
            }
        } else {
            let mut message = if place.area.first() == place.area.last() {
                format!("{reference} takes {allowed}, not {given_text}.")
            } else {
                let first = target.reference(Area::new(self.at, self.at));
                format!("{reference} takes {allowed}. {first} gets {given_text}.")
            };
            if let Some(own) = &rule.alert.message {
                message.push_str(" The rule says: ");
                message.push_str(own.as_str());
            }

            match rule.alert.style {
                AlertStyle::Stop => Problem::new(ProblemCode::Validation, message),
                AlertStyle::Warning => Problem::new(ProblemCode::ValidationAlert, message),
                AlertStyle::Information => Problem {
                    severity: ProblemSeverity::Info,
                    ..Problem::new(ProblemCode::ValidationAlert, message)
                },
            }
        };

        let title = rule.alert.title.as_ref();
        problem.at(reference).about(ProblemObject {
            object_type: ObjectType::ValidationRule,
            id: rule.id.clone(),
            name: title.map(|own| own.as_str().to_owned()),
        })
    }

    /// As in "B2 takes …".
    fn allowed(&self) -> String {
        let (kind, compared) = match self.active.condition {
            ValidationCondition::List(list) => {
                return match &list.items {
                    ListItems::Values(values) => one_of(values.as_slice()),
                    ListItems::Source(source) => {
                        format!("a value from the list {}", self.formula(source))
                    }
                };
            }
            ValidationCondition::Formula(formula) => {
                return format!("a value for which {} is true", self.formula(formula));
            }
            ValidationCondition::Checkbox(checkbox) => {
                let own = |value: &Option<ScalarValue>, usual: &str| {
                    value.as_ref().map_or_else(|| usual.to_owned(), shown_item)
                };
                let checked = own(&checkbox.checked, "TRUE");
                return format!("{checked} or {}", own(&checkbox.unchecked, "FALSE"));
            }
            ValidationCondition::WholeNumber(compared) => ("a whole number", compared),
            ValidationCondition::Decimal(compared) => ("a number", compared),
            ValidationCondition::Date(compared) => {
                ("a date, as Excel's number of a day,", compared)
            }
            ValidationCondition::Time(compared) => ("a time, as a part of a day,", compared),
            ValidationCondition::TextLength(compared) => {
                let has_bounds = compared.comparison.is_some();
                let kind = if has_bounds {
                    "a text with a length"
                } else {
                    "a text"
                };
                (kind, compared)
            }
        };

        compared.comparison.as_ref().map_or_else(
            || kind.trim_end_matches(',').to_owned(),
            |comparison| format!("{kind} {}", self.bounds(comparison)),
        )
    }

    fn bounds(&self, comparison: &RuleComparison) -> String {
        let bound = |operand: &RuleOperand| match operand {
            RuleOperand::Number(number) => number_text(number.get()),
            RuleOperand::Formula(formula) => self.formula(formula),
        };

        match comparison {
            RuleComparison::Equal(value) => format!("of exactly {}", bound(value)),
            RuleComparison::NotEqual(value) => format!("other than {}", bound(value)),
            RuleComparison::Less(value) => format!("below {}", bound(value)),
            RuleComparison::LessOrEqual(value) => format!("of at most {}", bound(value)),
            RuleComparison::Greater(value) => format!("above {}", bound(value)),
            RuleComparison::GreaterOrEqual(value) => format!("of at least {}", bound(value)),
            RuleComparison::Between(range) => {
                format!("from {} to {}", bound(&range.least), bound(&range.most))
            }
            RuleComparison::NotBetween(range) => {
                format!(
                    "below {} or above {}",
                    bound(&range.least),
                    bound(&range.most)
                )
            }
        }
    }

    fn formula(&self, formula: &Formula) -> String {
        let written_at = self.active.rule.areas.first_cell();
        self.formulas.formula_in(formula, written_at, self.at)
    }
}

fn one_of(values: &[ScalarValue]) -> String {
    let shown_values = values.iter().take(LIST_VALUES_SHOWN_MAX).map(shown_item);
    let list = shown_values.collect::<Vec<_>>().join(", ");
    let more = values.len().saturating_sub(LIST_VALUES_SHOWN_MAX);

    match more {
        0 => format!("one of {list}"),
        _ => format!("one of {list} and {more} more"),
    }
}

fn shown_item(item: &ScalarValue) -> String {
    match item {
        ScalarValue::Null => "nothing".to_owned(),
        ScalarValue::Logical(is_true) => shown(&CellInput::Bool(*is_true)),
        ScalarValue::Number(number) => shown(&CellInput::Number(number.get())),
        ScalarValue::Text(text) => shown(&CellInput::Text(text.as_str().into())),
    }
}

fn shown(value: &CellInput<'_>) -> String {
    match value {
        CellInput::Blank => "nothing".to_owned(),
        CellInput::Number(number) => number_text(*number),
        CellInput::Bool(true) => "TRUE".to_owned(),
        CellInput::Bool(false) => "FALSE".to_owned(),
        CellInput::Text(text) => match text.char_indices().nth(TEXT_CHARS_SHOWN_MAX) {
            Some((end, _)) => format!("\"{}…\"", &text[..end]),
            None => format!("\"{text}\""),
        },
        CellInput::Formula(text) => text.clone().into_owned(),
        CellInput::Error(error) => error.shown_text().to_owned(),
    }
}
