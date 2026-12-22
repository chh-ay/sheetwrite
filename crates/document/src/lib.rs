//! What a workbook contains, and the changes made to it. Formulas are text
//! here: the engine parses them, rewrites them and applies the changes.

mod areas;
mod cell_block;
mod change;
mod column_id;
mod data_model;
mod document;
mod link;
mod merge;
mod moved_cells;
mod note;
mod number_format_code;
mod protected_range;
mod record;
mod saved_query;
mod sheet_object;
mod sheet_object_id;

pub use areas::Areas;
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
pub use column_id::{ColumnId, ColumnName};
pub use data_model::{
    CalculatedColumn, DateTable, DaxFormula, ExcelTableId, Hierarchy, HierarchyLevels, Measure,
    ModelColumn, ModelName, Relationship, StoredColumn, StoredColumnType, StoredColumns,
    StoredRowCount, StoredTable,
};
pub use document::Document;
pub use document::MovePlan;
pub use document::ObjectChanges;
pub use document::ObjectRefusal;
pub use document::SheetObjectKey;
pub use link::Link;
pub use link::LinkLabel;
pub use link::LinkTarget;
pub use link::WebAddress;
pub use merge::Merge;
pub use merge::MergeArea;
pub use moved_cells::AfterMove;
pub use moved_cells::MovedCells;
pub use note::Note;
pub use note::NoteText;
pub use number_format_code::NumberFormatCode;
pub use protected_range::ProtectedRange;
pub use record::from_json;
pub use record::to_json;
pub use record::FiniteNumber;
pub use record::Input;
pub use record::Record;
pub use record::RecordError;
pub use saved_query::{
    Chosen, CsvSource, Delimiter, HostSource, JsonSource, NewQueryColumn, PublicLocator,
    QueryAggregate, QueryAggregates, QueryColumn, QueryColumnIds, QueryColumnType, QueryColumns,
    QueryComparison, QueryCondition, QueryConditions, QueryGrouping, QueryJoin, QueryJoinKey,
    QueryJoinKeys, QueryJoinKind, QueryName, QueryOperator, QueryOutput, QueryRename, QueryRenames,
    QuerySource, QueryStartCell, QueryStep, QuerySteps, QuerySummary, QueryTableName,
    QueryTextSearch, QueryTypeChange, QueryUnpivot, QueryValue, RecordPath, SavedQuery, SourceId,
};
pub use sheet_object::SheetObject;
pub use sheet_object::SheetObjectType;
pub use sheet_object_id::SheetObjectId;
