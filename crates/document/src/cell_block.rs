pub(crate) mod builder;
pub(crate) mod bytes;
mod selected;
mod texts;

use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::{div_floor, u32_from_usize, usize_from_u32};
use sheetwrite_base::{CellError, CellKind};

use texts::Texts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Loaded(CellKind),
    NotLoaded,
}

impl BlockKind {
    pub(crate) const BLANK: Self = Self::Loaded(CellKind::Empty);

    const NOT_LOADED_BYTE: u8 = 16;

    pub(crate) const fn byte(self) -> u8 {
        match self {
            Self::Loaded(kind) => kind.byte(),
            Self::NotLoaded => Self::NOT_LOADED_BYTE,
        }
    }

    pub(crate) const fn from_byte(byte: u8) -> Option<Self> {
        match CellKind::from_byte(byte) {
            Some(kind) => Some(Self::Loaded(kind)),
            None if byte == Self::NOT_LOADED_BYTE => Some(Self::NotLoaded),
            None => None,
        }
    }
}

const _: () = assert!(
    CellKind::from_byte(BlockKind::NOT_LOADED_BYTE).is_none() && size_of::<BlockKind>() == 1,
    "a cell that is not loaded has a byte of its own, and a kind takes one byte"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockSize {
    pub rows: NonZeroU32,
    pub columns: NonZeroU32,
}

impl BlockSize {
    pub const ONE_CELL: Self = Self {
        rows: NonZeroU32::MIN,
        columns: NonZeroU32::MIN,
    };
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

    /// Of the cell at `position`, counted down one column after the other.
    pub(crate) fn offset_of(self, position: usize) -> CellOffset {
        let row_count = usize_from_u32(self.rows.get());
        CellOffset {
            row: u32_from_usize(position % row_count),
            column: u32_from_usize(div_floor(position, row_count)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellOffset {
    pub row: u32,
    pub column: u32,
}

/// The payload is a number's bits, 0 or 1, an error's slot, or an index into
/// the block's texts or formulas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) kind: BlockKind,
    pub(crate) payload: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FormulaCell {
    pub(crate) text: u32,
    pub(crate) held_spill: Option<BlockSize>,
    pub(crate) saved: Option<Stored>,
}

/// Column by column, because the engine reads sheets that way.
#[derive(Clone, Debug)]
pub(crate) struct Content {
    pub(crate) kinds: Vec<BlockKind>,
    pub(crate) payloads: Vec<u64>,
    pub(crate) texts: Texts,
    pub(crate) formulas: Vec<FormulaCell>,
}

impl Content {
    /// `None` for what no cell holds. The builder and the reader keep nothing
    /// that this refuses.
    pub(crate) fn decode(&self, stored: Stored) -> Option<BlockCell<'_>> {
        let Stored { kind, payload } = stored;
        match kind {
            BlockKind::Loaded(CellKind::Empty) => (payload == 0).then_some(BlockCell::Blank),
            BlockKind::Loaded(CellKind::Number) => {
                let number = f64::from_bits(payload);
                number.is_finite().then_some(BlockCell::Number(number))
            }
            BlockKind::Loaded(CellKind::String) => {
                let text = self.texts.get(u32::try_from(payload).ok()?)?;
                Some(BlockCell::Text(text))
            }
            BlockKind::Loaded(CellKind::Bool) => {
                (payload <= 1).then_some(BlockCell::Bool(payload == 1))
            }
            BlockKind::Loaded(CellKind::Error) => {
                CellError::from_stored(payload).map(BlockCell::Error)
            }
            BlockKind::Loaded(CellKind::Formula) => {
                let formula = self.formulas.get(usize::try_from(payload).ok()?)?;
                Some(BlockCell::Formula(BlockFormula {
                    content: self,
                    formula,
                }))
            }
            BlockKind::NotLoaded => (payload == 0).then_some(BlockCell::NotLoaded),
        }
    }

    /// A saved result is a value: not a formula, and not a cell left unread.
    pub(crate) fn is_valid_formula(&self, formula: &FormulaCell) -> bool {
        let is_value = |saved| {
            !matches!(
                self.decode(saved),
                None | Some(BlockCell::Formula(_) | BlockCell::NotLoaded)
            )
        };

        self.texts.get(formula.text).is_some() && formula.saved.is_none_or(is_value)
    }

    /// The position of the first cell that [`Self::decode`] refuses.
    pub(crate) fn first_invalid_cell(&self) -> Option<usize> {
        if self.can_decode_every_cell() {
            return None;
        }

        let mut cells = self.kinds.iter().zip(&self.payloads);
        cells.position(|(&kind, &payload)| self.decode(Stored { kind, payload }).is_none())
    }

    /// Whether [`Self::decode`] accepts every cell, without decoding them.
    ///
    /// What a cell holds is valid when it is below a limit that only its kind
    /// sets, so nothing branches here. With a branch for each cell, a block of
    /// numbers took half as long again to read.
    fn can_decode_every_cell(&self) -> bool {
        /// Without its sign, every finite number is below infinity.
        const INFINITY_WITHOUT_SIGN: u64 = f64::INFINITY.to_bits() << 1;
        const NUMBER: BlockKind = BlockKind::Loaded(CellKind::Number);
        // Every kind's byte is below 32, and the mask spares the bounds check.
        let index = |kind: BlockKind| usize::from(kind.byte() & 31);
        let count = |length| u64::from(u32_from_usize(length));

        let mut limits = [0_u64; 32];
        for (kind, limit) in [
            (BlockKind::BLANK, 1),
            (NUMBER, INFINITY_WITHOUT_SIGN),
            (
                BlockKind::Loaded(CellKind::String),
                count(self.texts.ends().len()),
            ),
            (BlockKind::Loaded(CellKind::Bool), 2),
            (BlockKind::Loaded(CellKind::Error), count(CellError::COUNT)),
            (
                BlockKind::Loaded(CellKind::Formula),
                count(self.formulas.len()),
            ),
            (BlockKind::NotLoaded, 1),
        ] {
            limits[index(kind)] = limit;
        }

        let cells = self.kinds.iter().zip(&self.payloads);
        let is_above_a_limit = cells.fold(0, |above, (&kind, payload)| {
            let without_sign = payload << u32::from(kind == NUMBER);
            above | u8::from(without_sign >= limits[index(kind)])
        });

        is_above_a_limit == 0
    }

    const fn byte_length(&self) -> usize {
        size_of_val(self.kinds.as_slice())
            + size_of_val(self.payloads.as_slice())
            + size_of_val(self.formulas.as_slice())
            + self.texts.byte_length()
    }

    /// Everything kept can be decoded. If it couldn't, the cell would count as
    /// not loaded, which never overwrites anything.
    fn kept(&self, stored: Stored) -> BlockCell<'_> {
        let cell = self.decode(stored);
        debug_assert!(cell.is_some(), "a block keeps only what a cell can hold");
        cell.unwrap_or(BlockCell::NotLoaded)
    }
}

/// Styles are numbers of the workbook the block was taken from, so it can be
/// written only to that workbook, and nothing sends one to a peer yet.
#[derive(Clone, Debug)]
pub struct CellBlock {
    size: BlockSize,
    data: BlockData,
}

/// The first cell of a block whose style isn't in a list.
pub(crate) struct UnknownStyle {
    pub(crate) at: CellOffset,
    pub(crate) style: u32,
}

/// A block as two. A half that it doesn't hold is `None`.
pub(crate) struct BlockHalves {
    pub(crate) content: Option<CellBlock>,
    pub(crate) styles: Option<CellBlock>,
}

/// Each list has one entry per cell of the block.
#[derive(Clone, Debug)]
enum BlockData {
    Content(Content),
    Styles(Vec<u32>),
    Both(Content, Vec<u32>),
}

impl CellBlock {
    #[must_use]
    pub const fn size(&self) -> BlockSize {
        self.size
    }

    pub(crate) fn into_halves(self) -> BlockHalves {
        let Self { size, data } = self;
        let (content, styles) = match data {
            BlockData::Content(content) => (Some(content), None),
            BlockData::Styles(styles) => (None, Some(styles)),
            BlockData::Both(content, styles) => (Some(content), Some(styles)),
        };

        BlockHalves {
            content: content.map(|own| Self {
                size,
                data: BlockData::Content(own),
            }),
            styles: styles.map(|own| Self {
                size,
                data: BlockData::Styles(own),
            }),
        }
    }

    /// Gives each style `n` the number `numbers[n]`.
    pub(crate) fn renumber_styles(&mut self, numbers: &[u32]) -> Result<(), UnknownStyle> {
        let size = self.size;
        if let BlockData::Styles(styles) | BlockData::Both(_, styles) = &mut self.data {
            for (position, style) in styles.iter_mut().enumerate() {
                *style = *numbers
                    .get(usize_from_u32(*style))
                    .ok_or_else(|| UnknownStyle {
                        at: size.offset_of(position),
                        style: *style,
                    })?;
            }
        }

        Ok(())
    }

    /// The memory that the cells take.
    #[must_use]
    pub const fn byte_length(&self) -> usize {
        match &self.data {
            BlockData::Content(content) => content.byte_length(),
            BlockData::Styles(styles) => size_of_val(styles.as_slice()),
            BlockData::Both(content, styles) => {
                content.byte_length() + size_of_val(styles.as_slice())
            }
        }
    }

    /// `None` when the block holds only styles. Writing it to a sheet then
    /// leaves the content there unchanged.
    #[must_use]
    pub const fn content(&self) -> Option<BlockContent<'_>> {
        match &self.data {
            BlockData::Content(content) | BlockData::Both(content, _) => Some(BlockContent {
                size: self.size,
                content,
            }),
            BlockData::Styles(_) => None,
        }
    }

    /// `None` when the block holds only content. Writing it to a sheet then
    /// leaves the styles there unchanged.
    #[must_use]
    pub fn styles(&self) -> Option<BlockStyles<'_>> {
        match &self.data {
            BlockData::Styles(styles) | BlockData::Both(_, styles) => Some(BlockStyles {
                size: self.size,
                styles,
            }),
            BlockData::Content(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BlockContent<'a> {
    size: BlockSize,
    content: &'a Content,
}

impl<'a> BlockContent<'a> {
    #[must_use]
    pub const fn formula_count(self) -> usize {
        self.content.formulas.len()
    }

    /// `None` outside the block.
    #[must_use]
    pub fn cell(self, at: CellOffset) -> Option<BlockCell<'a>> {
        let position = position_in(self.size, at)?;

        Some(self.content.kept(Stored {
            kind: *self.content.kinds.get(position)?,
            payload: *self.content.payloads.get(position)?,
        }))
    }

    /// The kind of each cell, column by column, without a look at what it holds.
    /// `None` for one that isn't loaded.
    pub fn kinds(self) -> impl Iterator<Item = Option<CellKind>> + 'a {
        self.content.kinds.iter().map(|kind| match *kind {
            BlockKind::Loaded(loaded) => Some(loaded),
            BlockKind::NotLoaded => None,
        })
    }

    /// For each cell, as [`Self::kinds`]: a number, 0 or 1 for a boolean, the slot
    /// of an error, and 0 for the others.
    pub fn numbers(self) -> impl Iterator<Item = f64> + 'a {
        self.stored().map(|Stored { kind, payload }| match kind {
            BlockKind::Loaded(CellKind::Number) => f64::from_bits(payload),
            BlockKind::Loaded(CellKind::Bool | CellKind::Error) => {
                u32::try_from(payload).map_or(0.0, f64::from)
            }
            BlockKind::Loaded(CellKind::Empty | CellKind::String | CellKind::Formula)
            | BlockKind::NotLoaded => 0.0,
        })
    }

    /// For each cell, as [`Self::kinds`]: a typed text, and an empty one for the
    /// others.
    pub fn texts(self) -> impl Iterator<Item = &'a str> + 'a {
        self.stored().map(move |stored| {
            let text = (stored.kind == BlockKind::Loaded(CellKind::String))
                .then(|| u32::try_from(stored.payload).ok())
                .flatten();
            text.and_then(|index| self.content.texts.get(index))
                .unwrap_or_default()
        })
    }

    /// The formulas, column by column, each with its position in [`Self::kinds`].
    pub fn formulas(self) -> impl Iterator<Item = (u32, BlockFormula<'a>)> + 'a {
        (0..)
            .zip(self.stored())
            .filter_map(move |(position, stored)| {
                if stored.kind != BlockKind::Loaded(CellKind::Formula) {
                    return None;
                }

                let formula = self
                    .content
                    .formulas
                    .get(usize::try_from(stored.payload).ok()?)?;
                let content = self.content;
                Some((position, BlockFormula { content, formula }))
            })
    }

    fn stored(self) -> impl Iterator<Item = Stored> + 'a {
        let cells = self.content.kinds.iter().zip(&self.content.payloads);
        cells.map(|(&kind, &payload)| Stored { kind, payload })
    }

    /// The cells of each column, from the top down.
    pub fn columns(self) -> impl Iterator<Item = impl Iterator<Item = BlockCell<'a>> + 'a> + 'a {
        let content = self.content;
        let row_count = usize_from_u32(self.size.rows.get());

        content
            .kinds
            .chunks_exact(row_count)
            .zip(content.payloads.chunks_exact(row_count))
            .map(move |(kinds, payloads)| {
                kinds
                    .iter()
                    .zip(payloads)
                    .map(move |(&kind, &payload)| content.kept(Stored { kind, payload }))
            })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BlockStyles<'a> {
    size: BlockSize,
    styles: &'a [u32],
}

impl<'a> BlockStyles<'a> {
    /// `None` outside the block.
    #[must_use]
    pub fn style(self, at: CellOffset) -> Option<u32> {
        self.styles.get(position_in(self.size, at)?).copied()
    }

    pub(crate) fn largest(self) -> Option<u32> {
        self.styles.iter().copied().max()
    }

    /// The styles of each column, from the top down.
    pub fn columns(self) -> std::slice::ChunksExact<'a, u32> {
        self.styles
            .chunks_exact(usize_from_u32(self.size.rows.get()))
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
        let text = self.content.texts.get(self.formula.text);
        debug_assert!(text.is_some(), "a block keeps only formulas with a text");
        text.unwrap_or_default()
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
        Some(self.content.kept(self.formula.saved?))
    }
}

#[cfg(test)]
mod tests;
