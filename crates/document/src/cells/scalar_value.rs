use sheetwrite_base::json::JsonKind;

use crate::record::finite_number::FiniteNumber;
use crate::record::text_length::is_within;
use crate::record::{checked_text, Input, Record};

checked_text! {
    /// At most as long as Excel lets the text of a cell be.
    CellText: |text: &str| is_within(text, CellText::UNITS_MAX)
}

impl CellText {
    pub const UNITS_MAX: usize = 32_767;
}

/// What a cell can hold, other than an error. The order is only for finding
/// equal ones; it isn't the order of a sort.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScalarValue {
    Null,
    Logical(bool),
    Number(FiniteNumber),
    Text(CellText),
}

impl Record for ScalarValue {
    fn read(input: &mut Input<'_, '_>) -> Self {
        match input.kind() {
            Some(JsonKind::Null) => Self::Null,
            Some(JsonKind::Bool) => Self::Logical(bool::read(input)),
            Some(JsonKind::Number) => Self::Number(FiniteNumber::read(input)),
            Some(JsonKind::String) => Self::Text(CellText::read(input)),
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
