use std::collections::BTreeSet;

use crate::column_id::{is_a_name, ColumnId, ColumnName};
use crate::record::{checked_list, checked_text, record, words};
use crate::sheet_object_id::{is_within, SheetObjectId};

const COLUMN_COUNT_MAX: usize = 16_384;
const NUMBER_FORMAT_UNITS_MAX: usize = 8_192;

checked_text! {
    /// Which table of the kept Excel part holds the rows.
    ExcelTableId: is_a_name
}

checked_text! {
    /// Excel's format code, such as `"$#,##0.00"`.
    NumberFormatCode: |code: &str| {
        !code.is_empty() && is_within(code, NUMBER_FORMAT_UNITS_MAX)
    }
}

words! {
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
        number_format: Option<NumberFormatCode> = "numberFormat",
    }
}

checked_list! {
    StoredColumns of StoredColumn: |columns: &[StoredColumn]| {
        let different: BTreeSet<_> = columns.iter().map(|column| &column.id).collect();

        columns.len() <= COLUMN_COUNT_MAX && different.len() == columns.len()
    }
}

record! {
    /// A table that only Excel's data model holds, because its query loads to
    /// no sheet. Nothing here edits its rows: they stay in the kept part of the
    /// Excel file.
    StoredTable {
        id: SheetObjectId = "id",
        name: ColumnName = "name",
        row_count: u32 = "rowCount",
        columns: StoredColumns = "columns",
        excel_table_id: ExcelTableId = "excelTableId",
    }
}
