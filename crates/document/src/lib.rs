//! What a workbook contains, and the changes made to it. Formulas are text
//! here: the engine parses them, rewrites them and applies the changes.

mod cell_block;
mod change;

pub use cell_block::builder::BlockError;
pub use cell_block::builder::BlockParts;
pub use cell_block::builder::CellBlockBuilder;
pub use cell_block::builder::CellSource;
pub use cell_block::builder::FormulaId;
pub use cell_block::builder::NewFormula;
pub use cell_block::builder::TextId;
pub use cell_block::bytes::ReadError;
pub use cell_block::BlockCell;
pub use cell_block::BlockContent;
pub use cell_block::BlockFormula;
pub use cell_block::BlockSize;
pub use cell_block::BlockStyles;
pub use cell_block::CellBlock;
pub use cell_block::CellOffset;
pub use change::Change;
pub use change::ItemChange;
pub use change::NameTarget;
pub use change::RowOrder;
pub use change::ScatteredCells;
pub use change::SheetArea;
pub use change::SheetId;
pub use change::Table;
pub use change::TableColumn;
pub use change::Undo;
