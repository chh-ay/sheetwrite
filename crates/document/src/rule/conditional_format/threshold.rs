use crate::cells::formula::Formula;
use crate::cells::formula::FormulaChange;
use crate::record::{choice, one_of};
use crate::rule::comparison::RuleOperand;

choice! {
    /// Found among the numbers in the cells of the format.
    RangeEnd {
        Least = "min",
        Greatest = "max",
        /// The least number or 0, whichever is less.
        LeastOrZero = "autoMin",
        /// The greatest number or 0, whichever is greater.
        GreatestOrZero = "autoMax",
    }
}

one_of! {
    Threshold {
        End(RangeEnd) = "end",
        Number(RuleOperand) = "number",
        /// Of the way from the least to the greatest number.
        Percent(RuleOperand) = "percent",
        /// As PERCENTILE.INC gives it.
        Percentile(RuleOperand) = "percentile",
        Formula(Formula) = "formula",
    }
}

impl Threshold {
    pub(super) fn with_formula(&self, change: &mut FormulaChange<'_>) -> Self {
        match self {
            Self::End(end) => Self::End(*end),
            Self::Number(value) => Self::Number(value.with_formula(change)),
            Self::Percent(value) => Self::Percent(value.with_formula(change)),
            Self::Percentile(value) => Self::Percentile(value.with_formula(change)),
            Self::Formula(formula) => Self::Formula(change(formula)),
        }
    }
}
