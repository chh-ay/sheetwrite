use sheetwrite_base::JsonKind;

use super::field::{PivotFieldId, PivotItems, FIELD_COUNT_MAX};
use super::value::PivotValueId;
use crate::finite_number::FiniteNumber;
use crate::record::{by_id, choice, decimal_number, one_of, record, whole_number, Input, Record};
use crate::scalar_value::CellText;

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
        value_id: PivotValueId = "valueId",
        condition: PivotValueCondition = "condition",
    }
}

record! {
    /// An item has to pass all of them. The field can stand on an axis or on none.
    PivotFieldFilter {
        field_id: PivotFieldId = "fieldId",
        /// Rows of the source with another value don't count.
        kept_items: Option<PivotItems> = "keptItems",
        /// Rows of the source with another date, or none, don't count.
        kept_dates: Option<PivotDateSpan> = "keptDates",
        by_label: Option<PivotLabelFilter> = "byLabel",
        by_value: Option<PivotValueFilter> = "byValue",
    }
}

by_id! {
    /// Apart from the fields, so that one person can filter a field while another one
    /// renames it.
    PivotFilters of PivotFieldFilter, by field_id: PivotFieldId, up to FIELD_COUNT_MAX,
    changed by PivotFieldFilterChange in PivotFiltersPatch
}
