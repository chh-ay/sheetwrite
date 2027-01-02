pub(crate) mod builder;
pub(crate) mod bytes;
mod selected;
mod texts;

use self::builder::BlockParts;
use std::collections::BTreeMap;
use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::{fits, u32_from_usize, usize_from_u32};
use sheetwrite_base::{CellError, CellKind};

use builder::BlockError;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FormulaCell {
    pub(crate) text: u32,
    /// The cells that were selected for Ctrl+Shift+Enter. They belong to the formula, also
    /// where its result is smaller or larger.
    pub(crate) array_area: Option<BlockSize>,
    pub(crate) held_spill: Option<BlockSize>,
    /// Its own result, without those of the other cells that it fills.
    pub(crate) saved: Option<Stored>,
}

impl FormulaCell {
    /// How many cells it fills. `None` when that is only its own.
    pub(crate) fn filled_count(&self) -> Option<u32> {
        let area = self.array_area.or(self.held_spill)?;
        area.cell_count().filter(|&count| count > 1)
    }
}

/// The saved results of all cells that one formula fills, its own first, down one column
/// after the other.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FilledResults {
    pub(crate) kinds: Vec<BlockKind>,
    pub(crate) payloads: Vec<u64>,
}

impl FilledResults {
    pub(crate) fn iter(&self) -> impl Iterator<Item = Stored> + '_ {
        let cells = self.kinds.iter().zip(&self.payloads);
        cells.map(|(&kind, &payload)| Stored { kind, payload })
    }
}

impl FromIterator<Stored> for FilledResults {
    fn from_iter<I: IntoIterator<Item = Stored>>(results: I) -> Self {
        let cells = results.into_iter().map(|own| (own.kind, own.payload));
        let (kinds, payloads) = cells.unzip();
        Self { kinds, payloads }
    }
}

/// Column by column, because the engine reads sheets that way.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Content {
    pub(crate) kinds: Vec<BlockKind>,
    pub(crate) payloads: Vec<u64>,
    pub(crate) texts: Texts,
    pub(crate) formulas: Vec<FormulaCell>,
    /// By the index of their formula. The cells themselves are blank.
    pub(crate) filled: BTreeMap<u32, FilledResults>,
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
                let index = u32::try_from(payload).ok()?;
                let formula = self.formulas.get(usize_from_u32(index))?;
                Some(BlockCell::Formula(BlockFormula {
                    content: self,
                    formula,
                    index,
                }))
            }
            BlockKind::NotLoaded => (payload == 0).then_some(BlockCell::NotLoaded),
        }
    }

    /// A saved result is a value: not a formula, and not a cell left unread.
    pub(crate) fn is_result(&self, saved: Stored) -> bool {
        !matches!(
            self.decode(saved),
            None | Some(BlockCell::Formula(_) | BlockCell::NotLoaded)
        )
    }

    pub(crate) fn is_valid_formula(&self, formula: &FormulaCell) -> bool {
        let is_valid_result = formula.saved.is_none_or(|saved| self.is_result(saved));
        self.texts.get(formula.text).is_some() && is_valid_result
    }

    /// Whether [`Self::decode`] accepts every cell, without decoding them.
    ///
    /// What a cell holds is valid when it is below a limit that only its kind
    /// sets, so nothing branches here. With a branch for each cell, a block of
    /// numbers took half as long again to read.
    pub(crate) fn can_decode_every_cell(&self) -> bool {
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

    /// No formula is shared, and none is left over: it would vanish without a word.
    pub(crate) fn has_one_cell_for_each_formula(&self) -> bool {
        let mut has_cell = vec![false; self.formulas.len()];
        let cells = self.kinds.iter().zip(&self.payloads);
        let mut formulas = cells.filter(|cell| *cell.0 == BlockKind::Loaded(CellKind::Formula));
        let are_single = formulas.all(|(_, &index)| {
            let formula = usize::try_from(index).ok();
            let known = formula.and_then(|place| has_cell.get_mut(place));
            known.is_some_and(|is_named| !std::mem::replace(is_named, true))
        });

        are_single && !has_cell.contains(&false)
    }

    fn byte_length(&self) -> usize {
        let filled = self.filled.values();
        let filled_bytes: usize = filled
            .map(|own| size_of_val(own.kinds.as_slice()) + size_of_val(own.payloads.as_slice()))
            .sum();
        size_of_val(self.kinds.as_slice())
            + size_of_val(self.payloads.as_slice())
            + size_of_val(self.formulas.as_slice())
            + filled_bytes
            + self.texts.byte_length()
    }

    fn kept(&self, stored: Stored) -> BlockCell<'_> {
        self.decode(stored)
            .expect("the builder and the reader keep only what a cell can hold")
    }
}

/// The new text of the formula in a cell, `None` when it stays.
pub(crate) type RespellAt<'r> = dyn Fn(CellOffset, &str) -> Option<String> + 'r;

/// Styles are numbers of the workbook the block was taken from, so it can be
/// written only to that workbook, and nothing sends one to a peer yet.
#[derive(Clone, Debug, PartialEq)]
pub struct CellBlock {
    size: BlockSize,
    data: BlockData,
}

/// Each list has one entry per cell of the block.
#[derive(Clone, Debug, PartialEq)]
enum BlockData {
    Content(Content),
    Styles(Vec<u32>),
    Both(Content, Vec<u32>),
}

impl CellBlock {
    pub(crate) const fn parts(&self) -> BlockParts {
        match &self.data {
            BlockData::Content(_) => BlockParts::Content,
            BlockData::Styles(_) => BlockParts::Styles,
            BlockData::Both(..) => BlockParts::ContentAndStyles,
        }
    }

    /// The content and the styles as blocks of their own. One of them if it holds only one.
    pub(crate) fn split(&self) -> Vec<Self> {
        let block = |data| Self {
            size: self.size,
            data,
        };
        match &self.data {
            BlockData::Content(_) | BlockData::Styles(_) => vec![self.clone()],
            BlockData::Both(content, styles) => vec![
                block(BlockData::Content(content.clone())),
                block(BlockData::Styles(styles.clone())),
            ],
        }
    }

    #[must_use]
    pub const fn size(&self) -> BlockSize {
        self.size
    }

    /// Its cells and those that its formulas fill, as [`Self::from_bytes`] counts them.
    pub(crate) fn counted_cells(&self) -> usize {
        let (BlockData::Content(content) | BlockData::Both(content, _)) = &self.data else {
            return usize_from_u32(self.size.rows.get() * self.size.columns.get());
        };
        let filled = content.filled.values().map(|own| own.kinds.len());
        content.kinds.len() + filled.sum::<usize>()
    }

    /// The memory that the cells take.
    #[must_use]
    pub fn byte_length(&self) -> usize {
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

    /// Writes each formula as `respell` gives it, which returns `None` for one that
    /// stays as it is. Each belongs to one cell, so it changes in place.
    pub(crate) fn respell_formulas(&mut self, respell: &RespellAt<'_>) -> Result<(), BlockError> {
        let rows = 0..self.size.rows.get();
        let columns = 0..self.size.columns.get();
        let places =
            columns.flat_map(move |column| rows.clone().map(move |row| CellOffset { row, column }));
        let (BlockData::Content(content) | BlockData::Both(content, _)) = &mut self.data else {
            return Ok(());
        };
        let Content {
            kinds,
            payloads,
            texts,
            formulas,
            filled: _,
        } = content;

        let mut has_changed = false;
        for (at, (kind, payload)) in places.zip(kinds.iter().zip(payloads)) {
            if *kind != BlockKind::Loaded(CellKind::Formula) {
                continue;
            }
            let held = usize::try_from(*payload).ok();
            let Some(formula) = held.and_then(|index| formulas.get_mut(index)) else {
                continue;
            };
            let Some(after) = texts.get(formula.text).and_then(|held| respell(at, held)) else {
                continue;
            };

            formula.text = texts.push(&after).ok_or(BlockError::TooLarge)?;
            has_changed = true;
        }

        if has_changed {
            let all: Vec<usize> = (0..content.kinds.len()).collect();
            // The earlier texts stay behind: a block has none that nobody names.
            *content = content.selected(&all, &mut |_, text| text.to_owned())?;
        }
        Ok(())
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
            kind: self.content.kinds[position],
            payload: self.content.payloads[position],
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
                let small = u32::try_from(payload);
                f64::from(fits(
                    small,
                    "a block keeps only 0, 1 and the slots of errors here",
                ))
            }
            BlockKind::Loaded(CellKind::Empty | CellKind::String | CellKind::Formula)
            | BlockKind::NotLoaded => 0.0,
        })
    }

    /// For each cell, as [`Self::kinds`]: a typed text, and an empty one for the
    /// others.
    pub fn texts(self) -> impl Iterator<Item = &'a str> + 'a {
        self.stored().map(move |stored| {
            if stored.kind != BlockKind::Loaded(CellKind::String) {
                return "";
            }

            let index = u32::try_from(stored.payload).ok();
            index
                .and_then(|place| self.content.texts.get(place))
                .expect("a block keeps only cells whose text it has")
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

                let BlockCell::Formula(formula) = self.content.kept(stored) else {
                    return None;
                };
                Some((position, formula))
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
        Some(self.styles[position_in(self.size, at)?])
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
    index: u32,
}

impl<'a> BlockFormula<'a> {
    #[must_use]
    pub fn text(&self) -> &'a str {
        let text = self.content.texts.get(self.formula.text);
        text.expect("a block keeps only formulas whose text it has")
    }

    /// The cells that were selected when it was entered with Ctrl+Shift+Enter.
    #[must_use]
    pub const fn array_area(&self) -> Option<BlockSize> {
        self.formula.array_area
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

    /// The saved results of all cells that it fills, its own first, down one column after
    /// the other. `None` when it fills only its own, or when the others weren't saved.
    #[must_use]
    pub fn filled_results(&self) -> Option<impl Iterator<Item = BlockCell<'a>> + 'a> {
        let content = self.content;
        let filled = content.filled.get(&self.index)?;
        Some(filled.iter().map(move |result| content.kept(result)))
    }
}

#[cfg(test)]
mod tests;
