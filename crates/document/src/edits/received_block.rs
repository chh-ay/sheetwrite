use sheetwrite_base::number_conversion::usize_from_u32;

use super::cell_input::CellInput;
use crate::cell_block::bytes::ReadError;
use crate::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset, UnknownStyle};
use crate::problem::{Problem, ProblemCode, Problems};

/// A block that came from outside, for an edit. Its styles are places in the list of that
/// edit, and mean nothing to a workbook.
#[derive(Clone, Debug)]
pub struct ReceivedBlock(CellBlock);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockRefusal {
    Unreadable(ReadError),
    Cell {
        at: CellOffset,
        /// What is wrong, as the rest of a sentence that starts with the cell.
        reason: String,
    },
}

impl ReceivedBlock {
    /// # Errors
    ///
    /// Why the bytes are no block, or which cell holds what nobody can write to one.
    pub fn read(bytes: &[u8], cells_max: u32) -> Result<Self, BlockRefusal> {
        let block = CellBlock::from_bytes(bytes, cells_max).map_err(BlockRefusal::Unreadable)?;
        match fault_in(&block) {
            None => Ok(Self(block)),
            Some((at, reason)) => Err(BlockRefusal::Cell { at, reason }),
        }
    }

    #[must_use]
    pub const fn size(&self) -> BlockSize {
        self.0.size()
    }

    /// The content, and the styles as places in the list of the edit. `None` for a block
    /// without content.
    pub(crate) fn into_parts(self) -> Option<(CellBlock, Option<CellBlock>)> {
        let Self(block) = self;
        block.content().is_some().then(|| block.split_off_styles())
    }

    /// The block for a workbook that has the number `styles[n]` for the style `n` of the
    /// edit.
    ///
    /// # Errors
    ///
    /// The first cell with a style that the edit doesn't have.
    pub fn into_block(self, styles: &[u32]) -> Result<CellBlock, BlockRefusal> {
        let Self(mut block) = self;
        block
            .renumber_styles(styles)
            .map_err(|UnknownStyle { at, style }| BlockRefusal::Cell {
                at,
                reason: format!(
                    "has the style {style}, and the edit has {} styles",
                    styles.len()
                ),
            })?;

        Ok(block)
    }
}

/// Reads the blocks that come beside a list of edits.
///
/// # Errors
///
/// One problem for each block that can't be read.
pub fn blocks_from_bytes(
    blocks: impl IntoIterator<Item = Vec<u8>>,
) -> Result<Vec<ReceivedBlock>, Problems> {
    let mut received = Vec::new();
    let mut problems = Vec::new();
    for (place, bytes) in blocks.into_iter().enumerate() {
        match ReceivedBlock::read(&bytes, BlockSize::CELLS_MAX) {
            Ok(block) => received.push(block),
            Err(refusal) => problems.push(unreadable_block(place, &refusal)),
        }
    }

    if problems.is_empty() {
        Ok(received)
    } else {
        Err(problems)
    }
}

fn unreadable_block(place: usize, refusal: &BlockRefusal) -> Problem {
    let of_cell = |at: &CellOffset, reason: &str| {
        let (row, column) = (at.row + 1, at.column + 1);
        format!("In the block {place}, the cell in row {row} and column {column} {reason}.")
    };
    let message = match refusal {
        BlockRefusal::Unreadable(ReadError::OtherFormat) => {
            format!("The block {place} isn't a packed block of cells.")
        }
        BlockRefusal::Unreadable(ReadError::OtherVersion(version)) => {
            format!("The block {place} has version {version}, which can't be read here.")
        }
        BlockRefusal::Unreadable(ReadError::Damaged) => format!("The block {place} is damaged."),
        BlockRefusal::Unreadable(ReadError::TooLarge) => {
            format!("The block {place} is too large for the memory that is left.")
        }
        BlockRefusal::Unreadable(ReadError::InvalidCell(at)) => {
            of_cell(at, "holds what no cell can hold")
        }
        BlockRefusal::Cell { at, reason } => of_cell(at, reason),
    };

    Problem::new(ProblemCode::InvalidEdit, message)
}

/// The blocks that came with a text, which has to name each of them once.
pub(crate) struct ReceivedBlocks(Vec<Option<ReceivedBlock>>);

impl ReceivedBlocks {
    pub(crate) fn new(blocks: Vec<ReceivedBlock>) -> Self {
        Self(blocks.into_iter().map(Some).collect())
    }

    /// An error is the rest of a sentence that starts with the field that names the block.
    pub(crate) fn take(&mut self, place: u32) -> Result<ReceivedBlock, String> {
        let count = self.0.len();
        let named = self
            .0
            .get_mut(usize_from_u32(place))
            .ok_or_else(|| format!("names the block {place}, and {count} came with the text"))?;
        named
            .take()
            .ok_or_else(|| format!("names the block {place} a second time"))
    }

    pub(crate) fn first_unnamed(&self) -> Option<usize> {
        self.0.iter().position(Option::is_some)
    }
}

/// The first cell whose content has no written form. A saved result or a held spill
/// belongs to the workbook that calculated it.
fn fault_in(block: &CellBlock) -> Option<(CellOffset, String)> {
    let content = block.content()?;
    let faults = content.columns().flatten().map(|cell| {
        if let BlockCell::Formula(formula) = cell {
            if formula.saved().is_some() || formula.held_spill().is_some() {
                return Some("has the state of a calculated formula".to_owned());
            }
        }

        CellInput::from_block(cell).map_or_else(
            || Some("was never loaded, so nobody knows what it holds".to_owned()),
            |input| input.fault(),
        )
    });

    faults
        .enumerate()
        .find_map(|(position, fault)| Some((block.size().offset_of(position), fault?)))
}

#[cfg(test)]
mod tests;
