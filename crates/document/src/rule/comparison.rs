use sheetwrite_base::json::JsonKind;

use crate::cells::formula::Formula;
use crate::cells::formula::FormulaChange;
use crate::record::finite_number::FiniteNumber;
use crate::record::{one_of, record, Input, Record};

/// What a rule compares a value with. A text is a formula too: `="North"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleOperand {
    Number(FiniteNumber),
    Formula(Formula),
}

impl RuleOperand {
    pub(crate) fn with_formula(&self, change: &mut FormulaChange<'_>) -> Self {
        match self {
            Self::Number(number) => Self::Number(*number),
            Self::Formula(formula) => Self::Formula(change(formula)),
        }
    }
}

impl Record for RuleOperand {
    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.kind() == Some(JsonKind::String) {
            Self::Formula(Formula::read(input))
        } else {
            Self::Number(FiniteNumber::read(input))
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Number(number) => number.write(out),
            Self::Formula(formula) => formula.write(out),
        }
    }
}

record! {
    /// Both belong to the range.
    Bounds {
        least: RuleOperand = "min",
        most: RuleOperand = "max",
    }
}

impl Bounds {
    fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        Self {
            least: self.least.with_formula(change),
            most: self.most.with_formula(change),
        }
    }
}

one_of! {
    RuleComparison {
        Equal(RuleOperand) = "equal",
        NotEqual(RuleOperand) = "notEqual",
        Less(RuleOperand) = "less",
        LessOrEqual(RuleOperand) = "lessOrEqual",
        Greater(RuleOperand) = "greater",
        GreaterOrEqual(RuleOperand) = "greaterOrEqual",
        Between(Bounds) = "between",
        NotBetween(Bounds) = "notBetween",
    }
}

impl RuleComparison {
    pub(crate) fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        match self {
            Self::Equal(value) => Self::Equal(value.with_formula(change)),
            Self::NotEqual(value) => Self::NotEqual(value.with_formula(change)),
            Self::Less(value) => Self::Less(value.with_formula(change)),
            Self::LessOrEqual(value) => Self::LessOrEqual(value.with_formula(change)),
            Self::Greater(value) => Self::Greater(value.with_formula(change)),
            Self::GreaterOrEqual(value) => Self::GreaterOrEqual(value.with_formula(change)),
            Self::Between(range) => Self::Between(range.with_formulas(change)),
            Self::NotBetween(range) => Self::NotBetween(range.with_formulas(change)),
        }
    }
}
