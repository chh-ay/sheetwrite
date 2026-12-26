use std::fmt;

use serde::{Serialize, Serializer};
use sheetwrite_base::number::number_conversion::excel_integer;
use sheetwrite_base::value::CellError;
use sheetwrite_document::cells::BlockCell;

/// The largest whole number up to which every one has a number of its own.
const EXACT_WHOLE_NUMBER_MAX: f64 = 9_007_199_254_740_992.0;

/// Programs differ in the last digits of a sum or a statistic.
const RELATIVE_NOISE: f64 = 1e-9;
/// What is left when equal amounts cancel out.
const ABSOLUTE_NOISE: f64 = 1e-12;

/// What a cell holds or a formula gives, in the JSON that edits take too.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CellContent {
    Blank,
    Number(f64),
    Logical(bool),
    Text(String),
    /// With its `=`.
    Formula(String),
    Error(CellError),
}

impl CellContent {
    /// The value of a cell; of a formula the result that the file saved, or `None` without one.
    pub(crate) fn value_of(cell: BlockCell<'_>) -> Option<Self> {
        Some(match cell {
            BlockCell::Blank | BlockCell::NotLoaded => Self::Blank,
            BlockCell::Number(number) => Self::Number(number),
            BlockCell::Bool(is_true) => Self::Logical(is_true),
            BlockCell::Text(text) => Self::Text(text.to_owned()),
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
            BlockCell::Formula(formula) => Self::Formula(formula.text().to_owned()),
            BlockCell::Blank
            | BlockCell::NotLoaded
            | BlockCell::Number(_)
            | BlockCell::Bool(_)
            | BlockCell::Text(_)
            | BlockCell::Error(_) => Self::value_of(cell).unwrap_or(Self::Blank),
        }
    }

    pub(crate) const fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    /// Whether this result of a file is what Excel saves for `calculated`.
    pub(crate) fn is_saved_form_of(&self, calculated: &Self) -> bool {
        match (self, calculated) {
            // Excel saves its newer errors as `#VALUE!`, for the programs that don't know them.
            (Self::Error(CellError::Value), Self::Error(CellError::Spill | CellError::Calc)) => {
                true
            }
            _ => self == calculated,
        }
    }

    /// Whether a person would call `calculated` the result that this one of a file is. This is for
    /// reports alone: a result that an edit changes by as little has to be saved.
    pub(crate) fn is_nearly(&self, calculated: &Self) -> bool {
        if let (Self::Number(one), Self::Number(two)) = (self, calculated) {
            let distance = (one - two).abs();
            let size = one.abs().max(two.abs());
            return distance <= size * RELATIVE_NOISE || distance <= ABSOLUTE_NOISE;
        }

        self.is_saved_form_of(calculated)
    }

    /// For a sentence, where a blank cell and a text have to be told apart from the rest.
    pub(crate) fn in_words(&self) -> String {
        match self {
            Self::Blank => "nothing".to_owned(),
            Self::Text(text) | Self::Formula(text) => format!("\"{text}\""),
            Self::Number(_) | Self::Logical(_) | Self::Error(_) => self.to_string(),
        }
    }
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
            Self::Formula(text) => serializer.collect_map([("formula", text)]),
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
            Self::Text(text) | Self::Formula(text) => {
                let shown = text.replace('\n', "\\n").replace('\t', "\\t");
                formatter.write_str(&shown)
            }
            Self::Error(error) => formatter.write_str(error.shown_text()),
        }
    }
}
