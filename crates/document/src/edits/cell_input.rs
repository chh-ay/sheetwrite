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

    fn is_valid(&self) -> bool {
        match self {
            Self::Blank | Self::Bool(_) | Self::Error(_) => true,
            Self::Number(number) => number.is_finite(),
            Self::Text(text) => is_within(text, TEXT_UNITS_MAX),
            Self::Formula(text) => is_within(text, FORMULA_UNITS_MAX),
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
            Some(JsonKind::Null) => Some(Self::Blank),
            Some(JsonKind::Bool) => Some(Self::Bool(bool::read(input))),
            Some(JsonKind::Number) => Some(Self::Number(input.number())),
            Some(JsonKind::String) => Some(Self::from_text(input.string())),
            Some(JsonKind::Object) => Self::read_named(input),
            Some(JsonKind::Array) | None => None,
        };

        input.checked(cell.filter(Self::is_valid), || Self::Blank)
    }

    /// `{"text":"=x"}` or `{"error":"#N/A"}`.
    fn read_named(input: &mut Input<'t, '_>) -> Option<Self> {
        let fields = Fields::open(input, &["text", "error"]);
        let text: Option<String> = fields.field("text");
        let error: Option<String> = fields.field("error");

        match (text, error) {
            (Some(plain), None) => Some(Self::Text(Cow::Owned(plain))),
            (None, Some(shown)) => error_from_text(&shown).map(Self::Error),
            _ => None,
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

        let block = size_of_rows(&mut input.copy()).and_then(|size| read_rows(input, size).ok());
        input.checked(block.map(Self::Block), || Self::One(CellInput::Blank))
    }
}

/// `None` unless every row has as many cells as the first. It is known before
/// room is made for the cells, so a short text can't ask for much.
fn size_of_rows(input: &mut Input<'_, '_>) -> Option<BlockSize> {
    let mut row_count = 0;
    let mut column_count = None;

    input.each_entry(usize_from_u32(Axis::Row.length()), &mut |row| {
        let mut cell_count = 0;
        row.each_entry(usize_from_u32(Axis::Column.length()), &mut |cell| {
            cell.skip();
            cell_count += 1;
        });

        if *column_count.get_or_insert(cell_count) != cell_count {
            row.refuse();
        }
        row_count += 1;
    });

    if input.has_fault() {
        return None;
    }

    BlockSize::new(row_count, column_count?)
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
