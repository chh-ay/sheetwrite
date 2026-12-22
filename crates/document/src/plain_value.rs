use sheetwrite_base::JsonKind;

use crate::finite_number::FiniteNumber;
use crate::record::{Input, Record};

/// What a cell can hold without a formula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlainValue {
    Null,
    Logical(bool),
    Number(FiniteNumber),
    Text(String),
}

impl Record for PlainValue {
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
