mod filter;
mod headers;

pub use filter::TableFilter;
pub use filter::TableFilterColumn;
pub use filter::TableFilterColumns;
pub use headers::HeaderText;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{name_key, Area, Axis, CellPos};

use crate::column_id::ColumnId;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{
    AfterMove, ColumnEdit, FollowsCells, MovedCells, TableAfter, TableCells, WithoutMissingSheets,
};
use crate::record::{checked_list, checked_text, choice, one_of, record};
use crate::short_text::ShortText;
use crate::sort_keys::{SortKeys, TableSortKey, TableSortKeys};
use crate::sorted_positions::are_different;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

const NAME_UNITS_MAX: usize = 255;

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
    TableColumns of TableColumn, up to usize_from_u32(Axis::Column.length()), if have_own_ids_and_names
}

fn have_own_ids_and_names(columns: &[TableColumn]) -> bool {
    let id_of = |position: usize| columns.get(position).map(|column| &column.id);
    let names: Vec<_> = columns
        .iter()
        .map(|column| name_key(column.name.as_str()))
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
        filter: Option<TableFilter> = "filter",
        /// How its rows were sorted last. Nothing sorts them again by itself.
        sort_keys: Option<TableSortKeys> = "sortKeys",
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

    /// After a sort of all its rows. `None` when a key is of no column of it.
    pub(crate) fn sorted_by(&self, keys: &SortKeys) -> Option<Self> {
        let first_column = self.area.first().col.index();
        let own_keys = keys.as_slice().iter().map(|key| {
            let place = key.column.index().checked_sub(first_column)?;
            let column = self.columns.as_slice().get(usize_from_u32(place))?;
            Some(TableSortKey {
                column_id: column.id.clone(),
                by: key.by.clone(),
                is_descending: key.is_descending,
            })
        });
        let sort_keys = TableSortKeys::new(own_keys.collect::<Option<_>>()?)?;

        Some(Self {
            sort_keys: Some(sort_keys),
            ..self.clone()
        })
    }

    /// Whether it has a column for each one of its area, at least one row between
    /// header and totals, and a header under the buttons of its filter.
    pub(crate) fn fits_its_area(&self) -> bool {
        let column_count = self.area.lines(Axis::Column).count();

        usize_from_u32(column_count) == self.columns.as_slice().len()
            && self.cells().data_rows().is_some()
            && (self.filter.is_none() || !self.hides_header)
    }

    /// Its header cells, when it shows them.
    pub(crate) fn header_area(&self) -> Option<Area> {
        let last = CellPos {
            row: self.area.first().row,
            col: self.area.last().col,
        };
        (!self.hides_header).then(|| Area::new(self.area.first(), last))
    }

    /// The position of the column whose header is in `cell`.
    pub(crate) fn header_at(&self, cell: CellPos) -> Option<usize> {
        let is_header =
            !self.hides_header && self.area.contains(cell) && cell.row == self.area.first().row;

        is_header.then(|| usize_from_u32(cell.col.index() - self.area.first().col.index()))
    }

    fn after(&self, cells: TableCells) -> Self {
        Self {
            area: cells.area,
            hides_header: !cells.has_header,
            has_totals: cells.has_totals,
            // Its buttons are in the header.
            filter: self.filter.clone().filter(|_| cells.has_header),
            ..self.clone()
        }
    }

    /// A column that is removed or moved loses its condition and its sort key, as
    /// in Excel.
    fn with_columns_after(self, edit: ColumnEdit) -> Self {
        let mut columns = self.columns.as_slice().to_vec();
        let touched: Vec<TableColumn> = match edit {
            ColumnEdit::Same => return self,
            ColumnEdit::Inserted { at, count } => {
                headers::insert_columns(&mut columns, usize_from_u32(at), count);
                Vec::new()
            }
            ColumnEdit::Removed { first, last } => columns
                .drain(usize_from_u32(first)..=usize_from_u32(last))
                .collect(),
            ColumnEdit::Moved { first, count, to } => {
                let start = usize_from_u32(first);
                let moved: Vec<_> = columns
                    .drain(start..start + usize_from_u32(count))
                    .collect();
                let landing = usize_from_u32(to);
                columns.splice(landing..landing, moved.iter().cloned());
                moved
            }
        };
        let touched_ids: Vec<_> = touched.into_iter().map(|column| column.id).collect();

        Self {
            columns: TableColumns::new(columns).unwrap_or_else(|| self.columns.clone()),
            filter: self
                .filter
                .as_ref()
                .map(|filter| filter.without_conditions_on(&touched_ids)),
            sort_keys: self
                .sort_keys
                .as_ref()
                .and_then(|keys| keys.without_columns(&touched_ids)),
            ..self
        }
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
                on_own_sheet: Some(self.after(cells).with_columns_after(columns)),
                on_target_sheet: None,
            },
            Ok(Some(TableAfter::OnTargetSheet(cells))) => AfterMove::Changed {
                on_own_sheet: None,
                on_target_sheet: Some(self.after(cells)),
            },
        }
    }
}
