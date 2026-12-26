//! Blocks of cells with their values and formulas, merged cells, notes and links.

pub(crate) mod block_area;
pub(crate) mod cell_block;
pub(crate) mod formula;
pub(crate) mod link;
pub(crate) mod merge;
pub(crate) mod note;
pub(crate) mod scalar_value;
pub(crate) mod sheet_cell;
pub(crate) mod spill_holder;
pub(crate) mod text_series;

pub use cell_block::builder::{
    BlockError, BlockParts, CellBlockBuilder, CellSource, FormulaId, NewFormula, TextId,
};
pub use cell_block::bytes::ReadError;
pub use cell_block::{
    BlockCell, BlockContent, BlockFormula, BlockSize, BlockStyles, CellBlock, CellOffset,
};
pub use formula::{Formula, FormulaReference, FormulaReferences, ReferenceEnd, ReferenceLines};
pub use link::{Link, LinkLabel, LinkTarget, WebAddress};
pub use merge::{Merge, MergeArea};
pub use note::{Note, NoteText};
pub use scalar_value::{CellText, ScalarValue};
pub use sheet_cell::SheetCell;
pub use spill_holder::SpillHolder;
pub use text_series::{in_letters_of, CountedText, WORD_LISTS};
