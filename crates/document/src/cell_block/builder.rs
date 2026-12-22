use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{CellError, CellKind};

use super::{
    position_in, BlockKind, BlockParts, BlockSize, CellBlock, CellOffset, Content, FormulaCell,
    Shape, Stored,
};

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
    /// Such as an infinite number, or a text of another builder.
    InvalidContent,
}

/// Cells that are not set stay blank, with style 0.
#[derive(Debug)]
pub struct CellBlockBuilder {
    size: BlockSize,
    parts: BlockParts,
    content: Content,
    styles: Vec<u32>,
}

impl CellBlockBuilder {
    pub fn new(size: BlockSize, parts: BlockParts) -> Result<Self, BlockError> {
        let cell_count = usize_from_u32(size.cell_count().ok_or(BlockError::TooLarge)?);
        let mut content = Content::default();
        let mut styles = Vec::new();

        if parts.has_content() {
            fill(&mut content.kinds, cell_count, BlockKind::BLANK)?;
            fill(&mut content.payloads, cell_count, 0)?;
        }
        if parts.has_styles() {
            fill(&mut styles, cell_count, 0)?;
        }

        Ok(Self {
            size,
            parts,
            content,
            styles,
        })
    }

    pub fn add_text(&mut self, text: &str) -> Result<TextId, BlockError> {
        self.content
            .texts
            .push(text)
            .map(TextId)
            .ok_or(BlockError::TooLarge)
    }

    pub fn add_formula(&mut self, formula: NewFormula) -> Result<FormulaId, BlockError> {
        let saved = formula.saved.map(CellSource::stored);
        let is_valid = self.content.texts.contains(u64::from(formula.text.0))
            && saved.is_none_or(|value| self.content.is_valid_value(value));
        if !is_valid {
            return Err(BlockError::InvalidContent);
        }

        let index = u32::try_from(self.content.formulas.len())
            .ok()
            .ok_or(BlockError::TooLarge)?;
        self.content.formulas.push(FormulaCell {
            text: formula.text.0,
            held_spill: formula.held_spill,
            saved,
        });

        Ok(FormulaId(index))
    }

    pub fn set_content(&mut self, at: CellOffset, source: CellSource) -> Result<(), BlockError> {
        let position = position_in(self.size, at).ok_or(BlockError::OutsideBlock)?;
        let stored = source.stored();
        if !self.content.is_valid(stored) {
            return Err(BlockError::InvalidContent);
        }

        let Content {
            kinds, payloads, ..
        } = &mut self.content;
        let (Some(kind), Some(payload)) = (kinds.get_mut(position), payloads.get_mut(position))
        else {
            return Err(BlockError::PartNotHeld);
        };
        *kind = stored.kind;
        *payload = stored.payload;

        Ok(())
    }

    pub fn set_style(&mut self, at: CellOffset, style: u32) -> Result<(), BlockError> {
        let position = position_in(self.size, at).ok_or(BlockError::OutsideBlock)?;
        *self
            .styles
            .get_mut(position)
            .ok_or(BlockError::PartNotHeld)? = style;

        Ok(())
    }

    #[must_use]
    pub fn finish(self) -> CellBlock {
        CellBlock {
            shape: Some(Shape {
                size: self.size,
                parts: self.parts,
            }),
            content: self.content,
            styles: self.styles,
        }
    }
}

fn fill<T: Copy>(cells: &mut Vec<T>, cell_count: usize, value: T) -> Result<(), BlockError> {
    cells
        .try_reserve_exact(cell_count)
        .ok()
        .ok_or(BlockError::TooLarge)?;
    cells.resize(cell_count, value);

    Ok(())
}
