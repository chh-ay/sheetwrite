use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Axis;

use crate::address::column_id::ColumnId;
use crate::record::sorted_positions::are_different;
use crate::record::{checked_list, record};
use crate::table::filter_condition::FilterCondition;

record! {
    /// The buttons in the header row of a table. Which rows it hides is in the
    /// settings of the sheet.
    TableFilter {
        columns: TableFilterColumns = "columns",
    }
}

checked_list! {
    /// Only columns with a condition or without a button. One that the table
    /// doesn't have is without effect.
    #[derive(Default)]
    TableFilterColumns of TableFilterColumn, up to usize_from_u32(Axis::Column.length()), if have_own_ids
}

record! {
    TableFilterColumn {
        column_id: ColumnId = "columnId",
        condition: Option<FilterCondition> = "condition",
        hides_button: bool = "hidesButton",
    }
}

fn have_own_ids(columns: &[TableFilterColumn]) -> bool {
    let id_of = |position: usize| columns.get(position).map(|column| &column.column_id);

    are_different(columns.len(), &|one, other| id_of(one).cmp(&id_of(other)))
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
