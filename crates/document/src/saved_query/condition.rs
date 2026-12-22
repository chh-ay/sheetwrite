use sheetwrite_base::JsonKind;

use crate::column_id::ColumnId;
use crate::record::{checked_list, one_of, record, words, FiniteNumber, Input, Record};

/// Each level takes two of the 128 levels that the JSON reader allows, and the
/// document around a query needs some. A deeper condition could be saved but
/// never read.
const DEPTH_MAX: usize = 48;
const CONDITION_COUNT_MAX: usize = 16_384;

checked_list! {
    QueryConditions of QueryCondition: |conditions: &[QueryCondition]| {
        conditions.len() <= CONDITION_COUNT_MAX
    }
}

words! {
    QueryOperator {
        Equal = "equal",
        NotEqual = "notEqual",
        Less = "less",
        LessOrEqual = "lessOrEqual",
        Greater = "greater",
        GreaterOrEqual = "greaterOrEqual",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryValue {
    Null,
    Logical(bool),
    Number(FiniteNumber),
    Text(String),
}

impl Record for QueryValue {
    fn read(input: &mut Input<'_, '_>) -> Self {
        match input.kind() {
            Some(JsonKind::Null) => Self::Null,
            Some(JsonKind::Bool) => Self::Logical(bool::read(input)),
            Some(JsonKind::Number) => Self::Number(FiniteNumber::read(input)),
            Some(JsonKind::String) => Self::Text(String::read(input)),
            Some(JsonKind::Array | JsonKind::Object) | None => {
                input.refuse();
                Self::Null
            }
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Logical(value) => value.write(out),
            Self::Number(value) => value.write(out),
            Self::Text(value) => value.write(out),
        }
    }
}

record! {
    QueryComparison {
        column_id: ColumnId = "columnId",
        operator: QueryOperator = "operator",
        value: QueryValue = "value",
    }
}

record! {
    /// With letter case.
    QueryTextSearch {
        column_id: ColumnId = "columnId",
        text: String = "text",
    }
}

one_of! {
    /// True, false or null for a row. A filter keeps the rows where it is true.
    QueryCondition {
        IsNull(ColumnId) = "isNull",
        /// Null stays null here, but equals `true` nowhere.
        IsTrue(ColumnId) = "isTrue",
        Compare(QueryComparison) = "compare",
        Contains(QueryTextSearch) = "contains",
        And(QueryConditions) = "and",
        Or(QueryConditions) = "or",
        Not(Box<QueryCondition>) = "not",
    }
}

impl QueryCondition {
    pub(super) fn fits_in_a_file(&self) -> bool {
        self.is_within_depth(DEPTH_MAX)
    }

    fn is_within_depth(&self, depth: usize) -> bool {
        let Some(inner_depth) = depth.checked_sub(1) else {
            return false;
        };

        match self {
            Self::And(conditions) | Self::Or(conditions) => conditions
                .as_slice()
                .iter()
                .all(|condition| condition.is_within_depth(inner_depth)),
            Self::Not(condition) => condition.is_within_depth(inner_depth),
            Self::IsNull(_) | Self::IsTrue(_) | Self::Compare(_) | Self::Contains(_) => true,
        }
    }
}
