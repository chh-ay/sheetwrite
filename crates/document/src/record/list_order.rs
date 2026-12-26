use crate::record::whole_number;

whole_number! {
    /// Where an entry stands in its list. Two people can put an entry at the same place, so
    /// entries can have the same number; those stand in the order of their keys.
    #[derive(PartialOrd, Ord)]
    ListOrder(i64), -9_007_199_254_740_991..=9_007_199_254_740_991
}

/// Twenty entries fit in here, each put right after the same one.
const GAP: i64 = 1 << 20;

impl ListOrder {
    /// Of a list that is made as a whole.
    #[must_use]
    pub fn nth(index: u32) -> Self {
        Self(i64::from(index) * GAP)
    }
}
