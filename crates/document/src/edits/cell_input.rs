use std::borrow::Cow;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, CellError, JsonKind};

use crate::cell_block::builder::{
    BlockError, BlockParts, CellBlockBuilder, CellSource, NewFormula, TextId,
};
use crate::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset};
use crate::edits::received_block::ReceivedBlocks;
use crate::formula::Formula;
use crate::record::{Fields, Input, Record};
use crate::scalar_value::CellText;
use crate::text_rules::is_within;

const CELL_FORMS: &str = r##"a number, a text, true, false, null, {"text": "007"}, {"formula": "=A1"} or {"error": "#N/A"}"##;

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
    Unread(UnreadTexts),
    /// Rows without cells, such as those of a query without results.
    Nothing,
}

/// Cells from another program. Their texts are read for the cells where they land, as if
/// someone typed them there.
#[derive(Clone, Debug)]
pub struct UnreadTexts {
    pub block: CellBlock,
    /// Row by row, the texts that stay letter for letter.
    pub kept: Vec<CellOffset>,
    pub runs_formulas: bool,
}

/// How an edit wants its texts read.
#[derive(Clone, Copy, Debug)]
pub(super) struct ParseTexts {
    /// For an app that lets formulas from other programs run.
    runs_formulas: bool,
}

impl ParseTexts {
    /// `None` leaves each text as it is.
    pub(super) fn read(input: &mut Input<'_, '_>) -> Option<Self> {
        if input.kind() != Some(JsonKind::Object) {
            return bool::read(input).then_some(Self {
                runs_formulas: false,
            });
        }

        let fields = Fields::open(input, &["runFormulas"]);
        let runs_formulas: Option<bool> = fields.field("runFormulas");
        Some(Self {
            runs_formulas: runs_formulas.unwrap_or(false),
        })
    }
}

impl<'t> CellInput<'t> {
    /// What is wrong with it, as the rest of a sentence.
    pub(crate) fn fault(&self) -> Option<String> {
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

    /// `None` for a cell that isn't loaded.
    #[must_use]
    pub fn from_block(cell: BlockCell<'t>) -> Option<Self> {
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

    /// # Errors
    ///
    /// The block has no room for its text.
    pub fn source(&self, block: &mut CellBlockBuilder) -> Result<CellSource, BlockError> {
        Ok(match self {
            Self::Blank => CellSource::Blank,
            Self::Number(number) => CellSource::Number(*number),
            Self::Bool(is_true) => CellSource::Bool(*is_true),
            Self::Text(text) => CellSource::Text(block.add_text(text)?),
            Self::Formula(text) => {
                let text_id = block.add_text(text)?;
                plain_formula(block, text_id)?
            }
            Self::Error(error) => CellSource::Error(*error),
        })
    }

    fn read(input: &mut Input<'t, '_>) -> Self {
        let cell = match input.kind() {
            Some(JsonKind::Bool) => Self::Bool(bool::read(input)),
            Some(JsonKind::Number) => Self::Number(input.number()),
            Some(JsonKind::String) => Self::Text(input.string()),
            Some(JsonKind::Object) => {
                let fields = Fields::open(input, &["text", "formula", "error"]);
                Self::named(&fields, input)
            }
            Some(JsonKind::Array) => {
                input.explain(|| format!("is a list, and a cell takes {CELL_FORMS}"));
                Self::Blank
            }
            Some(JsonKind::Null) | None => Self::Blank,
        };

        cell.without_fault(input)
    }

    fn without_fault(self, input: &Input<'_, '_>) -> Self {
        match self.fault() {
            None => self,
            Some(reason) => {
                input.explain(|| reason);
                Self::Blank
            }
        }
    }

    /// `{"text":"007"}`, `{"formula":"=A1"}` or `{"error":"#N/A"}`. A text is never taken for
    /// a formula, so a value from a customer that starts with `=` can't become one.
    fn named(fields: &Fields<'_, '_>, input: &Input<'_, '_>) -> Self {
        let text: Option<String> = fields.field("text");
        let formula: Option<String> = fields.field("formula");
        let error: Option<String> = fields.field("error");

        match (text, formula, error) {
            (Some(kept), None, None) => Self::Text(Cow::Owned(kept)),
            (None, Some(written), None) => Self::Formula(Cow::Owned(written)),
            (None, None, Some(shown)) => CellError::from_shown_text(&shown).map_or_else(
                || {
                    input.explain(|| "names no error, and Excel's look like #N/A".to_owned());
                    Self::Blank
                },
                Self::Error,
            ),
            _ => {
                input.explain(|| "needs one of text, formula and error".to_owned());
                Self::Blank
            }
        }
    }
}

/// A formula without a result, for one cell.
pub(super) fn plain_formula(
    block: &mut CellBlockBuilder,
    text: TextId,
) -> Result<CellSource, BlockError> {
    let formula = block.add_formula(NewFormula {
        text,
        held_spill: None,
        saved: None,
    })?;
    Ok(CellSource::Formula(formula))
}

impl CellInputs {
    pub(super) fn read(
        input: &mut Input<'_, '_>,
        blocks: &mut ReceivedBlocks,
        parse: Option<ParseTexts>,
    ) -> Self {
        if input.kind() == Some(JsonKind::Object) {
            return Self::read_named(input, blocks, parse);
        }
        if input.kind() != Some(JsonKind::Array) {
            return Self::one(CellInput::read(input), input, parse);
        }

        let size = size_of_rows(&mut input.copy(), "values").filter(|_| !input.has_fault());
        let Some(rows_and_columns) = size else {
            return Self::Nothing;
        };

        let found = read_rows(input, rows_and_columns).ok();
        let values = found.map(|(block, kept)| Self::of_block(block, kept, parse));
        input.checked(values, || Self::Nothing)
    }

    fn one(cell: CellInput<'_>, input: &Input<'_, '_>, parse: Option<ParseTexts>) -> Self {
        if parse.is_some() {
            input.explain(|| "needs rows such as [[\"1/2\"]] when parseTexts is there".to_owned());
        }
        Self::One(cell.into_owned())
    }

    fn of_block(block: CellBlock, kept: Vec<CellOffset>, parse: Option<ParseTexts>) -> Self {
        match parse {
            None => Self::Block(block),
            Some(ParseTexts { runs_formulas }) => Self::Unread(UnreadTexts {
                block,
                kept,
                runs_formulas,
            }),
        }
    }

    /// `None` for a value that isn't in rows.
    pub(super) const fn size(&self) -> Option<BlockSize> {
        match self {
            Self::Block(block) | Self::Unread(UnreadTexts { block, .. }) => Some(block.size()),
            Self::One(_) | Self::Nothing => None,
        }
    }

    /// `{"block":0}`, or one cell as in [`CellInput::named`].
    fn read_named(
        input: &mut Input<'_, '_>,
        blocks: &mut ReceivedBlocks,
        parse: Option<ParseTexts>,
    ) -> Self {
        let fields = Fields::open(input, &["text", "formula", "error", "block"]);
        let block: Option<u32> = fields.field("block");
        let Some(place) = block else {
            let cell = CellInput::named(&fields, input).without_fault(input);
            return Self::one(cell, input, parse);
        };

        let names_cell = ["text", "formula", "error"]
            .into_iter()
            .any(|name| fields.has(name));
        let content = if names_cell {
            Err("needs one of text, formula, error and block".to_owned())
        } else {
            blocks.take(place).map(CellBlock::from)
        };
        content.map_or_else(
            |reason| {
                input.explain(|| reason);
                Self::Nothing
            },
            |block| Self::of_block(block, Vec::new(), parse),
        )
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

/// With the cells given as `{"text": …}`.
fn read_rows(
    input: &mut Input<'_, '_>,
    size: BlockSize,
) -> Result<(CellBlock, Vec<CellOffset>), BlockError> {
    let mut block = CellBlockBuilder::new(size, BlockParts::Content)?;
    let mut kept = Vec::new();
    let mut outcome = Ok(());
    let mut at = CellOffset { row: 0, column: 0 };

    input.each_entry(usize::MAX, |row| {
        at.column = 0;
        row.each_entry(usize::MAX, |cell| {
            let is_named = cell.kind() == Some(JsonKind::Object);
            let content = CellInput::read(cell);
            if is_named && matches!(content, CellInput::Text(_)) {
                kept.push(at);
            }
            if outcome.is_ok() {
                outcome = content
                    .source(&mut block)
                    .and_then(|source| block.set_content(at, source));
            }
            at.column += 1;
        });
        at.row += 1;
    });

    outcome.map(|()| (block.finish(), kept))
}

#[cfg(test)]
mod tests;
