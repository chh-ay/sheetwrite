//! What Excel's data model holds besides the tables of the sheets.

mod calculated_column;
mod date_table;
mod hierarchy;
mod measure;
mod relationship;
mod stored_table;

pub use calculated_column::CalculatedColumn;
pub use date_table::DateTable;
pub use hierarchy::Hierarchy;
pub use hierarchy::HierarchyLevels;
pub use measure::Measure;
pub use relationship::Relationship;
pub use stored_table::ExcelTableId;
pub use stored_table::StoredColumn;
pub use stored_table::StoredColumnType;
pub use stored_table::StoredColumns;
pub use stored_table::StoredRowCount;
pub use stored_table::StoredTable;

use crate::address::column_id::is_a_name;
use crate::address::column_id::ColumnId;
use crate::cells::formula::Formula;
use crate::document::ids::ObjectId;
use crate::record::text_length::is_within;
use crate::record::{checked_text, record};

checked_text! {
    /// A formula names it in brackets, `[Total]`, so it can't hold one.
    ModelName: |name: &str| {
        is_a_name(name) && !name.trim().is_empty() && !name.contains(['[', ']'])
    }
}

checked_text! {
    /// With its leading `=`. The engine parses it.
    DaxFormula: |formula: &str| {
        formula.starts_with('=') && is_within(formula, Formula::UNITS_MAX)
    }
}

record! {
    /// A column of a table on a sheet, or of a stored table.
    #[derive(PartialOrd, Ord)]
    ModelColumn {
        table_id: ObjectId = "tableId",
        column_id: ColumnId = "columnId",
    }
}

#[cfg(test)]
mod tests;
