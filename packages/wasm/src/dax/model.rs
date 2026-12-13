//! The data model as one DAX pass reads it: every workbook table, its
//! columns and their settled values, and the relationships with a map from
//! each many-side row to its one-side row, built the first time a pass
//! follows the relationship.

use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use crate::sheet_handle::SheetHandle;
use crate::cells::payload_num;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::data_model::{BLANK_KEY, KEY_ERROR, NO_MATCH};
use crate::eval::settled_cell_value;
use crate::formula_slots::FormulaStore;
use crate::sheet::SheetData;
use crate::store::relationships::{ColumnRef, Relationship};
use crate::store::stored_tables::StoredColumn;
use crate::store::CellStore;
use crate::types::{FormulaError, StringStorage, Value, KIND_NUMBER};

/// Index of a table in [`Model::tables`].
pub(crate) type TableIndex = u32;

/// The row that stands for a table's blank row, after its data rows.
pub(crate) const BLANK_ROW: u32 = u32::MAX;

/// One column of the model: its table and its index in that table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ColumnId {
    pub(crate) table: TableIndex,
    pub(crate) column: u32,
}

/// One column of a model table: a worksheet column of the table's range,
/// a column of a stored table, or a calculated column of the data model.
#[derive(Debug)]
pub(crate) struct ModelColumn {
    pub(crate) id: Box<str>,
    pub(crate) name: Box<str>,
    source: ColumnSource,
}

/// Where a column's values come from.
#[derive(Clone, Copy, Debug)]
enum ColumnSource {
    /// Worksheet column `column` of the table's range, whose data rows start
    /// at sheet row `first_row` of sheet `sheet`.
    Sheet {
        sheet: SheetHandle,
        first_row: u32,
        column: u32,
    },
    /// Column `column` of the store's stored table `table`.
    Stored { table: u32, column: u32 },
    /// Entry `n` of [`Model::calculated`].
    Calculated(u32),
}

/// A calculated column: a DAX formula evaluated once per row of its table,
/// in that row's context and no filter.
#[derive(Debug)]
pub(crate) struct CalculatedColumn {
    pub(crate) table: TableIndex,
    pub(crate) formula: Rc<str>,
}

/// The values of a calculated column in one pass.
#[derive(Debug)]
enum CalculatedValues {
    Pending,
    /// Being computed; a formula that reaches its own column is a cycle.
    Computing,
    Done(Rc<[Value]>),
}

/// One table of the model, over the data rows of a workbook table or of a
/// stored table.
#[derive(Debug)]
pub(crate) struct ModelTable {
    pub(crate) id: Box<str>,
    pub(crate) name: Box<str>,
    pub(crate) rows: u32,
    pub(crate) columns: Vec<ModelColumn>,
}

/// One relationship: `many` is the foreign key, `one` the unique key.
#[derive(Debug)]
pub(crate) struct ModelRelationship {
    pub(crate) many: ColumnId,
    pub(crate) one: ColumnId,
    /// Whether filters follow it without `USERELATIONSHIP`.
    pub(crate) active: bool,
    /// The definition the map is built from.
    definition: Relationship,
}

/// For each many-side row, the matched one-side row or a marker of
/// [`crate::data_model`]; or why the keys do not resolve.
type RelationshipMap = Result<Rc<[u32]>, FormulaError>;

/// The model of one pass.
#[derive(Debug)]
pub(crate) struct Model<'s> {
    store: &'s CellStore,
    pub(crate) tables: Vec<ModelTable>,
    pub(crate) relationships: Vec<ModelRelationship>,
    maps: RefCell<Vec<Option<RelationshipMap>>>,
    /// The relationship sets `USERELATIONSHIP` made; [`Activation`] `n`
    /// is entry `n - 1`.
    activations: RefCell<Vec<ActiveRelationships>>,
    routes: RefCell<RouteCache>,
    pub(crate) calculated: Vec<CalculatedColumn>,
    calculated_values: RefCell<Vec<CalculatedValues>>,
    /// The date columns of date tables: a filter on one replaces every
    /// filter on its table.
    date_columns: Vec<ColumnId>,
}

/// The routes a pass has looked up, `None` for an unreachable table.
#[derive(Debug, Default)]
struct RouteCache {
    known: FxHashMap<RouteKey, Option<Route>>,
}

/// Which relationships of the model one activation makes active.
#[derive(Debug)]
struct ActiveRelationships {
    active: Box<[bool]>,
}

/// The relationships from one table to another, followed from the many
/// side to the one side.
#[derive(Clone, Debug)]
pub(crate) struct Route {
    steps: Rc<[usize]>,
}

/// A table a route search reached, and the relationship it came by.
#[derive(Clone, Copy, Debug)]
struct Reached {
    table: TableIndex,
    by: Option<usize>,
}

/// Which relationships filters follow: the model's active ones
/// ([`Activation::MODEL`]), or a set `USERELATIONSHIP` made, interned by
/// [`Model::activate`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Activation(u32);

impl Activation {
    pub(crate) const MODEL: Self = Self(0);
}

/// A route lookup: from one table to another under one activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RouteKey {
    from: TableIndex,
    to: TableIndex,
    activation: Activation,
}

/// The tables of `store`'s model: its workbook tables, then its stored tables.
fn model_tables(store: &CellStore) -> Vec<ModelTable> {
    let workbook_tables = store.bindings.tables.iter().map(|(_, table)| {
        let first_row = table.row_start + u32::from(table.header_row);
        let end = table.row_end + 1 - u32::from(table.totals_row);
        ModelTable {
            id: table.id.as_str().into(),
            name: table.name.as_str().into(),
            rows: end.saturating_sub(first_row),
            columns: table
                .columns
                .iter()
                .map(|column| ModelColumn {
                    id: column.id.as_str().into(),
                    name: column.name.as_str().into(),
                    source: ColumnSource::Sheet {
                        sheet: table.sheet,
                        first_row,
                        column: column.column,
                    },
                })
                .collect(),
        }
    });
    let stored_tables = store
        .stored_table_list()
        .iter()
        .enumerate()
        .map(|(index, table)| ModelTable {
            id: table.id.clone(),
            name: table.name.clone(),
            rows: table.rows,
            columns: table
                .columns
                .iter()
                .enumerate()
                .map(|(column, definition)| ModelColumn {
                    id: definition.id.clone(),
                    name: definition.id.clone(),
                    source: ColumnSource::Stored {
                        table: u32_from_usize(index),
                        column: u32_from_usize(column),
                    },
                })
                .collect(),
        });
    workbook_tables.chain(stored_tables).collect()
}

impl<'s> Model<'s> {
    /// The model of `store`'s tables and its relationships whose tables and
    /// columns exist, with each calculated column among `relationships`
    /// added to its table, and the date columns among them. Measures are
    /// skipped. A relationship joins worksheet columns only, so calculated
    /// columns join their tables after the relationships resolve, and date
    /// columns, which may be calculated, after them.
    pub(crate) fn build(store: &'s CellStore, relationships: &[Relationship]) -> Self {
        let mut model = Self {
            store,
            tables: model_tables(store),
            relationships: Vec::new(),
            maps: RefCell::new(Vec::new()),
            activations: RefCell::new(Vec::new()),
            routes: RefCell::new(RouteCache::default()),
            calculated: Vec::new(),
            calculated_values: RefCell::new(Vec::new()),
            date_columns: Vec::new(),
        };
        for relationship in relationships.iter().filter(|record| record.is_link()) {
            if let (Some(many), Some(one)) = (
                model.column_by_ref(&relationship.from),
                model.column_by_ref(&relationship.to),
            ) {
                model.relationships.push(ModelRelationship {
                    many,
                    one,
                    active: relationship.active,
                    definition: relationship.clone(),
                });
            }
        }
        model.maps = RefCell::new(vec![None; model.relationships.len()]);
        for record in relationships
            .iter()
            .filter(|record| record.is_calculated_column())
        {
            model.add_calculated(record);
        }
        model.calculated_values = RefCell::new(
            model
                .calculated
                .iter()
                .map(|_| CalculatedValues::Pending)
                .collect(),
        );
        model.date_columns = relationships
            .iter()
            .filter(|record| record.is_date_column())
            .filter_map(|record| model.column_by_ref(&record.from))
            .collect();
        model
    }

    /// Adds the calculated column `record` defines to its home table,
    /// unless the table is gone or already has a column of that name.
    fn add_calculated(&mut self, record: &Relationship) {
        let Some(table) = self.table_by_id(&record.from.table) else {
            return;
        };
        if self.column_by_name(table, &record.to.column).is_some() {
            return;
        }
        let source = ColumnSource::Calculated(u32_from_usize(self.calculated.len()));
        self.calculated.push(CalculatedColumn {
            table,
            formula: record.from.column.as_str().into(),
        });
        self.tables[usize_from_u32(table)]
            .columns
            .push(ModelColumn {
                id: record.id.as_str().into(),
                name: record.to.column.as_str().into(),
                source,
            });
    }

    /// The store the model reads.
    pub(crate) const fn store(&self) -> &'s CellStore {
        self.store
    }

    /// The table with stable ID `id`.
    pub(crate) fn table_by_id(&self, id: &str) -> Option<TableIndex> {
        self.tables
            .iter()
            .position(|table| &*table.id == id)
            .map(u32_from_usize)
    }

    /// The table named `name`, ignoring case.
    pub(crate) fn table_by_name(&self, name: &str) -> Option<TableIndex> {
        self.tables
            .iter()
            .position(|table| crate::tables::same_name(&table.name, name))
            .map(u32_from_usize)
    }

    /// The table at `index`. Indices come from this model.
    pub(crate) fn table(&self, index: TableIndex) -> &ModelTable {
        &self.tables[usize_from_u32(index)]
    }

    /// The column named `name` of `table`, ignoring case.
    pub(crate) fn column_by_name(&self, table: TableIndex, name: &str) -> Option<ColumnId> {
        self.table(table)
            .columns
            .iter()
            .position(|column| crate::tables::same_name(&column.name, name))
            .map(|column| ColumnId {
                table,
                column: u32_from_usize(column),
            })
    }

    /// The column a stable reference names.
    pub(crate) fn column_by_ref(&self, reference: &ColumnRef) -> Option<ColumnId> {
        let table = self.table_by_id(&reference.table)?;
        self.table(table)
            .columns
            .iter()
            .position(|column| *column.id == *reference.column)
            .map(|column| ColumnId {
                table,
                column: u32_from_usize(column),
            })
    }

    /// The column definition of `column`.
    pub(crate) fn column(&self, column: ColumnId) -> &ModelColumn {
        &self.table(column.table).columns[usize_from_u32(column.column)]
    }

    /// Every column of `table`.
    pub(crate) fn columns_of(&self, table: TableIndex) -> impl Iterator<Item = ColumnId> {
        let count = self.table(table).columns.len();
        (0..count).map(move |column| ColumnId {
            table,
            column: u32_from_usize(column),
        })
    }

    /// Whether `column` is a date table's date column: the one a marked
    /// date table names, or a relationship's one-side key of date type.
    pub(crate) fn is_date_column(&self, column: ColumnId) -> bool {
        self.date_columns.contains(&column)
    }

    /// The value of data row `row` of `column`; BLANK for the blank row and
    /// for rows a removed table no longer has.
    #[inline]
    pub(crate) fn value(&self, column: ColumnId, row: u32) -> Value {
        match self.column(column).source {
            ColumnSource::Sheet {
                sheet,
                first_row,
                column: sheet_column,
            } => self
                .sheet_cells(column.table, sheet, first_row, sheet_column)
                .value(row),
            ColumnSource::Stored {
                table,
                column: position,
            } => self.stored_value(table, position, row),
            ColumnSource::Calculated(index) => self.calculated_value(index, row),
        }
    }

    /// The column of a stored table that `table` and `column` index.
    fn stored_column(&self, table: u32, column: u32) -> Option<&'s StoredColumn> {
        self.store
            .stored_table_list()
            .get(usize_from_u32(table))?
            .columns
            .get(usize_from_u32(column))
    }

    /// Row `row` of a stored table's column; BLANK for the blank row.
    fn stored_value(&self, table: u32, column: u32, row: u32) -> Value {
        self.stored_column(table, column)
            .map_or(Value::Blank, |found| found.value(row))
    }

    /// Row `row` of calculated column `index`. Out of line, so the reads of
    /// worksheet columns, which scans repeat for every row, stay small.
    #[cold]
    #[inline(never)]
    fn calculated_value(&self, index: u32, row: u32) -> Value {
        computed_value(&self.calculated_column_values(index), row)
    }

    /// How a scan reads the rows of `column`. A calculated column's values
    /// are computed the first time a pass reads them.
    pub(crate) fn column_cells(&self, column: ColumnId) -> ColumnRead<'s> {
        match self.column(column).source {
            ColumnSource::Sheet {
                sheet,
                first_row,
                column: sheet_column,
            } => ColumnRead::Sheet(self.sheet_cells(column.table, sheet, first_row, sheet_column)),
            ColumnSource::Stored {
                table,
                column: position,
            } => ColumnRead::Stored(self.stored_column(table, position)),
            ColumnSource::Calculated(index) => {
                ColumnRead::Calculated(self.calculated_column_values(index))
            }
        }
    }

    /// The cells of worksheet column `sheet_column` of `table_index`'s range,
    /// whose data rows start at row `first_row` of `sheet`.
    fn sheet_cells(
        &self,
        table_index: TableIndex,
        sheet: SheetHandle,
        first_row: u32,
        sheet_column: u32,
    ) -> ColumnCells<'s> {
        ColumnCells {
            sheet: &self.store.sheets[usize_from_u32(sheet)],
            strings: &self.store.strings,
            slots: &self.store.formula_slots,
            first_row: usize_from_u32(first_row),
            column: usize_from_u32(sheet_column),
            rows: self.table(table_index).rows,
        }
    }

    /// The values of `column`, one per data row of its table, when it is a
    /// calculated column; `None` for a worksheet column.
    pub(crate) fn calculated_values(&self, column: ColumnId) -> Option<Rc<[Value]>> {
        match self.column(column).source {
            ColumnSource::Sheet { .. } | ColumnSource::Stored { .. } => None,
            ColumnSource::Calculated(index) => Some(self.calculated_column_values(index)),
        }
    }

    /// The values of calculated column `index`, one per data row of its
    /// table. A formula that reaches its own column, through other
    /// calculated columns or measures, gives `#VALUE!` in every row, as a
    /// circular dependency does in Excel's data model.
    fn calculated_column_values(&self, index: u32) -> Rc<[Value]> {
        let position = usize_from_u32(index);
        let state = self
            .calculated_values
            .borrow()
            .get(position)
            .map(|state| match state {
                CalculatedValues::Done(values) => Ok(Rc::clone(values)),
                CalculatedValues::Computing => Err(true),
                CalculatedValues::Pending => Err(false),
            });
        let rows = self.table(self.calculated[position].table).rows;
        match state {
            Some(Ok(values)) => return values,
            Some(Err(true)) | None => {
                return repeated(Value::Error(FormulaError::Value), rows);
            }
            Some(Err(false)) => {}
        }
        self.set_calculated(position, CalculatedValues::Computing);
        let values = super::calculated::column_values(self, &self.calculated[position]);
        self.set_calculated(position, CalculatedValues::Done(Rc::clone(&values)));
        values
    }

    fn set_calculated(&self, position: usize, state: CalculatedValues) {
        if let Some(slot) = self.calculated_values.borrow_mut().get_mut(position) {
            *slot = state;
        }
    }

    /// Whether `table` has a blank row: some relationship into it, active
    /// or not, has a many-side key that matches no row. Excel's model adds
    /// the row for an inactive relationship too.
    pub(crate) fn has_blank_row(&self, table: TableIndex) -> bool {
        (0..self.relationships.len()).any(|relationship| {
            self.relationships[relationship].one.table == table
                && self.map(relationship).is_ok_and(|rows| {
                    rows.iter()
                        .any(|&row| matches!(row, NO_MATCH | BLANK_KEY | KEY_ERROR))
                })
        })
    }

    /// The one-side row of many-side row `row` through `relationship`:
    /// `Ok(None)` for a blank or unmatched key, which relates to the one
    /// side's blank row, and the key's error for an error key.
    pub(crate) fn related_row(
        &self,
        relationship: usize,
        row: u32,
    ) -> Result<Option<u32>, FormulaError> {
        let map = self.map(relationship)?;
        match map.get(usize_from_u32(row)).copied().unwrap_or(NO_MATCH) {
            NO_MATCH | BLANK_KEY => Ok(None),
            KEY_ERROR => match self.value(self.relationships[relationship].many, row) {
                Value::Error(error) => Err(error),
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => Ok(None),
            },
            matched => Ok(Some(matched)),
        }
    }

    fn map(&self, relationship: usize) -> RelationshipMap {
        if let Some(Some(map)) = self.maps.borrow().get(relationship) {
            return map.clone();
        }
        let map = self
            .store
            .relationship_rows(&self.relationships[relationship].definition)
            .map(|rows| Rc::from(rows.rows))
            .map_err(crate::store::model_error);
        if let Some(slot) = self.maps.borrow_mut().get_mut(relationship) {
            *slot = Some(map.clone());
        }
        map
    }

    /// The relationship that joins columns `first` and `second`, in either
    /// order, as `USERELATIONSHIP` names it.
    pub(crate) fn relationship_between(&self, first: ColumnId, second: ColumnId) -> Option<usize> {
        self.relationships.iter().position(|relationship| {
            (relationship.many == first && relationship.one == second)
                || (relationship.many == second && relationship.one == first)
        })
    }

    /// The activation of `base` with `relationship` active, as
    /// `USERELATIONSHIP` makes it: the relationships of the active route it
    /// replaces between its two tables become inactive, so there is still
    /// one active path between two tables.
    pub(crate) fn activate(&self, base: Activation, relationship: usize) -> Activation {
        let mut active: Vec<bool> = (0..self.relationships.len())
            .map(|index| self.is_active(base, index))
            .collect();
        let ends = &self.relationships[relationship];
        if let Some(replaced) = self.route(ends.many.table, ends.one.table, base) {
            for index in replaced.steps.iter() {
                active[*index] = false;
            }
        }
        active[relationship] = true;
        if active
            .iter()
            .zip(&self.relationships)
            .all(|(now, model)| *now == model.active)
        {
            return Activation::MODEL;
        }
        let mut activations = self.activations.borrow_mut();
        let position = activations
            .iter()
            .position(|known| *known.active == *active)
            .unwrap_or_else(|| {
                activations.push(ActiveRelationships {
                    active: active.into(),
                });
                activations.len() - 1
            });
        Activation(u32_from_usize(position + 1))
    }

    /// The relationships active under `activation`, which
    /// [`Model::activate`] made (0 is the model's own).
    fn is_active(&self, activation: Activation, relationship: usize) -> bool {
        if activation == Activation::MODEL {
            return self.relationships[relationship].active;
        }
        self.activations
            .borrow()
            .get(usize_from_u32(activation.0) - 1)
            .and_then(|set| set.active.get(relationship).copied())
            .unwrap_or(false)
    }

    /// The relationships from `from` to `to`, followed from the many side
    /// to the one side under `activation`; an empty route when the tables
    /// are the same, `None` when `to` is not reachable. Breadth-first, so
    /// the shortest route wins, as in [`crate::store::model_routes`].
    pub(crate) fn route(
        &self,
        from: TableIndex,
        to: TableIndex,
        activation: Activation,
    ) -> Option<Route> {
        let key = RouteKey {
            from,
            to,
            activation,
        };
        if let Some(known) = self.routes.borrow().known.get(&key) {
            return known.clone();
        }
        let found = self.search_route(from, to, activation);
        self.routes.borrow_mut().known.insert(key, found.clone());
        found
    }

    fn search_route(
        &self,
        from: TableIndex,
        to: TableIndex,
        activation: Activation,
    ) -> Option<Route> {
        let mut reached = vec![Reached {
            table: from,
            by: None,
        }];
        let mut next = 0;
        while let Some(&Reached { table, .. }) = reached.get(next) {
            if table == to {
                return Some(self.route_back(&reached, next));
            }
            let unreached: Vec<Reached> = self
                .relationships
                .iter()
                .enumerate()
                .filter(|(index, relationship)| {
                    relationship.many.table == table
                        && self.is_active(activation, *index)
                        && !reached
                            .iter()
                            .any(|entry| entry.table == relationship.one.table)
                })
                .map(|(index, relationship)| Reached {
                    table: relationship.one.table,
                    by: Some(index),
                })
                .collect();
            reached.extend(unreached);
            next += 1;
        }
        None
    }

    /// The route to entry `end` of a search, from its first entry.
    fn route_back(&self, reached: &[Reached], end: usize) -> Route {
        let mut steps = Vec::new();
        let mut step = end;
        while let Some(relationship) = reached[step].by {
            steps.push(relationship);
            let parent = self.relationships[relationship].many.table;
            step = reached
                .iter()
                .position(|entry| entry.table == parent)
                .unwrap_or(0);
        }
        steps.reverse();
        Route {
            steps: steps.into(),
        }
    }

    /// The row of the route's last table that `row` of its first table
    /// reaches: `Ok(None)` for the blank row of an unmatched key.
    pub(crate) fn follow(&self, route: &Route, row: u32) -> Result<Option<u32>, FormulaError> {
        let mut current = row;
        for &relationship in route.steps.iter() {
            match self.related_row(relationship, current)? {
                Some(matched) => current = matched,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }
}

/// How a scan reads one model column's rows: the cells of a worksheet
/// column, a stored table's column (`None` once the store no longer has
/// it), or a calculated column's values, one per data row.
pub(crate) enum ColumnRead<'s> {
    Sheet(ColumnCells<'s>),
    Stored(Option<&'s StoredColumn>),
    Calculated(Rc<[Value]>),
}

impl ColumnRead<'_> {
    /// The value of data row `row`; BLANK for the blank row.
    pub(crate) fn value(&self, row: u32) -> Value {
        match self {
            Self::Sheet(cells) => cells.value(row),
            Self::Stored(column) => column.map_or(Value::Blank, |found| found.value(row)),
            Self::Calculated(values) => computed_value(values, row),
        }
    }
}

/// Row `row` of a calculated column's `values`; BLANK past them.
fn computed_value(values: &[Value], row: u32) -> Value {
    values
        .get(usize_from_u32(row))
        .cloned()
        .unwrap_or(Value::Blank)
}

/// The cells of one worksheet column of a model table, with the sheet and
/// offsets that a scan of its rows would otherwise look up for every row.
pub(crate) struct ColumnCells<'s> {
    sheet: &'s SheetData,
    strings: &'s StringStorage,
    slots: &'s FormulaStore,
    /// The sheet row of data row 0.
    first_row: usize,
    /// The sheet column.
    column: usize,
    /// The table's data rows; others read as BLANK.
    rows: u32,
}

/// `value` in each of `rows` rows.
pub(crate) fn repeated(value: Value, rows: u32) -> Rc<[Value]> {
    (0..rows).map(|_| value.clone()).collect()
}

impl ColumnCells<'_> {
    /// The number data row `row` holds as a literal, read from its payload
    /// without building a value; `None` for every other cell, which
    /// [`ColumnCells::value`] reads. Always inlined: a fold calls it for
    /// every row, and the evaluator's second instance (for calculated
    /// columns) would otherwise leave it a call.
    #[inline(always)]
    pub(crate) fn literal_number(&self, row: u32) -> Option<f64> {
        if row >= self.rows {
            return None;
        }
        let line = self.first_row + usize_from_u32(row);
        if !self.sheet.cells.contains_cell(line, self.column) {
            return None;
        }
        match self.sheet.cells.loaded_source_at(line, self.column) {
            Some((KIND_NUMBER, payload)) => {
                Some(payload_num(payload)).filter(|number| number.is_finite())
            }
            _ => None,
        }
    }

    /// The settled value of data row `row`; BLANK for the blank row.
    pub(crate) fn value(&self, row: u32) -> Value {
        if row >= self.rows {
            return Value::Blank;
        }
        settled_cell_value(
            self.sheet,
            self.strings,
            self.first_row + usize_from_u32(row),
            self.column,
            self.slots,
        )
    }
}
