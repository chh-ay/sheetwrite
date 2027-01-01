use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{CellError, CellKind};
use std::num::TryFromIntError;

use super::texts::Texts;
use super::{
    position_in, BlockData, BlockKind, BlockSize, CellBlock, CellOffset, Content, FormulaCell,
    Stored,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockParts {
    Content,
    Styles,
    ContentAndStyles,
}

impl BlockParts {
    pub(crate) const fn has_content(self) -> bool {
        matches!(self, Self::Content | Self::ContentAndStyles)
    }

    pub(crate) const fn has_styles(self) -> bool {
        matches!(self, Self::Styles | Self::ContentAndStyles)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormulaId(u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellSource {
    Blank,
    Number(f64),
    Text(TextId),
    Bool(bool),
    Error(CellError),
    Formula(FormulaId),
    NotLoaded,
}

impl CellSource {
    fn stored(self) -> Stored {
        let (kind, payload) = match self {
            Self::Blank => (CellKind::Empty, 0),
            Self::Number(number) => (CellKind::Number, number.to_bits()),
            Self::Text(TextId(index)) => (CellKind::String, u64::from(index)),
            Self::Bool(is_true) => (CellKind::Bool, u64::from(is_true)),
            Self::Error(error) => (CellKind::Error, u64::from(u32_from_usize(error.slot()))),
            Self::Formula(FormulaId(index)) => (CellKind::Formula, u64::from(index)),
            Self::NotLoaded => {
                return Stored {
                    kind: BlockKind::NotLoaded,
                    payload: 0,
                }
            }
        };

        Stored {
            kind: BlockKind::Loaded(kind),
            payload,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NewFormula {
    pub text: TextId,
    pub held_spill: Option<BlockSize>,
    pub saved: Option<CellSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockError {
    TooLarge,
    OutsideBlock,
    PartNotHeld,
    /// Such as an infinite number, or a text this builder doesn't have.
    InvalidContent,
}

/// A count of rows, cells or bytes that a block can't have.
impl From<TryFromIntError> for BlockError {
    fn from(_: TryFromIntError) -> Self {
        Self::TooLarge
    }
}

/// Cells that are not set stay blank, with style 0.
#[derive(Debug)]
pub struct CellBlockBuilder {
    block: CellBlock,
}

impl CellBlockBuilder {
    pub fn new(size: BlockSize, parts: BlockParts) -> Result<Self, BlockError> {
        let cell_count = usize_from_u32(size.cell_count().ok_or(BlockError::TooLarge)?);
        let data = match parts {
            BlockParts::Content => BlockData::Content(blank_content(cell_count)?),
            BlockParts::Styles => BlockData::Styles(filled(cell_count, 0)?),
            BlockParts::ContentAndStyles => {
                BlockData::Both(blank_content(cell_count)?, filled(cell_count, 0)?)
            }
        };

        Ok(Self {
            block: CellBlock { size, data },
        })
    }

    const fn content(&mut self) -> Result<&mut Content, BlockError> {
        match &mut self.block.data {
            BlockData::Content(content) | BlockData::Both(content, _) => Ok(content),
            BlockData::Styles(_) => Err(BlockError::PartNotHeld),
        }
    }

    fn styles(&mut self) -> Result<&mut [u32], BlockError> {
        match &mut self.block.data {
            BlockData::Styles(styles) | BlockData::Both(_, styles) => Ok(styles),
            BlockData::Content(_) => Err(BlockError::PartNotHeld),
        }
    }

    pub fn add_text(&mut self, text: &str) -> Result<TextId, BlockError> {
        self.content()?
            .texts
            .push(text)
            .map(TextId)
            .ok_or(BlockError::TooLarge)
    }

    pub fn add_formula(&mut self, new: NewFormula) -> Result<FormulaId, BlockError> {
        let content = self.content()?;
        let formula = FormulaCell {
            text: new.text.0,
            held_spill: new.held_spill,
            saved: new.saved.map(CellSource::stored),
        };

        if !content.is_valid_formula(&formula) {
            return Err(BlockError::InvalidContent);
        }

        let index = u32::try_from(content.formulas.len()).map_err(|_| BlockError::TooLarge)?;
        content.formulas.push(formula);

        Ok(FormulaId(index))
    }

    pub fn set_content(&mut self, at: CellOffset, source: CellSource) -> Result<(), BlockError> {
        let position = position_in(self.block.size, at);
        let content = self.content()?;
        let is_valid = match source {
            CellSource::Number(number) => number.is_finite(),
            CellSource::Text(TextId(index)) => usize_from_u32(index) < content.texts.ends().len(),
            CellSource::Error(error) => {
                CellError::from_stored(u64::from(u32_from_usize(error.slot()))).is_some()
            }
            CellSource::Formula(FormulaId(index)) => usize_from_u32(index) < content.formulas.len(),
            CellSource::Blank | CellSource::Bool(_) | CellSource::NotLoaded => true,
        };
        if !is_valid {
            return Err(BlockError::InvalidContent);
        }

        let stored = source.stored();

        set_entry(&mut content.kinds, position, stored.kind)?;
        set_entry(&mut content.payloads, position, stored.payload)
    }

    pub fn set_style(&mut self, at: CellOffset, style: u32) -> Result<(), BlockError> {
        let position = position_in(self.block.size, at);
        set_entry(self.styles()?, position, style)
    }

    #[must_use]
    pub fn finish(self) -> CellBlock {
        self.block
    }
}

fn set_entry<T>(entries: &mut [T], position: Option<usize>, value: T) -> Result<(), BlockError> {
    let entry = position.and_then(|index| entries.get_mut(index));
    *entry.ok_or(BlockError::OutsideBlock)? = value;

    Ok(())
}

fn blank_content(cell_count: usize) -> Result<Content, BlockError> {
    Ok(Content {
        kinds: filled(cell_count, BlockKind::BLANK)?,
        payloads: filled(cell_count, 0)?,
        texts: Texts::default(),
        formulas: Vec::new(),
    })
}

fn filled<T: Copy>(cell_count: usize, value: T) -> Result<Vec<T>, BlockError> {
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(cell_count)
        .map_err(|_| BlockError::TooLarge)?;
    entries.resize(cell_count, value);

    Ok(entries)
}
