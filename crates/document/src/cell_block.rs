pub(crate) mod builder;
pub(crate) mod bytes;
mod texts;

use std::num::NonZeroU32;

use sheetwrite_base::cell_kind::{
    is_source_kind, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::CellError;

use texts::Texts;

const KIND_NOT_LOADED: u8 = 16;
const _: () = assert!(
    !is_source_kind(KIND_NOT_LOADED),
    "a cell that is not loaded never reads as a stored kind"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockSize {
    pub rows: NonZeroU32,
    pub columns: NonZeroU32,
}

impl BlockSize {
    /// A run of cells in the bytes stores its count in 31 bits.
    pub const CELLS_MAX: u32 = u32::MAX >> 1;

    #[must_use]
    pub const fn new(row_count: u32, column_count: u32) -> Option<Self> {
        match (NonZeroU32::new(row_count), NonZeroU32::new(column_count)) {
            (Some(rows), Some(columns)) => Some(Self { rows, columns }),
            _ => None,
        }
    }

    #[must_use]
    pub const fn cell_count(self) -> Option<u32> {
        match self.rows.get().checked_mul(self.columns.get()) {
            Some(count) if count <= Self::CELLS_MAX => Some(count),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellOffset {
    pub row: u32,
    pub column: u32,
}

/// Writing a block to a sheet leaves the part it does not hold unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockParts {
    Content,
    Styles,
    ContentAndStyles,
}

impl BlockParts {
    #[must_use]
    pub const fn has_content(self) -> bool {
        matches!(self, Self::Content | Self::ContentAndStyles)
    }

    #[must_use]
    pub const fn has_styles(self) -> bool {
        matches!(self, Self::Styles | Self::ContentAndStyles)
    }
}

/// The payload is a number's bits, 0 or 1, an error's slot, or an index into
/// the block's texts or formulas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) kind: u8,
    pub(crate) payload: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FormulaCell {
    pub(crate) text: u32,
    pub(crate) held_spill: Option<BlockSize>,
    pub(crate) saved: Option<Stored>,
}

/// Column by column, because the engine reads sheets that way.
#[derive(Clone, Debug, Default)]
pub(crate) struct Content {
    pub(crate) kinds: Vec<u8>,
    pub(crate) payloads: Vec<u64>,
    pub(crate) texts: Texts,
    pub(crate) formulas: Vec<FormulaCell>,
}

impl Content {
    pub(crate) fn clear(&mut self) {
        self.kinds.clear();
        self.payloads.clear();
        self.texts.clear();
        self.formulas.clear();
    }

    pub(crate) fn is_valid_value(&self, stored: Stored) -> bool {
        let Stored { kind, payload } = stored;
        match kind {
            KIND_EMPTY => payload == 0,
            KIND_NUMBER => f64::from_bits(payload).is_finite(),
            KIND_STRING => self.texts.contains(payload),
            KIND_BOOL => payload <= 1,
            KIND_ERROR => CellError::from_slot(payload).is_some(),
            _ => false,
        }
    }

    pub(crate) fn is_valid(&self, stored: Stored) -> bool {
        match stored.kind {
            KIND_FORMULA => {
                usize::try_from(stored.payload).is_ok_and(|position| position < self.formulas.len())
            }
            KIND_NOT_LOADED => stored.payload == 0,
            _ => self.is_valid_value(stored),
        }
    }

    /// `None` only for content that [`Self::is_valid`] refuses.
    fn decode(&self, stored: Stored) -> Option<BlockCell<'_>> {
        let Stored { kind, payload } = stored;
        let cell = match kind {
            KIND_EMPTY => BlockCell::Blank,
            KIND_NUMBER => BlockCell::Number(f64::from_bits(payload)),
            KIND_STRING => BlockCell::Text(self.texts.get(u32::try_from(payload).ok()?)?),
            KIND_BOOL => BlockCell::Bool(payload != 0),
            KIND_ERROR => BlockCell::Error(CellError::from_slot(payload)?),
            KIND_FORMULA => BlockCell::Formula(BlockFormula {
                content: self,
                formula: self.formulas.get(usize::try_from(payload).ok()?)?,
            }),
            KIND_NOT_LOADED => BlockCell::NotLoaded,
            _ => return None,
        };

        Some(cell)
    }
}

/// Styles are numbers of the workbook the block was taken from, so it can be
/// written only to that workbook.
#[derive(Clone, Debug, Default)]
pub struct CellBlock {
    shape: Option<Shape>,
    content: Content,
    styles: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Shape {
    pub(crate) size: BlockSize,
    pub(crate) parts: BlockParts,
}

impl CellBlock {
    #[must_use]
    pub fn size(&self) -> Option<BlockSize> {
        self.shape.map(|shape| shape.size)
    }

    #[must_use]
    pub fn parts(&self) -> Option<BlockParts> {
        self.shape.map(|shape| shape.parts)
    }

    #[must_use]
    pub fn cell(&self, at: CellOffset) -> Option<BlockCell<'_>> {
        let position = self.position(at)?;
        self.content.decode(Stored {
            kind: *self.content.kinds.get(position)?,
            payload: *self.content.payloads.get(position)?,
        })
    }

    #[must_use]
    pub fn style(&self, at: CellOffset) -> Option<u32> {
        self.styles.get(self.position(at)?).copied()
    }

    fn position(&self, at: CellOffset) -> Option<usize> {
        position_in(self.size()?, at)
    }

    pub(crate) const fn content(&self) -> &Content {
        &self.content
    }

    pub(crate) fn styles(&self) -> &[u32] {
        &self.styles
    }

    pub(crate) fn clear_for_reading(&mut self) -> (&mut Content, &mut Vec<u32>) {
        self.shape = None;
        self.content.clear();
        self.styles.clear();

        (&mut self.content, &mut self.styles)
    }

    pub(crate) const fn set_shape(&mut self, shape: Shape) {
        self.shape = Some(shape);
    }
}

const fn position_in(size: BlockSize, at: CellOffset) -> Option<usize> {
    if at.row >= size.rows.get() || at.column >= size.columns.get() {
        return None;
    }

    // Both are inside the block, whose cell count fits `u32`.
    Some(usize_from_u32(at.column * size.rows.get() + at.row))
}

#[derive(Clone, Copy, Debug)]
pub enum BlockCell<'a> {
    Blank,
    Number(f64),
    Text(&'a str),
    Bool(bool),
    Error(CellError),
    Formula(BlockFormula<'a>),
    NotLoaded,
}

impl BlockCell<'_> {
    /// Numbers compare by their bits, so 0 and -0 differ. A formula's spill and
    /// saved result are not compared: nobody typed them.
    #[must_use]
    pub fn same_source(&self, other: &BlockCell<'_>) -> bool {
        match (self, other) {
            (Self::Blank, BlockCell::Blank) | (Self::NotLoaded, BlockCell::NotLoaded) => true,
            (Self::Number(first), BlockCell::Number(second)) => first.to_bits() == second.to_bits(),
            (Self::Text(first), BlockCell::Text(second)) => first == second,
            (Self::Bool(first), BlockCell::Bool(second)) => first == second,
            (Self::Error(first), BlockCell::Error(second)) => first == second,
            (Self::Formula(first), BlockCell::Formula(second)) => first.text() == second.text(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BlockFormula<'a> {
    content: &'a Content,
    formula: &'a FormulaCell,
}

impl<'a> BlockFormula<'a> {
    #[must_use]
    pub fn text(&self) -> &'a str {
        // The builder and the reader checked the index: the default never shows.
        self.content
            .texts
            .get(self.formula.text)
            .unwrap_or_default()
    }

    /// Of two overlapping spills the older one holds the cells, which the
    /// formulas alone do not tell.
    #[must_use]
    pub const fn held_spill(&self) -> Option<BlockSize> {
        self.formula.held_spill
    }

    /// A circular formula shows the result its file saved until it calculates.
    #[must_use]
    pub fn saved(&self) -> Option<BlockCell<'a>> {
        self.content.decode(self.formula.saved?)
    }
}

#[cfg(test)]
mod tests;
