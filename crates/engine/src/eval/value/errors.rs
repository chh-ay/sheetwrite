//! How formulas number and spell errors, apart from the slots that store them.

use crate::types::FormulaError;

impl FormulaError {
    /// ERROR.TYPE's number, which also orders errors in a sort.
    pub(crate) const fn excel_number(self) -> Option<u8> {
        Some(match self {
            Self::Null => 1,
            Self::DivZero => 2,
            Self::Value => 3,
            Self::Ref => 4,
            Self::Name => 5,
            Self::Num => 6,
            Self::Na => 7,
            Self::Loading => 8,
            Self::Spill => 9,
            Self::Calc => 14,
            Self::Busy | Self::Circular => return None,
        })
    }

    pub(crate) fn from_sentinel(text: &str) -> Option<Self> {
        if !text.starts_with('#') {
            return None;
        }
        (0..Self::CIRCULAR_PAYLOAD)
            .filter_map(Self::from_slot)
            .find(|error| error.sentinel().eq_ignore_ascii_case(text))
    }
}
