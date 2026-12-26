//! Conditional formats and data validation.

pub(crate) mod comparison;
pub(crate) mod conditional_format;
pub(crate) mod validation_rule;

pub use comparison::{Bounds, RuleComparison, RuleOperand};
pub use conditional_format::{
    AverageCondition, BarAxis, BarLengths, BarPercent, CellState, ColorPoint, ColorScale,
    ConditionalFormat, DataBar, DeviationCount, FormatCondition, FormatPriority, Icon, IconBand,
    IconSet, IconSetName, RangeEnd, RankCount, RelativePeriod, TextCondition, TextTest, Threshold,
    TopCondition,
};
pub use validation_rule::{
    AlertMessage, AlertStyle, AlertTitle, CheckboxCondition, ComparedCondition, ListCondition,
    ListItems, ListValues, ValidationAlert, ValidationCondition, ValidationPrompt, ValidationRule,
};
