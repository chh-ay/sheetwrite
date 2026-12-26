use std::borrow::Cow;

use sheetwrite_base::json::JsonKind;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Axis;
use sheetwrite_base::value::CellError;

use crate::cells::cell_block::builder::BlockError;
use crate::cells::cell_block::builder::BlockParts;
use crate::cells::cell_block::builder::CellBlockBuilder;
use crate::cells::cell_block::builder::CellSource;
use crate::cells::cell_block::builder::NewFormula;
use crate::cells::cell_block::BlockCell;
use crate::cells::cell_block::BlockSize;
use crate::cells::cell_block::CellBlock;
use crate::cells::cell_block::CellOffset;
use crate::cells::formula::Formula;
use crate::cells::scalar_value::CellText;
use crate::record::text_length::is_within;
use crate::record::{Fields, Input, Record};

const CELL_FORMS: &str =
    r##"a number, a text, true, false, null, {"formula": "=A1"} or {"error": "#N/A"}"##;

/// What is written to one cell.
#[derive(Clone, Debug, PartialEq)]
pub enum CellInput<'t> {
    Blank,
    Number(f64),
    Bool(bool),
    Text(Cow<'t, str>),
    /// With its `=`.
    Formula(Cow<'t, str>),
    Error(CellError),
}

/// What an edit writes to its target.
#[derive(Clone, Debug)]
pub enum CellInputs {
    /// For every cell. A formula follows each cell, as when Excel fills one.
    One(CellInput<'static>),
    Block(CellBlock),
    /// Rows without cells, such as those of a query without results.
    Nothing,
}

impl<'t> CellInput<'t> {
    /// What is wrong with it, as the rest of a sentence.
    pub(super) fn fault(&self) -> Option<String> {
        let too_long = |text: &str, units_max: usize, holder: &str| {
            (!is_within(text, units_max)).then(|| {
                let count = text.encode_utf16().count();
                format!("has {count} characters, and a {holder} can have {units_max}")
            })
        };

        match self {
            Self::Blank | Self::Bool(_) | Self::Error(_) => None,
            Self::Number(number) => {
                (!number.is_finite()).then(|| "is a number too large for a cell".to_owned())
            }
            Self::Text(text) => too_long(text, CellText::UNITS_MAX, "cell"),
            Self::Formula(text) if text.len() < 2 || !text.starts_with('=') => {
                Some("needs a formula that starts with =".to_owned())
            }
            Self::Formula(text) => too_long(text, Formula::UNITS_MAX, "formula"),
        }
    }

    pub(super) fn borrowed(&self) -> CellInput<'_> {
        match self {
            Self::Blank => CellInput::Blank,
            Self::Number(number) => CellInput::Number(*number),
            Self::Bool(is_true) => CellInput::Bool(*is_true),
            Self::Text(text) => CellInput::Text(Cow::Borrowed(text)),
            Self::Formula(text) => CellInput::Formula(Cow::Borrowed(text)),
            Self::Error(error) => CellInput::Error(*error),
        }
    }

    fn into_owned(self) -> CellInput<'static> {
        match self {
            Self::Blank => CellInput::Blank,
            Self::Number(number) => CellInput::Number(number),
            Self::Bool(is_true) => CellInput::Bool(is_true),
            Self::Text(text) => CellInput::Text(Cow::Owned(text.into_owned())),
            Self::Formula(text) => CellInput::Formula(Cow::Owned(text.into_owned())),
            Self::Error(error) => CellInput::Error(error),
        }
    }

    pub(super) fn from_block(cell: BlockCell<'t>) -> Option<Self> {
        Some(match cell {
            BlockCell::Blank => Self::Blank,
            BlockCell::Number(number) => Self::Number(number),
            BlockCell::Text(text) => Self::Text(Cow::Borrowed(text)),
            BlockCell::Bool(is_true) => Self::Bool(is_true),
            BlockCell::Error(error) => Self::Error(error),
            BlockCell::Formula(formula) => Self::Formula(Cow::Borrowed(formula.text())),
            BlockCell::NotLoaded => return None,
        })
    }

    pub(super) fn source(&self, block: &mut CellBlockBuilder) -> Result<CellSource, BlockError> {
        Ok(match self {
            Self::Blank => CellSource::Blank,
            Self::Number(number) => CellSource::Number(*number),
            Self::Bool(is_true) => CellSource::Bool(*is_true),
            Self::Text(text) => CellSource::Text(block.add_text(text)?),
            Self::Formula(text) => {
                let text_id = block.add_text(text)?;
                CellSource::Formula(block.add_formula(NewFormula {
                    text: text_id,
                    held_spill: None,
                    saved: None,
                })?)
            }
            Self::Error(error) => CellSource::Error(*error),
        })
    }

    fn read(input: &mut Input<'t, '_>) -> Self {
        let cell = match input.kind() {
            Some(JsonKind::Bool) => Self::Bool(bool::read(input)),
            Some(JsonKind::Number) => Self::Number(input.number()),
            Some(JsonKind::String) => Self::Text(input.string()),
            Some(JsonKind::Object) => Self::read_named(input),
            Some(JsonKind::Array) => {
                input.explain(|| format!("is a list, and a cell takes {CELL_FORMS}"));
                Self::Blank
            }
            Some(JsonKind::Null) | None => Self::Blank,
        };

        match cell.fault() {
            None => cell,
            Some(reason) => {
                input.explain(|| reason);
                Self::Blank
            }
        }
    }

    /// `{"formula":"=A1"}` or `{"error":"#N/A"}`. A text is never taken for a formula,
    /// so a value from a customer that starts with `=` can't become one.
    fn read_named(input: &mut Input<'t, '_>) -> Self {
        let fields = Fields::open(input, &["formula", "error"]);
        let formula: Option<String> = fields.field("formula");
        let error: Option<String> = fields.field("error");

        match (formula, error) {
            (Some(text), None) => Self::Formula(Cow::Owned(text)),
            (None, Some(shown)) => CellError::from_shown_text(&shown).map_or_else(
                || {
                    input.explain(|| "names no error, and Excel's look like #N/A".to_owned());
                    Self::Blank
                },
                Self::Error,
            ),
            _ => {
                input.explain(|| "needs either formula or error".to_owned());
                Self::Blank
            }
        }
    }
}

impl CellInputs {
    pub(super) fn read(input: &mut Input<'_, '_>) -> Self {
        if input.kind() != Some(JsonKind::Array) {
            return Self::One(CellInput::read(input).into_owned());
        }

        let size = size_of_rows(&mut input.copy(), "values").filter(|_| !input.has_fault());
        let Some(rows_and_columns) = size else {
            return Self::Nothing;
        };

        let block = read_rows(input, rows_and_columns).ok();
        input.checked(block.map(Self::Block), || Self::Nothing)
    }
}

/// The rows, and the cells in the first one, which every row has to have. It is
/// known before room is made for the cells, so a short text can't ask for much.
/// `None` without any cells.
pub(super) fn size_of_rows(input: &mut Input<'_, '_>, field: &str) -> Option<BlockSize> {
    let mut row_count = 0;
    let mut first_count = None;

    input.each_entry(usize_from_u32(Axis::Row.length()), |row| {
        if row.kind() != Some(JsonKind::Array) {
            let given = name_of(row.kind());
            row.explain(|| {
                format!(
                    "is {given}, and {field} takes rows: [[1, 2, 3]] is one row, and \
                     [[1], [2], [3]] is one column"
                )
            });
            row.skip();
            return;
        }

        let mut count = 0;
        row.each_entry(usize_from_u32(Axis::Column.length()), |cell| {
            cell.skip();
            count += 1;
        });

        let expected = *first_count.get_or_insert(count);
        if count != expected {
            row.explain(|| format!("has the length {count}, and {field}[0] has {expected}"));
        }
        row_count += 1;
    });

    BlockSize::new(row_count, first_count?)
}

/// With its article.
pub(super) const fn name_of(kind: Option<JsonKind>) -> &'static str {
    match kind {
        Some(JsonKind::Null) => "null",
        Some(JsonKind::Bool) => "true or false",
        Some(JsonKind::Number) => "a number",
        Some(JsonKind::String) => "a text",
        Some(JsonKind::Array) => "a list",
        Some(JsonKind::Object) => "an object",
        None => "nothing",
    }
}

fn read_rows(input: &mut Input<'_, '_>, size: BlockSize) -> Result<CellBlock, BlockError> {
    let mut block = CellBlockBuilder::new(size, BlockParts::Content)?;
    let mut outcome = Ok(());
    let mut at = CellOffset { row: 0, column: 0 };

    input.each_entry(usize::MAX, |row| {
        at.column = 0;
        row.each_entry(usize::MAX, |cell| {
            let content = CellInput::read(cell);
            if outcome.is_ok() {
                outcome = content
                    .source(&mut block)
                    .and_then(|source| block.set_content(at, source));
            }
            at.column += 1;
        });
        at.row += 1;
    });

    outcome.map(|()| block.finish())
}

#[cfg(test)]
mod tests;
