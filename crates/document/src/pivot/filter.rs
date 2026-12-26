use sheetwrite_base::json::JsonKind;

use super::value::PivotValueIndex;
use crate::cells::scalar_value::CellText;
use crate::record::finite_number::FiniteNumber;
use crate::record::{choice, decimal_number, one_of, record, whole_number, Input, Record};

whole_number! {
    /// A date without a time, as the number that a cell holds.
    #[derive(PartialOrd, Ord)]
    WholeDate(i32), -2_147_483_648..=2_147_483_647
}

record! {
    /// Both days count.
    PivotDateSpan {
        first: WholeDate = "first",
        last: WholeDate = "last",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PivotLabel {
    Number(FiniteNumber),
    Text(CellText),
}

impl Record for PivotLabel {
    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.kind() == Some(JsonKind::Number) {
            return Self::Number(FiniteNumber::read(input));
        }

        Self::Text(CellText::read(input))
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Number(number) => number.write(out),
            Self::Text(text) => text.write(out),
        }
    }
}

record! {
    /// Both ends count.
    PivotLabelRange {
        from: PivotLabel = "from",
        to: PivotLabel = "to",
    }
}

one_of! {
    /// Only items whose caption passes are shown. Texts are compared without
    /// case and with the wildcards `*`, `?` and `~`.
    PivotLabelFilter {
        Equal(PivotLabel) = "equal",
        NotEqual(PivotLabel) = "notEqual",
        StartsWith(PivotLabel) = "startsWith",
        NotStartsWith(PivotLabel) = "notStartsWith",
        EndsWith(PivotLabel) = "endsWith",
        NotEndsWith(PivotLabel) = "notEndsWith",
        Contains(PivotLabel) = "contains",
        NotContains(PivotLabel) = "notContains",
        Greater(PivotLabel) = "greater",
        GreaterOrEqual(PivotLabel) = "greaterOrEqual",
        Less(PivotLabel) = "less",
        LessOrEqual(PivotLabel) = "lessOrEqual",
        Between(PivotLabelRange) = "between",
        NotBetween(PivotLabelRange) = "notBetween",
    }
}

record! {
    /// Both ends count.
    PivotNumberRange {
        from: FiniteNumber = "from",
        to: FiniteNumber = "to",
    }
}

decimal_number!(PivotRankAmount, 0.0..=f64::MAX);

choice! {
    PivotRankUnit {
        Item = "item",
        /// Items until they reach this share of the total.
        Percent = "percent",
        /// Items until their sum reaches the amount.
        Sum = "sum",
    }
}

record! {
    PivotRank {
        amount: PivotRankAmount = "amount",
        unit: PivotRankUnit = "unit",
    }
}

one_of! {
    PivotValueCondition {
        Equal(FiniteNumber) = "equal",
        NotEqual(FiniteNumber) = "notEqual",
        Greater(FiniteNumber) = "greater",
        GreaterOrEqual(FiniteNumber) = "greaterOrEqual",
        Less(FiniteNumber) = "less",
        LessOrEqual(FiniteNumber) = "lessOrEqual",
        Between(PivotNumberRange) = "between",
        NotBetween(PivotNumberRange) = "notBetween",
        /// Among the items that are in the same outer item.
        Largest(PivotRank) = "largest",
        Smallest(PivotRank) = "smallest",
    }
}

record! {
    /// Only items whose total passes are shown, and other totals leave out the
    /// rest.
    PivotValueFilter {
        value_index: PivotValueIndex = "valueIndex",
        condition: PivotValueCondition = "condition",
    }
}
