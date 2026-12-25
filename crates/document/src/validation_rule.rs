use crate::areas::Areas;
use crate::comparison::RuleComparison;
use crate::formula::{Formula, FormulaChange};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, OwnFormulas, WithoutMissingSheets};
use crate::record::{checked_list, checked_text, choice, one_of, record};
use crate::scalar_value::ScalarValue;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

/// As many as Excel's limits on a title and on a message.
const TITLE_UNITS_MAX: usize = 32;
const MESSAGE_UNITS_MAX: usize = 255;
/// Our own bound: as many as Excel takes from a list's range.
const LIST_VALUE_COUNT_MAX: usize = 32_767;

checked_text! {
    AlertTitle: |title: &str| !title.is_empty() && is_within(title, TITLE_UNITS_MAX)
}

checked_text! {
    /// It can have several lines.
    AlertMessage: |message: &str| !message.is_empty() && is_within(message, MESSAGE_UNITS_MAX)
}

checked_list! {
    ListValues of ScalarValue, up to LIST_VALUE_COUNT_MAX
}

one_of! {
    ListItems {
        Values(ListValues) = "values",
        /// The cells of a range or a name: `=$H$2:$H$5` or `=Regions`.
        Source(Formula) = "source",
    }
}

record! {
    ListCondition {
        items: ListItems = "items",
        /// Without the arrow and its list in the cell.
        hides_arrow: bool = "hideArrow",
        /// Values that aren't in the list pass too.
        allows_others: bool = "allowOthers",
    }
}

record! {
    /// Without a comparison, every value of the kind passes.
    ComparedCondition {
        comparison: Option<RuleComparison> = "compare",
    }
}

record! {
    /// TRUE and FALSE, unless other values are given.
    CheckboxCondition {
        checked: Option<ScalarValue> = "checked",
        unchecked: Option<ScalarValue> = "unchecked",
    }
}

one_of! {
    ValidationCondition {
        List(ListCondition) = "list",
        WholeNumber(ComparedCondition) = "wholeNumber",
        Decimal(ComparedCondition) = "decimal",
        Date(ComparedCondition) = "date",
        /// A part of a day: 0.5 is noon.
        Time(ComparedCondition) = "time",
        TextLength(ComparedCondition) = "textLength",
        /// Passes when it is true, or a number other than 0, with the new value
        /// in the cell.
        Formula(Formula) = "formula",
        Checkbox(CheckboxCondition) = "checkbox",
    }
}

choice! {
    AlertStyle {
        /// Refuses the value.
        Stop = "stop",
        /// Asks whether to keep the value.
        Warning = "warning",
        /// Keeps the value and says so.
        Information = "information",
    }
}

record! {
    /// What happens to a value that doesn't pass.
    ValidationAlert {
        style: AlertStyle = "style",
        /// The value is kept without a word.
        is_off: bool = "off",
        title: Option<AlertTitle> = "title",
        message: Option<AlertMessage> = "message",
    }
}

record! {
    /// Shown beside a selected cell of the rule.
    ValidationPrompt {
        is_off: bool = "off",
        title: Option<AlertTitle> = "title",
        message: Option<AlertMessage> = "message",
    }
}

record! {
    /// What can be typed into cells. Its formulas are written for the first cell
    /// of its first area.
    ValidationRule changed by field {
        id: ObjectId = "id",
        areas: Areas = "areas",
        /// `None` takes any value: the rule only shows its prompt.
        condition: Option<ValidationCondition> = "condition",
        refuses_blank: bool = "refuseBlank",
        alert: ValidationAlert = "alert",
        prompt: Option<ValidationPrompt> = "prompt",
    }
}

impl FollowsCells for ValidationRule {
    const PLACE_FIELDS: &'static [&'static str] = &["areas"];

    /// Never asked: a rule always goes by its formulas, also when it has none.
    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}

impl OwnFormulas for ValidationRule {
    const CHANGED_TOGETHER: &'static [&'static str] = &["areas", "condition"];

    fn rule_areas(&self) -> Option<&Areas> {
        Some(&self.areas)
    }

    fn with_formulas(&self, areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self> {
        let condition = self.condition.as_ref();

        Some(Self {
            id: self.id.clone(),
            areas: areas.unwrap_or_else(|| self.areas.clone()),
            condition: condition.map(|before| before.with_formulas(change)),
            refuses_blank: self.refuses_blank,
            alert: self.alert.clone(),
            prompt: self.prompt.clone(),
        })
    }
}

impl ValidationCondition {
    fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        match self {
            Self::List(list) => Self::List(ListCondition {
                items: match &list.items {
                    ListItems::Values(values) => ListItems::Values(values.clone()),
                    ListItems::Source(source) => ListItems::Source(change(source)),
                },
                ..list.clone()
            }),
            Self::WholeNumber(compared) => Self::WholeNumber(compared.with_formulas(change)),
            Self::Decimal(compared) => Self::Decimal(compared.with_formulas(change)),
            Self::Date(compared) => Self::Date(compared.with_formulas(change)),
            Self::Time(compared) => Self::Time(compared.with_formulas(change)),
            Self::TextLength(compared) => Self::TextLength(compared.with_formulas(change)),
            Self::Formula(formula) => Self::Formula(change(formula)),
            Self::Checkbox(checkbox) => Self::Checkbox(checkbox.clone()),
        }
    }
}

impl ComparedCondition {
    fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        let comparison = self.comparison.as_ref();

        Self {
            comparison: comparison.map(|before| before.with_formulas(change)),
        }
    }
}
