use crate::column_id::{is_a_name, ColumnId, ColumnName};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, checked_text, choice, record, whole_number};
use crate::repeats::first_repeat;
use crate::style::FormatCode;
use crate::tabs::Tabs;

const COLUMN_COUNT_MAX: usize = 16_384;

checked_text! {
    /// Which table of the kept Excel part holds the rows.
    ExcelTableId: is_a_name
}

choice! {
    StoredColumnType {
        Text = "text",
        WholeNumber = "wholeNumber",
        Decimal = "decimal",
        Currency = "currency",
        Date = "date",
        Logical = "logical",
    }
}

record! {
    StoredColumn {
        id: ColumnId = "id",
        name: ColumnName = "name",
        column_type: StoredColumnType = "type",
        /// `None` is Excel's General.
        number_format: Option<FormatCode> = "numberFormat",
    }
}

whole_number! {
    /// As many as the engine can number with an `i32`.
    StoredRowCount(u32), 0..=0x7FFF_FFFF
}

checked_list! {
    StoredColumns of StoredColumn, up to COLUMN_COUNT_MAX, if |columns: &[StoredColumn]| {
        first_repeat(columns.len(), &|one, other| {
            columns[one].id.cmp(&columns[other].id)
        })
        .is_none()
    }
}

record! {
    /// A table that only Excel's data model holds, because its query loads to
    /// no sheet. Nothing here edits its rows: they stay in the kept part of the
    /// Excel file.
    StoredTable changed by field {
        id: ObjectId = "id",
        name: ColumnName = "name",
        row_count: StoredRowCount = "rowCount",
        columns: StoredColumns = "columns",
        excel_table_id: ExcelTableId = "excelTableId",
    }
}

impl FollowsCells for StoredTable {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
