use sheetwrite_base::number_conversion::usize_from_u32;

use super::cell_input::CellInput;
use super::plan::CELLS_MAX;
use crate::cell_block::bytes::ReadError;
use crate::cell_block::{BlockCell, CellBlock};
use crate::problem::{Problem, ProblemCode, Problems};

/// The content of cells that came from outside, for an edit. Each could have been written
/// by a person.
#[derive(Clone, Debug)]
pub struct ReceivedBlock(CellBlock);

impl ReceivedBlock {
    /// An error is the rest of a sentence that starts with the block.
    fn read(bytes: &[u8], cells_max: u32) -> Result<Self, (ProblemCode, String)> {
        let block = CellBlock::from_bytes(bytes, cells_max).map_err(unreadable)?;
        let fault = if block.styles().is_some() {
            Some("has styles, and an edit takes only content".to_owned())
        } else {
            fault_in(&block).or_else(|| array_in(&block))
        };

        match fault {
            None => Ok(Self(block)),
            Some(reason) => Err((ProblemCode::InvalidEdit, reason)),
        }
    }

    const fn cell_count(&self) -> u32 {
        let count = self.0.size().cell_count();
        count.expect("a block was read only if its cells can be counted")
    }
}

/// Reads the blocks that come beside a list of edits. Together they hold no more cells than
/// the list may write, because a few bytes can describe a huge blank block.
///
/// # Errors
///
/// One problem for each block that can't be read.
pub fn blocks_from_bytes(
    blocks: impl IntoIterator<Item = Vec<u8>>,
) -> Result<Vec<ReceivedBlock>, Problems> {
    blocks_within(CELLS_MAX, blocks)
}

fn blocks_within(
    mut cells_left: u32,
    blocks: impl IntoIterator<Item = Vec<u8>>,
) -> Result<Vec<ReceivedBlock>, Problems> {
    let mut received = Vec::new();
    let mut problems = Vec::new();
    for (place, bytes) in blocks.into_iter().enumerate() {
        match ReceivedBlock::read(&bytes, cells_left) {
            Ok(block) => {
                cells_left -= block.cell_count();
                received.push(block);
            }
            Err((code, reason)) => {
                let message = format!("The block {place} {reason}.");
                problems.push(Problem::new(code, message));
            }
        }
    }

    if problems.is_empty() {
        Ok(received)
    } else {
        Err(problems)
    }
}

/// The reason is the rest of a sentence that starts with the block.
pub(crate) fn unreadable(error: ReadError) -> (ProblemCode, String) {
    let reason = match error {
        ReadError::OtherFormat => "isn't a packed block of cells".to_owned(),
        ReadError::OtherVersion(version) => {
            format!("has version {version}, which can't be read here")
        }
        ReadError::Damaged => {
            "is damaged, or holds a number that no cell can hold, or a formula without a cell of \
             its own"
                .to_owned()
        }
        ReadError::TooLarge => {
            let reason = format!(
                "is too large: all blocks of a call together have room for {CELLS_MAX} cells, or \
                 fewer when memory is short"
            );
            return (ProblemCode::TooManyCells, reason);
        }
    };
    (ProblemCode::InvalidEdit, reason)
}

/// The blocks that came with a text, which has to name each of them once.
pub(crate) struct NamedBlocks<T>(Vec<Option<T>>);

pub(super) type ReceivedBlocks = NamedBlocks<ReceivedBlock>;

impl From<ReceivedBlock> for CellBlock {
    fn from(ReceivedBlock(block): ReceivedBlock) -> Self {
        block
    }
}

impl<T> NamedBlocks<T> {
    pub(crate) fn new(blocks: Vec<T>) -> Self {
        Self(blocks.into_iter().map(Some).collect())
    }

    /// An error is the rest of a sentence that starts with the field that names the block.
    pub(crate) fn take(&mut self, place: u32) -> Result<T, String> {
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

/// What is wrong with the first cell that nobody could write. A saved result or a held spill
/// belongs to the workbook that calculated it.
pub(crate) fn fault_in(block: &CellBlock) -> Option<String> {
    let mut cells = block.content()?.columns().flatten().enumerate();
    let (position, fault) = cells.find_map(|(position, cell)| Some((position, fault_of(cell)?)))?;
    Some(fault_at(block, position, &fault))
}

fn array_in(block: &CellBlock) -> Option<String> {
    let mut formulas = block.content()?.formulas();
    let (position, _) = formulas.find(|(_, formula)| formula.array_area().is_some())?;
    let fault = "was entered with Ctrl+Shift+Enter, which no edit can do yet";
    Some(fault_at(block, usize_from_u32(position), fault))
}

fn fault_at(block: &CellBlock, position: usize, fault: &str) -> String {
    let row_count = usize_from_u32(block.size().rows.get());
    let (row, column) = (position % row_count + 1, position / row_count + 1);
    format!("can't be written: its cell in row {row} and column {column} {fault}")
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
