mod column_numbers;
mod filter;
mod headers;
mod special_rows;

pub use filter::TableFilter;
pub use filter::TableFilterColumn;
pub use filter::TableFilterColumns;
pub use headers::HeaderText;

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{name_key, Area, Axis, CellPos, Lines};

use crate::areas::Areas;
use crate::column_id::{ColumnId, ColumnNumber};
use crate::defined_name::NameText;
use crate::formula::{Formula, FormulaChange};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{
    AfterMove, ColumnEdit, FollowsCells, MovedCells, OwnFormulas, TableAfter, TableCells,
    WithoutMissingSheets,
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

impl TableName {
    /// For a name that a person or a program gives. It has the rule of defined names, because a
    /// formula could read anything else as a cell.
    pub(crate) fn given(text: &str) -> Option<Self> {
        NameText::new(text).and_then(|name| Self::new(name.as_str()))
    }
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
    }
}

one_of! {
    ColumnTotal {
        Function(TotalsFunction) = "function",
        Label(ShortText) = "label",
        Formula(Formula) = "formula",
    }
}

record! {
    /// Its formulas name their own table too: `=Sales[@Units]*2`.
    TableColumn {
        id: ColumnId = "id",
        /// The text of its header cell. Without a header row, formulas still use
        /// it.
        name: HeaderText = "name",
        /// What new rows get, written for the first data cell. Single cells of the column
        /// may hold something else.
        formula: Option<Formula> = "formula",
        /// What the totals row shows when it comes back. While it is shown, only its
        /// cell says so.
        hidden_total: Option<ColumnTotal> = "hiddenTotal",
    }
}

impl TableColumn {
    pub(crate) fn formulas(&self) -> impl Iterator<Item = &Formula> {
        let in_total = match &self.hidden_total {
            Some(ColumnTotal::Formula(formula)) => Some(formula),
            Some(ColumnTotal::Function(_) | ColumnTotal::Label(_)) | None => None,
        };

        self.formula.iter().chain(in_total)
    }

    /// `change` is called in the order of [`Self::formulas`].
    fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        Self {
            id: self.id.clone(),
            name: self.name.clone(),
            formula: self.formula.as_ref().map(&mut *change),
            hidden_total: self.hidden_total.as_ref().map(|total| match total {
                ColumnTotal::Formula(formula) => ColumnTotal::Formula(change(formula)),
                ColumnTotal::Function(_) | ColumnTotal::Label(_) => total.clone(),
            }),
        }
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
    Table changed by field {
        id: ObjectId = "id",
        name: TableName = "name",
        /// With the header and the totals row.
        area: Area = "area",
        hides_header: bool = "hideHeader",
        has_totals: bool = "totals",
        /// It showed a totals row before, which comes back as it was, also with blank cells.
        had_totals: bool = "hadTotals",
        columns: TableColumns = "columns",
        /// The highest number in the id of a column that was removed, while no column of the
        /// table has a higher one. [`crate::document::Document`] sets it, and it never goes down.
        last_removed_number: Option<ColumnNumber> = "lastRemovedNumber",
        style: Option<TableStyle> = "style",
        filter: Option<TableFilter> = "filter",
        /// How its rows were sorted last. Nothing sorts them again by itself.
        sort_keys: Option<TableSortKeys> = "sortKeys",
    }
}

impl Table {
    /// Without a look. Its columns are called after `headers`; a blank one gets a name, and
    /// of two equal ones the second gets a number.
    pub(crate) fn plain(
        id: ObjectId,
        name: TableName,
        area: Area,
        headers: &[&str],
    ) -> Option<Self> {
        let first_column = TableColumn {
            id: ColumnId::numbered(1),
            name: HeaderText::new("1")?,
            formula: None,
            hidden_total: None,
        };
        let start = Self {
            id,
            name,
            area: area.with_lines(Lines::new(Axis::Column, area.first().col.index(), 1)?),
            hides_header: false,
            has_totals: false,
            had_totals: false,
            columns: TableColumns::new(vec![first_column])?,
            last_removed_number: None,
            style: None,
            filter: None,
            sort_keys: None,
        };

        start.with_columns_named(headers)
    }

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

    /// Whether it has a column for each one of its area, its header or a row for data,
    /// a header under the buttons of its filter, and no hidden totals beside a row that
    /// shows them.
    #[must_use]
    pub fn fits_its_area(&self) -> bool {
        let column_count = self.area.lines(Axis::Column).count();
        let mut columns = self.columns.as_slice().iter();

        usize_from_u32(column_count) == columns.len()
            && self.cells().are_a_table()
            && (self.filter.is_none() || !self.hides_header)
            && !(self.has_totals && columns.any(|column| column.hidden_total.is_some()))
    }

    /// As [`Self::fits_its_area`], and with a row for data, as every table in a file and every
    /// one that a person makes has.
    #[must_use]
    pub fn fits_with_data(&self) -> bool {
        self.fits_its_area() && self.cells().data_rows().is_some()
    }

    pub(crate) fn has_formulas(&self) -> bool {
        let mut columns = self.columns.as_slice().iter();
        columns.any(|column| column.formulas().next().is_some())
    }

    /// Each column with its data cells; `None` for a table without data rows.
    #[must_use]
    pub fn columns_with_cells(&self) -> Option<impl Iterator<Item = (&TableColumn, Area)>> {
        let data = self.area.with_lines(self.cells().data_rows()?);
        let lines = data.lines(Axis::Column);
        let places = lines.first()..=lines.last();

        Some(
            self.columns
                .as_slice()
                .iter()
                .zip(places)
                .filter_map(move |(column, place)| {
                    let line = Lines::between(Axis::Column, place, place)?;
                    Some((column, data.with_lines(line)))
                }),
        )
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
                let mut last_number = self.last_number();
                headers::insert_columns(&mut columns, usize_from_u32(at), count, &mut last_number);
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
        let after = TableColumns::new(columns).unwrap_or_else(|| self.columns.clone());

        self.with_columns(after, &touched_ids)
    }

    /// This table with all that somebody who only knows its cells and names can't say, taken from
    /// `before`: the formulas and hidden totals of its columns, its style, filter and sort order.
    #[must_use]
    pub fn with_the_rest_of(self, before: &Self) -> Self {
        let mut left: BTreeMap<_, _> = before
            .columns
            .as_slice()
            .iter()
            .map(|column| (&column.id, column))
            .collect();
        let whole = self.columns.as_slice().iter().map(|column| {
            let Some(old) = left.remove(&column.id) else {
                return column.clone();
            };
            let hidden_total = old.hidden_total.clone().filter(|_| !self.has_totals);
            TableColumn {
                name: column.name.clone(),
                hidden_total,
                ..old.clone()
            }
        });
        let columns = TableColumns(whole.collect());
        let gone: Vec<_> = left.into_keys().cloned().collect();

        let filter = before.filter.clone().filter(|_| !self.hides_header);
        Self {
            had_totals: !self.has_totals && (before.has_totals || before.had_totals),
            last_removed_number: before.last_removed_number,
            style: before.style.clone(),
            filter,
            sort_keys: before.sort_keys.clone(),
            ..self
        }
        .with_columns(columns, &gone)
    }

    /// This table under the ids of `known`, which is the same one from somewhere else. `None` when
    /// they don't have equally many columns.
    #[must_use]
    pub fn with_ids_of(&self, known: &Self) -> Option<Self> {
        let own = self.columns.as_slice();
        let others = known.columns.as_slice();
        if own.len() != others.len() {
            return None;
        }

        let id_now = |id: &ColumnId| {
            let mut pairs = own.iter().zip(others);
            let (_, other) = pairs.find(|(column, _)| column.id == *id)?;
            Some(other.id.clone())
        };
        let columns = own.iter().zip(others).map(|(column, other)| TableColumn {
            id: other.id.clone(),
            ..column.clone()
        });
        let filter = self.filter.as_ref().and_then(|filter| {
            let entries = filter.columns.as_slice().iter().filter_map(|entry| {
                Some(TableFilterColumn {
                    column_id: id_now(&entry.column_id)?,
                    ..entry.clone()
                })
            });
            let columns = TableFilterColumns::new(entries.collect())?;
            Some(TableFilter { columns })
        });
        let sort_keys = self.sort_keys.as_ref().and_then(|keys| {
            let renamed = keys.as_slice().iter().filter_map(|key| {
                Some(TableSortKey {
                    column_id: id_now(&key.column_id)?,
                    ..key.clone()
                })
            });
            TableSortKeys::new(renamed.collect())
        });

        Some(Self {
            id: known.id.clone(),
            columns: TableColumns::new(columns.collect())?,
            last_removed_number: known.last_removed_number,
            filter,
            sort_keys,
            ..self.clone()
        })
    }

    /// The table when other columns come, such as from a query's new result. It keeps its rows and
    /// its first column. A column whose name comes again stays the same one, so formulas go on
    /// reading it. `None` without names, or when they need more columns than a sheet has.
    #[must_use]
    pub fn with_columns_named(&self, names: &[&str]) -> Option<Self> {
        let first = self.area.lines(Axis::Column).first();
        let places = Lines::new(Axis::Column, first, u32::try_from(names.len()).ok()?)?;
        let columns = self.columns.renewed(names, self.last_number())?;
        let staying: BTreeSet<_> = columns.as_slice().iter().map(|column| &column.id).collect();
        let old = self.columns.as_slice().iter().map(|column| &column.id);
        let gone: Vec<_> = old.filter(|id| !staying.contains(id)).cloned().collect();

        let area = self.area.with_lines(places);
        Some(
            Self {
                area,
                ..self.clone()
            }
            .with_columns(columns, &gone),
        )
    }

    /// The table in another area. A column that is in both stays the same one. A new one is named
    /// by `header_texts`, which has an entry for each column of the area, or like an inserted one
    /// where that is empty. `None` when the areas share no column, or no data row is left.
    #[must_use]
    pub fn resized(&self, area: Area, header_texts: &[&str]) -> Option<Self> {
        let before = self.area.lines(Axis::Column);
        let after = area.lines(Axis::Column);
        if before.first() > after.last() || after.first() > before.last() {
            return None;
        }

        let mut columns = self.columns.as_slice().to_vec();
        let mut last_number = self.last_number();
        let new_on_left = before.first().saturating_sub(after.first());
        let new_on_right = after.last().saturating_sub(before.last());
        let end = columns.len();
        headers::insert_columns(&mut columns, end, new_on_right, &mut last_number);
        headers::insert_columns(&mut columns, 0, new_on_left, &mut last_number);

        let gone_on_left = usize_from_u32(after.first().saturating_sub(before.first()));
        let gone_on_right = usize_from_u32(before.last().saturating_sub(after.last()));
        let on_right = columns.split_off(columns.len() - gone_on_right);
        let gone: Vec<_> = columns
            .drain(..gone_on_left)
            .chain(on_right)
            .map(|column| column.id)
            .collect();

        let new_places = (0..usize_from_u32(new_on_left))
            .chain(columns.len() - usize_from_u32(new_on_right)..columns.len());
        let typed: Vec<_> = new_places
            .filter_map(|place| Some((place, *header_texts.get(place)?)))
            .filter(|(_, text)| !text.is_empty())
            .collect();

        let resized = Self {
            area,
            ..self.clone()
        }
        .with_columns(TableColumns::new(columns)?, &gone)
        .with_headers(&typed);
        resized.fits_with_data().then_some(resized)
    }

    fn with_columns(self, columns: TableColumns, without_rules: &[ColumnId]) -> Self {
        Self {
            columns,
            filter: self
                .filter
                .as_ref()
                .map(|filter| filter.without_conditions_on(without_rules)),
            sort_keys: self
                .sort_keys
                .as_ref()
                .and_then(|keys| keys.without_columns(without_rules)),
            ..self
        }
    }
}

impl OwnFormulas for Table {
    const CHANGED_TOGETHER: &'static [&'static str] = &["area", "hideHeader", "columns"];

    /// Each column has a first cell of its own.
    fn rule_areas(&self) -> Option<&Areas> {
        None
    }

    fn with_formulas(&self, _areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self> {
        if !self.has_formulas() {
            return None;
        }

        let columns = self.columns.as_slice().iter();
        let changed = columns.map(|column| column.with_formulas(change));
        Some(Self {
            columns: TableColumns::new(changed.collect())?,
            ..self.clone()
        })
    }
}

impl FollowsCells for Table {
    const PLACE_FIELDS: &'static [&'static str] = &["area"];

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
