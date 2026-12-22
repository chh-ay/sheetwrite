use std::fmt;

use serde::{Serialize, Serializer};
use sheetwrite_base::number_conversion::excel_integer;
use sheetwrite_base::CellError;
use sheetwrite_document::BlockCell;
use sheetwrite_engine::CellOut;

/// The largest whole number up to which every one has a number of its own.
const EXACT_WHOLE_NUMBER_MAX: f64 = 9_007_199_254_740_992.0;

/// Programs differ in the last digits of a sum or a statistic.
const RELATIVE_NOISE: f64 = 1e-9;
/// What is left when equal amounts cancel out.
const ABSOLUTE_NOISE: f64 = 1e-12;

/// What a cell holds or a formula gives, in the JSON that edits take too: a text that looks like a
/// formula is `{"text": "=A1"}`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CellContent {
    Blank,
    Number(f64),
    Logical(bool),
    Text(String),
    FormulaLikeText(String),
    Error(CellError),
}

impl CellContent {
    /// The value of a cell; of a formula the result that the file saved, or `None` without one.
    pub(crate) fn value_of(cell: BlockCell<'_>) -> Option<Self> {
        Some(match cell {
            BlockCell::Blank | BlockCell::NotLoaded => Self::Blank,
            BlockCell::Number(number) => Self::Number(number),
            BlockCell::Bool(is_true) => Self::Logical(is_true),
            BlockCell::Text(text) => Self::from_text(text),
            BlockCell::Error(error) => Self::Error(error),
            // Excel saves no blank result: it is 0 or an empty text.
            BlockCell::Formula(formula) => {
                return Self::value_of(formula.saved()?).filter(|result| *result != Self::Blank);
            }
        })
    }

    /// What someone would type to get the cell: its formula, or its value.
    pub(crate) fn input_of(cell: BlockCell<'_>) -> Self {
        match cell {
            BlockCell::Formula(formula) => Self::Text(formula.text().to_owned()),
            BlockCell::Blank
            | BlockCell::NotLoaded
            | BlockCell::Number(_)
            | BlockCell::Bool(_)
            | BlockCell::Text(_)
            | BlockCell::Error(_) => Self::value_of(cell).unwrap_or(Self::Blank),
        }
    }

    pub(crate) fn from_engine(cell: &CellOut) -> Self {
        const LOGICAL: u8 = sheetwrite_base::CellKind::Bool.byte();
        const BLANK: u8 = sheetwrite_base::CellKind::Empty.byte();

        match cell.string() {
            // The engine gives an error as its text.
            Some(text) => match error_shown_as(&text) {
                Some(error) => Self::Error(error),
                None => Self::from_text(&text),
            },
            None if cell.kind() == LOGICAL => Self::Logical(cell.num() != 0.0),
            None if cell.kind() == BLANK => Self::Blank,
            None => Self::Number(cell.num()),
        }
    }

    pub(crate) const fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    /// Whether a person would call `calculated` the result that this one of a file is.
    pub(crate) fn is_same_result(&self, calculated: &Self) -> bool {
        match (self, calculated) {
            (Self::Number(one), Self::Number(two)) => {
                let distance = (one - two).abs();
                let size = one.abs().max(two.abs());
                distance <= size * RELATIVE_NOISE || distance <= ABSOLUTE_NOISE
            }
            // Excel saves its newer errors as `#VALUE!`, for the programs that don't know them.
            (Self::Error(CellError::Value), Self::Error(CellError::Spill | CellError::Calc)) => {
                true
            }
            // Excel saves the blank that a formula gives as 0 or as an empty text.
            (Self::Blank, result) | (result, Self::Blank) => {
                matches!(result, Self::Blank | Self::Number(0.0))
                    || matches!(result, Self::Text(text) if text.is_empty())
            }
            _ => self == calculated,
        }
    }

    fn from_text(text: &str) -> Self {
        if text.starts_with('=') {
            Self::FormulaLikeText(text.to_owned())
        } else {
            Self::Text(text.to_owned())
        }
    }
}

fn error_shown_as(text: &str) -> Option<CellError> {
    if !text.starts_with('#') {
        return None;
    }

    (0..)
        .map_while(CellError::from_stored)
        .find(|error| error.shown_text() == text)
}

impl Serialize for CellContent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Blank => serializer.serialize_unit(),
            // Whole numbers go without `.0`, as a person writes them.
            Self::Number(number) => match whole_number(*number) {
                Some(whole) => serializer.serialize_i64(whole),
                None => serializer.serialize_f64(*number),
            },
            Self::Logical(is_true) => serializer.serialize_bool(*is_true),
            Self::Text(text) => serializer.serialize_str(text),
            Self::FormulaLikeText(text) => serializer.collect_map([("text", text)]),
            Self::Error(error) => serializer.collect_map([("error", error.shown_text())]),
        }
    }
}

fn whole_number(number: f64) -> Option<i64> {
    let is_whole = number.fract() == 0.0 && number.abs() <= EXACT_WHOLE_NUMBER_MAX;
    excel_integer(number).ok().filter(|_| is_whole)
}

impl fmt::Display for CellContent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => Ok(()),
            Self::Number(number) => number.fmt(formatter),
            Self::Logical(true) => formatter.write_str("TRUE"),
            Self::Logical(false) => formatter.write_str("FALSE"),
            // A line end or a tab in a cell would look like the next cell.
            Self::Text(text) | Self::FormulaLikeText(text) => {
                let shown = text.replace('\n', "\\n").replace('\t', "\\t");
                formatter.write_str(&shown)
            }
            Self::Error(error) => formatter.write_str(error.shown_text()),
        }
    }
}
