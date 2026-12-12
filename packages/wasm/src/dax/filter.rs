//! Filter contexts, following "Filter context" in Microsoft's DAX overview.
//!
//! A [`Context`] is the pivot cell's items and report filters still in force
//! (`kept`, one bit per level of the cell, see [`CellFilter`]), plus the
//! filters `CALCULATE` added. A filter on a column of table `U` filters `U`
//! and every table that reaches `U` through active many-to-one
//! relationships, so filters flow from the one side to the many side. A
//! filter on the rows of a table `T` (a table expression such as
//! `FILTER(T, …)`) also filters the tables `T` reaches, to the rows its rows
//! reach, as DAX's expanded tables do.

use std::rc::Rc;

use rustc_hash::FxHashSet;

use super::lexer::Operator;
use super::model::{Activation, ColumnId, Model, TableIndex, BLANK_ROW};
use super::scalar::compare;
use crate::convert::usize_from_u32;
use crate::types::{FormulaError, Value};

/// Which data rows of a table a [`RowSet`] holds.
#[derive(Clone, Debug)]
enum Listing {
    /// Rows `0..n`.
    All(u32),
    Listed(Rc<[u32]>),
}

/// Rows of one table, ascending, and whether the table's blank row is
/// among them ([`BLANK_ROW`], after the data rows): the row that the
/// unmatched keys of a relationship relate to, which `VALUES` and `ALL`
/// list.
#[derive(Clone, Debug)]
pub(crate) struct RowSet {
    listing: Listing,
    blank_row: bool,
}

assert_size!(RowSet, wasm32: 12, native: 24);

impl RowSet {
    /// Every data row of a table of `count` rows.
    pub(crate) const fn all(count: u32) -> Self {
        Self {
            listing: Listing::All(count),
            blank_row: false,
        }
    }

    /// The listed data rows, which must be ascending.
    pub(crate) const fn listed(rows: Rc<[u32]>) -> Self {
        Self {
            listing: Listing::Listed(rows),
            blank_row: false,
        }
    }

    /// The same rows with the blank row when `blank_row` holds.
    #[must_use]
    pub(crate) const fn with_blank_row(mut self, blank_row: bool) -> Self {
        self.blank_row = blank_row;
        self
    }

    /// The rows, ascending, then the blank row.
    pub(crate) fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let data = match &self.listing {
            Listing::All(count) => RowIter::All(0..*count),
            Listing::Listed(rows) => RowIter::Listed(rows.iter()),
        };
        data.chain(self.blank_row.then_some(BLANK_ROW))
    }

    /// The rows without the blank row, for scans that loop over them
    /// directly.
    pub(crate) fn scan_rows(&self) -> ScanRows<'_> {
        match &self.listing {
            Listing::All(count) => ScanRows::Below(*count),
            Listing::Listed(rows) => ScanRows::Listed(rows),
        }
    }

    /// Whether the table's blank row is among the rows.
    pub(crate) const fn has_blank_row(&self) -> bool {
        self.blank_row
    }

    /// Row `index` in [`RowSet::iter`] order; past the data rows, the blank
    /// row.
    pub(crate) fn nth(&self, index: usize) -> u32 {
        let row = match &self.listing {
            Listing::All(count) => u32::try_from(index).ok().filter(|row| row < count),
            Listing::Listed(rows) => rows.get(index).copied(),
        };
        row.unwrap_or(BLANK_ROW)
    }

    pub(crate) fn len(&self) -> usize {
        let data = match &self.listing {
            Listing::All(count) => crate::convert::usize_from_u32(*count),
            Listing::Listed(rows) => rows.len(),
        };
        data + usize::from(self.blank_row)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether `row` is among the rows; `None` stands for the blank row.
    pub(crate) fn contains(&self, row: Option<u32>) -> bool {
        match (row.filter(|found| *found != BLANK_ROW), &self.listing) {
            (None, _) => self.blank_row,
            (Some(found), Listing::All(count)) => found < *count,
            (Some(found), Listing::Listed(rows)) => rows.binary_search(&found).is_ok(),
        }
    }
}

/// The rows of a [`RowSet`] without its blank row: every row below a
/// count, or a list, ascending.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ScanRows<'a> {
    Below(u32),
    Listed(&'a [u32]),
}

/// The data rows of a [`RowSet`], ascending.
#[derive(Debug)]
enum RowIter<'a> {
    All(std::ops::Range<u32>),
    Listed(std::slice::Iter<'a, u32>),
}

impl Iterator for RowIter<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        match self {
            Self::All(range) => range.next(),
            Self::Listed(rows) => rows.next().copied(),
        }
    }
}

/// A value as a set key: equal keys are values DAX treats as one group
/// value. BLANK is its own key; text folds case.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ValueKey {
    Blank,
    Number(u64),
    Text(Box<str>),
    Bool(bool),
}

assert_size!(ValueKey, wasm32: 16, native: 24);

impl ValueKey {
    /// The key of `value`; an error has none.
    pub(crate) fn of(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Blank => Self::Blank,
            // 0.0 and -0.0 are one key.
            Value::Number(number) => Self::Number((number + 0.0).to_bits()),
            Value::Text(text) => Self::Text(text.to_lowercase().into_boxed_str()),
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Error(_) => return None,
        })
    }
}

/// A set of tuples, one key per column.
pub(crate) type KeySet = FxHashSet<Box<[ValueKey]>>;

/// One filter `CALCULATE` added.
#[derive(Debug)]
pub(crate) enum Filter {
    /// Rows whose `column` value compares to `value` with `operator`.
    Compare {
        column: ColumnId,
        operator: Operator,
        value: Value,
    },
    /// Rows whose values in `columns`, all of one table, are a tuple of `keys`.
    Values {
        columns: Rc<[ColumnId]>,
        keys: Rc<KeySet>,
    },
    /// The listed rows of `table`.
    Rows { table: TableIndex, rows: RowSet },
}

assert_size!(Filter, wasm32: 32, native: 40);

impl Filter {
    /// The table whose columns the filter is on.
    pub(crate) fn table(&self) -> TableIndex {
        match self {
            Self::Compare { column, .. } => column.table,
            Self::Values { columns, .. } => columns.first().map_or(0, |column| column.table),
            Self::Rows { table, .. } => *table,
        }
    }

    /// Whether the filter is on a date table's date column, so it replaces
    /// every filter on that table. A filter of whole rows replaces them
    /// already.
    pub(crate) fn on_date_column(&self, model: &Model<'_>) -> bool {
        match self {
            Self::Compare { column, .. } => model.is_date_column(*column),
            Self::Values { columns, .. } => {
                columns.iter().any(|column| model.is_date_column(*column))
            }
            Self::Rows { .. } => false,
        }
    }

    /// Whether every column the filter is on is one `removed` names, so
    /// removing those columns' filters removes this one.
    fn covered_by(&self, model: &Model<'_>, removed: &impl Fn(ColumnId) -> bool) -> bool {
        match self {
            Self::Compare { column, .. } => removed(*column),
            Self::Values { columns, .. } => columns.iter().all(|column| removed(*column)),
            Self::Rows { table, .. } => model.columns_of(*table).all(removed),
        }
    }

    /// Whether `row` of the filter's own table passes it; for
    /// [`Filter::Rows`], the row is in the list.
    fn passes(&self, model: &Model<'_>, row: Option<u32>) -> bool {
        let value_of =
            |column: ColumnId| row.map_or(Value::Blank, |found| model.value(column, found));
        match self {
            Self::Compare {
                column,
                operator,
                value,
            } => compare(*operator, &value_of(*column), value) == Value::Bool(true),
            Self::Values { columns, keys } => {
                let tuple: Option<Box<[ValueKey]>> = columns
                    .iter()
                    .map(|column| ValueKey::of(&value_of(*column)))
                    .collect();
                tuple.is_some_and(|key| keys.contains(&key))
            }
            Self::Rows { rows, .. } => rows.contains(row),
        }
    }
}

/// The part of a context that a pivot cell gives: its row items, column
/// items and report filters, one bit each in [`Context::kept`]. Evaluation
/// takes it as a type parameter, not a trait object, so no function table
/// entry pulls the evaluator out of the pivot family.
pub(crate) trait CellFilter {
    /// Every level's bit.
    fn all_levels(&self) -> u64;

    /// The bits of the levels whose column `removed` names.
    fn levels_of(&self, removed: impl Fn(ColumnId) -> bool) -> u64;

    /// The rows of `table` the levels in `kept` select, counting only the
    /// levels on columns `table` reaches under `activation`; `None` when no
    /// such level constrains it.
    fn rows(
        &self,
        table: TableIndex,
        kept: u64,
        activation: Activation,
    ) -> Result<Option<RowSet>, FormulaError>;

    /// A key that two cells share exactly when their levels in `kept` hold
    /// the same items, so a value computed with only those levels in force
    /// is the same in both.
    fn identity(&self, kept: u64) -> CellIdentity;

    /// Whether the blank row of `table` passes the levels in `kept` on the
    /// columns `table` reaches: their items and report filters admit BLANK.
    fn admits_blank_row(&self, table: TableIndex, kept: u64, activation: Activation) -> bool;
}

/// What identifies a cell's items at some of its levels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CellIdentity {
    pub(crate) keys: Box<[ValueKey]>,
}

/// A filter context.
#[derive(Clone, Debug)]
pub(crate) struct Context {
    /// The cell levels still in force.
    pub(crate) kept: u64,
    pub(crate) filters: Vec<Rc<Filter>>,
    pub(crate) activation: Activation,
}

impl Context {
    /// The context of a cell: every level in force, no other filter.
    pub(crate) fn of_cell(cell: &impl CellFilter) -> Self {
        Self {
            kept: cell.all_levels(),
            filters: Vec::new(),
            activation: Activation::MODEL,
        }
    }

    /// Removes the filters on the columns `removed` names: their cell
    /// levels, and the added filters on those columns only.
    pub(crate) fn remove(
        &mut self,
        model: &Model<'_>,
        cell: &impl CellFilter,
        removed: impl Fn(ColumnId) -> bool,
    ) {
        self.kept &= !cell.levels_of(&removed);
        self.filters
            .retain(|filter| !filter.covered_by(model, &removed));
    }

    /// Removes every filter.
    pub(crate) fn clear(&mut self) {
        self.kept = 0;
        self.filters.clear();
    }

    /// Adds `filter`, which replaces the filters on its columns.
    pub(crate) fn replace(&mut self, model: &Model<'_>, cell: &impl CellFilter, filter: Filter) {
        match &filter {
            Filter::Compare { column, .. } => {
                let target = *column;
                self.remove(model, cell, |candidate| candidate == target);
            }
            Filter::Values { columns, .. } => {
                let targets = Rc::clone(columns);
                self.remove(model, cell, |candidate| targets.contains(&candidate));
            }
            Filter::Rows { table, .. } => {
                let target = *table;
                self.remove(model, cell, |candidate: ColumnId| candidate.table == target);
            }
        }
        self.filters.push(Rc::new(filter));
    }

    /// Adds each of `filters`, as [`Context::replace`] does.
    pub(crate) fn replace_all(
        &mut self,
        model: &Model<'_>,
        cell: &impl CellFilter,
        filters: Vec<Filter>,
    ) {
        for filter in filters {
            self.replace(model, cell, filter);
        }
    }

    /// Whether the context has a filter whose value is the same in every
    /// cell, so a value computed in it can be shared between cells.
    pub(crate) fn is_shareable(&self) -> bool {
        self.filters
            .iter()
            .all(|filter| matches!(**filter, Filter::Compare { .. }))
    }
}

/// The rows of `table` visible in `context`.
pub(crate) fn visible_rows(
    model: &Model<'_>,
    cell: &impl CellFilter,
    table: TableIndex,
    context: &Context,
) -> Result<RowSet, FormulaError> {
    let mut rows = cell
        .rows(table, context.kept, context.activation)?
        .unwrap_or_else(|| RowSet::all(model.table(table).rows));
    for filter in &context.filters {
        rows = apply(model, table, context.activation, filter, &rows)?;
    }
    Ok(rows)
}

/// Whether the blank row of `table` exists and is visible in `context`.
pub(crate) fn blank_row_visible(
    model: &Model<'_>,
    cell: &impl CellFilter,
    table: TableIndex,
    context: &Context,
) -> Result<bool, FormulaError> {
    let activation = context.activation;
    if !model.has_blank_row(table) || !cell.admits_blank_row(table, context.kept, activation) {
        return Ok(false);
    }
    for filter in &context.filters {
        let filtered = filter.table();
        // The blank row reaches only blank rows.
        if model.route(table, filtered, activation).is_some() {
            if !filter.passes(model, None) {
                return Ok(false);
            }
            continue;
        }
        let Filter::Rows { rows, .. } = &**filter else {
            continue;
        };
        let Some(route) = model.route(filtered, table, activation) else {
            continue;
        };
        let mut reached = false;
        for row in rows.iter() {
            if model.follow(&route, row)?.is_none() {
                reached = true;
                break;
            }
        }
        if !reached {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `rows` of `table` that pass `filter`.
fn apply(
    model: &Model<'_>,
    table: TableIndex,
    activation: Activation,
    filter: &Filter,
    rows: &RowSet,
) -> Result<RowSet, FormulaError> {
    let filtered = filter.table();
    if let Some(route) = model.route(table, filtered, activation) {
        let kept: Vec<u32> = rows
            .iter()
            .filter(|row| filter.passes(model, model.follow(&route, *row).unwrap_or(None)))
            .collect();
        return Ok(RowSet::listed(kept.into()));
    }
    let Filter::Rows {
        rows: filter_rows, ..
    } = filter
    else {
        return Ok(rows.clone());
    };
    // A table the filtered rows reach: the rows they reach.
    let Some(route) = model.route(filtered, table, activation) else {
        return Ok(rows.clone());
    };
    let mut reached = vec![false; usize_from_u32(model.table(table).rows)];
    for row in filter_rows.iter() {
        if let Some(slot) = model
            .follow(&route, row)?
            .and_then(|target| reached.get_mut(usize_from_u32(target)))
        {
            *slot = true;
        }
    }
    let kept: Vec<u32> = rows
        .iter()
        .filter(|row| reached.get(usize_from_u32(*row)).copied().unwrap_or(false))
        .collect();
    Ok(RowSet::listed(kept.into()))
}
