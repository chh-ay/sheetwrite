use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::Axis;

use crate::column_id::ColumnId;
use crate::filter::FilterCondition;
use crate::record::{record, ById, Keyed};

record! {
    /// The buttons in the header row of a table. Which rows it hides is in the
    /// settings of the sheet.
    #[derive(Default)]
    TableFilter {
        columns: TableFilterColumns = "columns",
    }
}

/// Only columns with a condition or without a button. One that the table
/// doesn't have is without effect.
pub type TableFilterColumns = ById<TableFilterColumn>;

impl Keyed for TableFilterColumn {
    type Key = ColumnId;

    const COUNT_MAX: usize = usize_from_u32(Axis::Column.length());

    fn key(&self) -> &ColumnId {
        &self.column_id
    }
}

record! {
    TableFilterColumn {
        column_id: ColumnId = "columnId",
        condition: Option<FilterCondition> = "condition",
        hides_button: bool = "hidesButton",
    }
}

impl TableFilter {
    pub(crate) fn hides_rows(&self) -> bool {
        let mut columns = self.columns.as_slice().iter();
        columns.any(|column| column.condition.is_some())
    }
    /// The buttons stay, also the hidden ones.
    pub(super) fn without_conditions_on(&self, column_ids: &[ColumnId]) -> Self {
        let columns = self.columns.with_each(|column| {
            if !column_ids.contains(&column.column_id) {
                return Some(column.clone());
            }

            column.hides_button.then(|| TableFilterColumn {
                condition: None,
                ..column.clone()
            })
        });

        Self { columns }
    }
}
