use std::borrow::Cow;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, CellError, JsonKind};

use crate::cell_block::builder::{
    BlockError, BlockParts, CellBlockBuilder, CellSource, NewFormula,
};
use crate::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset};
use crate::record::{Fields, Input, Record};
use crate::text_rules::is_within;

const TEXT_UNITS_MAX: usize = 32_767;
const FORMULA_UNITS_MAX: usize = 8_192;

const CELL_FORMS: &str =
    r##"a number, a text, true, false, null, {"text": "=x"} or {"error": "#N/A"}"##;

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
    /// A text that starts with `=` is a formula. Nothing else is interpreted.
    fn from_text(text: Cow<'t, str>) -> Self {
        if text.len() > 1 && text.starts_with('=') {
            Self::Formula(text)
        } else {
            Self::Text(text)
        }
    }

    /// What is wrong with it, as the rest of a sentence.
    fn fault(&self) -> Option<String> {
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
            Self::Text(text) => too_long(text, TEXT_UNITS_MAX, "cell"),
            Self::Formula(text) => too_long(text, FORMULA_UNITS_MAX, "formula"),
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
            Some(JsonKind::String) => Self::from_text(input.string()),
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

    /// `{"text":"=x"}` or `{"error":"#N/A"}`.
    fn read_named(input: &mut Input<'t, '_>) -> Self {
        let fields = Fields::open(input, &["text", "error"]);
        let text: Option<String> = fields.field("text");
        let error: Option<String> = fields.field("error");

        match (text, error) {
            (Some(plain), None) => Self::Text(Cow::Owned(plain)),
            (None, Some(shown)) => error_from_text(&shown).map_or_else(
                || {
                    input.explain(|| "names no error, and Excel's look like #N/A".to_owned());
                    Self::Blank
                },
                Self::Error,
            ),
            _ => {
                input.explain(|| "needs either text or error".to_owned());
                Self::Blank
            }
        }
    }
}

fn error_from_text(text: &str) -> Option<CellError> {
    (0..)
        .map_while(CellError::from_stored)
        .find(|error| error.shown_text() == text)
}

impl CellInputs {
    pub(super) fn read(input: &mut Input<'_, '_>) -> Self {
        if input.kind() != Some(JsonKind::Array) {
            return Self::One(CellInput::read(input).into_owned());
        }

        let (row_count, column_count) = count_cells(&mut input.copy());
        let size = BlockSize::new(row_count, column_count).filter(|_| !input.has_fault());
        let Some(rows_and_columns) = size else {
            return Self::Nothing;
        };

        let block = read_rows(input, rows_and_columns).ok();
        input.checked(block.map(Self::Block), || Self::Nothing)
    }
}

/// The rows, and the cells in the first one, which every row has to have. It is
/// known before room is made for the cells, so a short text can't ask for much.
fn count_cells(input: &mut Input<'_, '_>) -> (u32, u32) {
    let mut row_count = 0;
    let mut first_count = None;

    input.each_entry(usize_from_u32(Axis::Row.length()), &mut |row| {
        if row.kind() != Some(JsonKind::Array) {
            let given = name_of(row.kind());
            row.explain(|| {
                format!(
                    "is {given}, and values takes rows: [[1, 2, 3]] is one row, and \
                     [[1], [2], [3]] is one column"
                )
            });
            row.skip();
            return;
        }

        let mut count = 0;
        row.each_entry(usize_from_u32(Axis::Column.length()), &mut |cell| {
            cell.skip();
            count += 1;
        });

        let expected = *first_count.get_or_insert(count);
        if count != expected {
            row.explain(|| format!("has the length {count}, and values[0] has {expected}"));
        }
        row_count += 1;
    });

    (row_count, first_count.unwrap_or_default())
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

    input.each_entry(usize::MAX, &mut |row| {
        at.column = 0;
        row.each_entry(usize::MAX, &mut |cell| {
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
