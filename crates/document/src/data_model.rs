//! What Excel's data model holds besides the tables of the sheets.

mod calculated_column;
mod date_table;
mod hierarchy;
mod measure;
mod relationship;
mod stored_table;

pub use calculated_column::CalculatedColumn;
pub use date_table::DateTable;
pub use hierarchy::{Hierarchy, HierarchyLevels};
pub use measure::Measure;
pub use relationship::Relationship;
pub use stored_table::{
    ExcelTableId, StoredColumn, StoredColumnType, StoredColumns, StoredRowCount, StoredTable,
};

use crate::column_id::{is_a_name, ColumnId};
use crate::object::id::ObjectId;
use crate::record::{checked_text, record};
use crate::text_rules::is_within;

const FORMULA_UNITS_MAX: usize = 8_192;

checked_text! {
    /// A formula names it in brackets, `[Total]`, so it can't hold one.
    ModelName: |name: &str| {
        is_a_name(name) && !name.trim().is_empty() && !name.contains(['[', ']'])
    }
}

checked_text! {
    /// With its leading `=`. The engine parses it.
    DaxFormula: |formula: &str| {
        formula.starts_with('=') && is_within(formula, FORMULA_UNITS_MAX)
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
