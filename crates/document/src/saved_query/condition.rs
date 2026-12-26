use crate::column_id::ColumnId;
use crate::record::{checked_list, choice, one_of, record, Input, Record};
use crate::scalar_value::ScalarValue;

/// Each level takes two of the 128 levels that the JSON reader allows, and the
/// document around a query needs some.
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

/// A condition that can be saved: a deeper one could be written but never read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryFilter(QueryCondition);

impl QueryFilter {
    #[must_use]
    pub fn new(condition: QueryCondition) -> Option<Self> {
        condition
            .is_within_depth(DEPTH_MAX)
            .then_some(Self(condition))
    }

    #[must_use]
    pub const fn condition(&self) -> &QueryCondition {
        &self.0
    }
}

impl Record for QueryFilter {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let filter = Self::new(QueryCondition::read(input));
        input.checked(filter, || {
            Self(QueryCondition::And(QueryConditions(Vec::new())))
        })
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }
}

impl QueryCondition {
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
