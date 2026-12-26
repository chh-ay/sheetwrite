use sheetwrite_base::number_conversion::usize_from_u32;

use super::cell_input::CellInput;
use crate::cell_block::bytes::ReadError;
use crate::cell_block::{BlockCell, BlockSize, CellBlock};
use crate::problem::{Problem, ProblemCode, Problems};

/// The content of cells that came from outside, for an edit. Each could have been written
/// by a person.
#[derive(Clone, Debug)]
pub struct ReceivedBlock(CellBlock);

impl ReceivedBlock {
    /// An error is the rest of a sentence that starts with the block.
    pub(super) fn read(bytes: &[u8]) -> Result<Self, String> {
        let block = CellBlock::from_bytes(bytes, BlockSize::CELLS_MAX).map_err(unreadable)?;
        if block.styles().is_some() {
            return Err("has styles, and an edit takes only content".to_owned());
        }

        match fault_in(&block) {
            None => Ok(Self(block)),
            Some(fault) => Err(fault),
        }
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
        match ReceivedBlock::read(&bytes) {
            Ok(block) => received.push(block),
            Err(reason) => {
                let message = format!("The block {place} {reason}.");
                problems.push(Problem::new(ProblemCode::InvalidEdit, message));
            }
        }
    }

    if problems.is_empty() {
        Ok(received)
    } else {
        Err(problems)
    }
}

fn unreadable(error: ReadError) -> String {
    match error {
        ReadError::OtherFormat => "isn't a packed block of cells".to_owned(),
        ReadError::OtherVersion(version) => {
            format!("has version {version}, which can't be read here")
        }
        ReadError::Damaged => "is damaged, or holds a number that no cell can hold".to_owned(),
        ReadError::TooLarge => "is too large for the memory that is left".to_owned(),
    }
}

/// The blocks that came with a text, which has to name each of them once.
pub(super) struct ReceivedBlocks(Vec<Option<ReceivedBlock>>);

impl ReceivedBlocks {
    pub(super) fn new(blocks: Vec<ReceivedBlock>) -> Self {
        Self(blocks.into_iter().map(Some).collect())
    }

    /// An error is the rest of a sentence that starts with the field that names the block.
    pub(super) fn take(&mut self, place: u32) -> Result<CellBlock, String> {
        let count = self.0.len();
        let named = self
            .0
            .get_mut(usize_from_u32(place))
            .ok_or_else(|| format!("names the block {place}, and {count} came with the text"))?;
        let ReceivedBlock(block) = named
            .take()
            .ok_or_else(|| format!("names the block {place} a second time"))?;
        Ok(block)
    }

    pub(super) fn first_unnamed(&self) -> Option<usize> {
        self.0.iter().position(Option::is_some)
    }
}

/// What is wrong with the first cell that nobody could write. A saved result or a held
/// spill belongs to the workbook that calculated it.
fn fault_in(block: &CellBlock) -> Option<String> {
    let mut cells = block.content()?.columns().flatten().enumerate();
    let (position, fault) = cells.find_map(|(position, cell)| Some((position, fault_of(cell)?)))?;

    let row_count = usize_from_u32(block.size().rows.get());
    let (row, column) = (position % row_count + 1, position / row_count + 1);
    Some(format!(
        "can't be written: its cell in row {row} and column {column} {fault}"
    ))
}

fn fault_of(cell: BlockCell<'_>) -> Option<String> {
    if let BlockCell::Formula(formula) = cell {
        if formula.saved().is_some() || formula.held_spill().is_some() {
            return Some("has the state of a calculated formula".to_owned());
        }
    }

    CellInput::from_block(cell).map_or_else(
        || Some("was never loaded, so nobody knows what it holds".to_owned()),
        |input| input.fault(),
    )
}

#[cfg(test)]
mod tests;
