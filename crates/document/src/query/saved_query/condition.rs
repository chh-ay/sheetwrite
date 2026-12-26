use crate::address::column_id::ColumnId;
use crate::cells::scalar_value::ScalarValue;
use crate::record::{checked_list, choice, one_of, record};

/// Each level takes two of the 128 levels that the JSON reader allows, and the
/// document around a query needs some. A deeper condition could be saved but
/// never read.
const DEPTH_MAX: usize = 48;
const CONDITION_COUNT_MAX: usize = 16_384;

checked_list! {
    QueryConditions of QueryCondition, up to CONDITION_COUNT_MAX
}

choice! {
    QueryOperator {
        Equal = "equal",
        NotEqual = "notEqual",
        Less = "less",
        LessOrEqual = "lessOrEqual",
        Greater = "greater",
        GreaterOrEqual = "greaterOrEqual",
    }
}

record! {
    QueryComparison {
        column_id: ColumnId = "columnId",
        operator: QueryOperator = "operator",
        value: ScalarValue = "value",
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
