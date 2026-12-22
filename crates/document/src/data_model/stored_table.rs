use std::collections::BTreeSet;

use crate::column_id::{is_a_name, ColumnId, ColumnName};
use crate::moved_cells::FollowsCells;
use crate::number_format_code::NumberFormatCode;
use crate::object::id::ObjectId;
use crate::record::{checked_list, checked_text, choice, record, Input, Record};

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
        number_format: Option<NumberFormatCode> = "numberFormat",
    }
}

/// As many as the engine can number with an `i32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredRowCount(u32);

impl StoredRowCount {
    #[must_use]
    pub fn new(count: u32) -> Option<Self> {
        i32::try_from(count).is_ok().then_some(Self(count))
    }

    #[must_use]
    pub const fn count(self) -> u32 {
        self.0
    }
}

impl Record for StoredRowCount {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let count = u32::read(input);
        input.checked(Self::new(count), || Self(0))
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }
}

checked_list! {
    StoredColumns of StoredColumn, up to COLUMN_COUNT_MAX, if |columns: &[StoredColumn]| {
        let different: BTreeSet<_> = columns.iter().map(|column| &column.id).collect();

        different.len() == columns.len()
    }
}

record! {
    /// A table that only Excel's data model holds, because its query loads to
    /// no sheet. Nothing here edits its rows: they stay in the kept part of the
    /// Excel file.
    StoredTable {
        id: ObjectId = "id",
        name: ColumnName = "name",
        row_count: StoredRowCount = "rowCount",
        columns: StoredColumns = "columns",
        excel_table_id: ExcelTableId = "excelTableId",
    }
}

impl FollowsCells for StoredTable {}
