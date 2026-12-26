use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::Axis;

use crate::column_id::ColumnId;
use crate::filter::FilterCondition;
use crate::record::{by_id, record};

record! {
    /// The buttons in the header row of a table. Which rows it hides is in the
    /// settings of the sheet.
    TableFilter {
        columns: TableFilterColumns = "columns",
    }
}

by_id! {
    /// Only columns with a condition or without a button. One that the table
    /// doesn't have is without effect.
    TableFilterColumns of TableFilterColumn, by column_id: ColumnId,
    up to usize_from_u32(Axis::Column.length()),
    changed by TableFilterColumnChange in TableFilterPatch
}

record! {
    TableFilterColumn {
        column_id: ColumnId = "columnId",
        condition: Option<FilterCondition> = "condition",
        hides_button: bool = "hidesButton",
    }
}

impl TableFilter {
    /// The buttons stay, also the hidden ones.
    pub(super) fn without_conditions_on(&self, column_ids: &[ColumnId]) -> Self {
        let columns = self.columns.as_slice().iter().filter_map(|column| {
            if !column_ids.contains(&column.column_id) {
                return Some(column.clone());
            }

            column.hides_button.then(|| TableFilterColumn {
                condition: None,
                ..column.clone()
            })
        });

        Self {
            columns: TableFilterColumns(columns.collect()),
        }
    }
}
