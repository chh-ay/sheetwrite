mod headers;
mod series;

pub use headers::HeaderText;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos};

use crate::column_id::ColumnId;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{
    AfterMove, ColumnEdit, FollowsCells, MovedCells, TableAfter, TableCells, WithoutMissingSheets,
};
use crate::record::{checked_list, checked_text, choice, one_of, record};
use crate::short_text::ShortText;
use crate::sorted_positions::are_different;
use crate::tabs::Tabs;
use crate::text_rules::{folded, is_within};

const NAME_UNITS_MAX: usize = 255;
const COLUMN_COUNT_MAX: usize = 16_384;

checked_text! {
    /// Excel opens files with names that its own dialog refuses, such as `a b`.
    TableName: |name: &str| !name.is_empty() && is_within(name, NAME_UNITS_MAX)
}

choice! {
    TotalsFunction {
        Sum = "sum",
        Average = "average",
        /// Of cells that aren't blank.
        Count = "count",
        CountNumbers = "countNums",
        Least = "min",
        Greatest = "max",
        Deviation = "stdDev",
        Variance = "var",
        /// The formula in the cell of the totals row.
        Custom = "custom",
    }
}

one_of! {
    ColumnTotal {
        Function(TotalsFunction) = "function",
        Label(ShortText) = "label",
    }
}

record! {
    TableColumn {
        id: ColumnId = "id",
        /// The text of its header cell. Without a header row, formulas still use
        /// it.
        name: HeaderText = "name",
        /// Kept while the totals row is hidden.
        total: Option<ColumnTotal> = "total",
    }
}

checked_list! {
    /// One for each column of the table's area. No two have the same name, in any
    /// letter case.
    TableColumns of TableColumn, up to COLUMN_COUNT_MAX, if have_own_ids_and_names
}

fn have_own_ids_and_names(columns: &[TableColumn]) -> bool {
    let id_of = |position: usize| columns.get(position).map(|column| &column.id);
    let names: Vec<_> = columns
        .iter()
        .map(|column| folded(column.name.as_str()))
        .collect();

    are_different(columns.len(), &|one, other| id_of(one).cmp(&id_of(other)))
        && are_different(names.len(), &|one, other| {
            names.get(one).cmp(&names.get(other))
        })
}

record! {
    TableStyle {
        /// One of Excel's, such as `TableStyleMedium2`, or one of the workbook.
        name: Option<ShortText> = "name",
        shows_first_column: bool = "firstColumn",
        shows_last_column: bool = "lastColumn",
        shows_row_stripes: bool = "rowStripes",
        shows_column_stripes: bool = "columnStripes",
    }
}

record! {
    Table {
        id: ObjectId = "id",
        name: TableName = "name",
        /// With the header and the totals row.
        area: Area = "area",
        hides_header: bool = "hideHeader",
        has_totals: bool = "totals",
        columns: TableColumns = "columns",
        style: Option<TableStyle> = "style",
    }
}

impl Table {
    pub(crate) const fn cells(&self) -> TableCells {
        TableCells {
            area: self.area,
            has_header: !self.hides_header,
            has_totals: self.has_totals,
        }
    }

    /// Whether it has a column for each one of its area and at least one row
    /// between header and totals.
    pub(crate) fn fits_its_area(&self) -> bool {
        let column_count = self.area.lines(Axis::Column).count();

        usize_from_u32(column_count) == self.columns.as_slice().len()
            && self.cells().data_rows().is_some()
    }

    /// The position of the column whose header is in `cell`.
    pub(crate) fn header_at(&self, cell: CellPos) -> Option<usize> {
        let is_header =
            !self.hides_header && self.area.contains(cell) && cell.row == self.area.first().row;

        is_header.then(|| usize_from_u32(cell.col.index() - self.area.first().col.index()))
    }

    fn after(&self, cells: TableCells, columns: Option<TableColumns>) -> Self {
        Self {
            area: cells.area,
            has_totals: cells.has_totals,
            columns: columns.unwrap_or_else(|| self.columns.clone()),
            ..self.clone()
        }
    }

    fn columns_after(&self, edit: ColumnEdit) -> Option<TableColumns> {
        let mut columns = self.columns.as_slice().to_vec();
        match edit {
            ColumnEdit::Same => return None,
            ColumnEdit::Inserted { at, count } => {
                headers::insert_columns(&mut columns, usize_from_u32(at), count);
            }
            ColumnEdit::Removed { first, last } => {
                columns.drain(usize_from_u32(first)..=usize_from_u32(last));
            }
            ColumnEdit::Moved { first, count, to } => {
                let start = usize_from_u32(first);
                let moved: Vec<_> = columns
                    .drain(start..start + usize_from_u32(count))
                    .collect();
                let landing = usize_from_u32(to);
                columns.splice(landing..landing, moved);
            }
        }

        TableColumns::new(columns)
    }
}

impl FollowsCells for Table {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        match moved.follow_table(scope, self.cells()) {
            Err(refusal) => AfterMove::Refused(refusal),
            Ok(None) => AfterMove::Same,
            Ok(Some(TableAfter::Gone)) => AfterMove::Changed {
                on_own_sheet: None,
                on_target_sheet: None,
            },
            Ok(Some(TableAfter::OnOwnSheet { cells, columns })) => AfterMove::Changed {
                on_own_sheet: Some(self.after(cells, self.columns_after(columns))),
                on_target_sheet: None,
            },
            Ok(Some(TableAfter::OnTargetSheet(cells))) => AfterMove::Changed {
                on_own_sheet: None,
                on_target_sheet: Some(self.after(cells, None)),
            },
        }
    }
}
