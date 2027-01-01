//! This reads a lookup-flattened model without copying columns. Relationships are followed from the
//! many side to the one side: each hop that a field uses builds a sorted key index, maps every
//! parent row through it and frees it. The maps live only as long as the source.

use std::rc::Rc;

use rustc_hash::FxHashSet;

use super::model_items::{model_items, ItemField, ItemSource, MappedRelationship, ModelItems};
use super::pivots::source::SourceRect;
use super::pivots::PivotOutput;
use super::relationships::{
    ColumnRef, KeyColumn, Relationship, RelationshipError, RelationshipRows,
};
use super::CellStore;
use crate::convert::usize_from_u32;
use crate::data_model::{BLANK_KEY, KEY_ERROR, NO_MATCH};
use crate::dax::model::{repeated, Model};
use crate::families::{is_resident, Module};
use crate::pivot::PivotDefinition;
use crate::tables::Table;
use crate::types::{FormulaError, Value};

/// A hop holds, for each row of the table of route `parent`, the matched row of this route's table
/// or a marker. It is built in one pass over the parent's keys, so reads index a flat array in row
/// order.
struct Hop {
    parent: usize,
    from: KeyColumn,
    rows: Vec<u32>,
}

#[derive(Debug)]
pub(super) enum FieldColumn {
    Cells(KeyColumn),
    /// One value per row of the field's table.
    Calculated(Rc<[Value]>),
}

impl FieldColumn {
    pub(super) fn value(&self, store: &CellStore, row: u32) -> Value {
        match self {
            Self::Cells(column) => store.key_value(*column, row),
            Self::Calculated(values) => values[usize_from_u32(row)].clone(),
        }
    }
}

struct Field<'a> {
    column: FieldColumn,
    name: &'a str,
    route: usize,
    rows: u32,
}

/// There is one row per base row, then one per item combination. An unmatched or blank key gives a
/// blank field; a many-side key error gives that error, as a lookup-flattened column would.
pub(super) struct ModelSource<'a> {
    store: &'a CellStore,
    base: &'a str,
    routes: Vec<Route<'a>>,
    fields: Vec<Field<'a>>,
    /// The base table and tables that no field reads have none.
    hops: Vec<Option<Hop>>,
    pub(super) dependencies: Box<[SourceRect]>,
    base_rows: usize,
    item_rows: usize,
    /// They are there once listed (see [`Self::list_items`]).
    items: Option<ModelItems>,
    /// Any edit of any table may change a calculated column.
    pub(super) reads_calculated: bool,
}

impl<'a> ModelSource<'a> {
    /// The source has no item combinations until [`Self::list_items`] or [`Self::keep_item_rows`].
    pub(super) fn build(
        store: &'a CellStore,
        base: &'a str,
        columns: &'a [ColumnRef],
    ) -> Result<Self, FormulaError> {
        let routes = model_routes(store, base);

        let base_rows = model_table_rows(store, base).ok_or(FormulaError::Ref)?;
        // Stored tables never change, so only workbook tables are dependencies.
        let mut dependencies: Vec<SourceRect> = store
            .table_by_id(base)
            .map(SourceRect::table)
            .into_iter()
            .collect();
        let mut hops: Vec<Option<Hop>> = routes.iter().map(|_| None).collect();
        let mut fields = Vec::with_capacity(columns.len());
        for column in columns {
            let route = routes
                .iter()
                .position(|route| route.0 == column.table)
                .ok_or(FormulaError::Ref)?;
            fields.push(model_field(store, column, route)?);

            let mut step = route;
            while let (Some(relationship), None) = (routes[step].2, &hops[step]) {
                dependencies.extend(
                    store
                        .table_by_id(&relationship.to.table)
                        .map(SourceRect::table),
                );
                let RelationshipRows { rows, from } =
                    store.relationship_rows(relationship).map_err(model_error)?;
                hops[step] = Some(Hop {
                    parent: routes[step].1,
                    from,
                    rows,
                });
                step = routes[step].1;
            }
        }

        let reads_calculated = fields
            .iter()
            .any(|field| matches!(field.column, FieldColumn::Calculated(_)));
        // A calculated column may read any table.
        let any_table = reads_calculated
            .then(|| store.bindings.tables.iter())
            .into_iter()
            .flatten();
        for (_, table) in any_table {
            let rect = SourceRect::table(table);
            if !dependencies.contains(&rect) {
                dependencies.push(rect);
            }
        }
        Ok(Self {
            store,
            base,
            routes,
            fields,
            hops,
            dependencies: dependencies.into(),
            base_rows: usize_from_u32(base_rows),
            item_rows: 0,
            items: None,
            reads_calculated,
        })
    }

    /// Lists the combinations that Excel lists for `definition`, which the base rows may not reach
    /// (see `model_items`).
    pub(super) fn list_items(&mut self, definition: &PivotDefinition) {
        let item_fields: Vec<ItemField<'_>> = self
            .fields
            .iter()
            .map(|field| ItemField {
                column: &field.column,
                table: self.routes[field.route].0,
                rows: field.rows,
            })
            .collect();
        let mapped: Vec<MappedRelationship<'_>> = self
            .routes
            .iter()
            .zip(&self.hops)
            .filter_map(|(route, hop)| {
                Some(MappedRelationship {
                    relationship: route.2?,
                    rows: &hop.as_ref()?.rows,
                })
            })
            .collect();
        let source = ItemSource {
            store: self.store,
            base: self.base,
            fields: &item_fields,
            mapped: &mapped,
        };
        let items = model_items(&source, definition);
        self.item_rows = items.as_ref().map_or(0, ModelItems::rows);
        self.items = items;
    }

    /// Keeps the rows without their values until [`Self::list_items`].
    pub(super) const fn keep_item_rows(&mut self, rows: usize) {
        self.item_rows = rows;
    }

    /// Whether an edit of base rows can change the item combinations only by moving a row to other
    /// items. A key of a relationship that this source does not follow, such as an inactive one,
    /// decides a table's blank item without moving any row.
    pub(super) fn items_follow_rows(&self) -> bool {
        let relationships = self
            .store
            .relationships
            .as_deref()
            .map_or(&[][..], Vec::as_slice);
        let field_table = |table: &str| {
            self.fields
                .iter()
                .any(|field| self.routes[field.route].0 == table)
        };
        let followed = |relationship: &Relationship| {
            self.routes.iter().zip(&self.hops).any(|(route, hop)| {
                hop.is_some()
                    && route
                        .2
                        .is_some_and(|mapped| std::ptr::eq(mapped, relationship))
            })
        };
        relationships
            .iter()
            .filter(|relationship| {
                !relationship.is_measure()
                    && relationship.from.table == self.base
                    && field_table(&relationship.to.table)
            })
            .all(followed)
    }

    pub(super) const fn item_rows(&self) -> usize {
        self.item_rows
    }

    pub(super) const fn rows_with_values(&self) -> usize {
        match self.items {
            Some(_) => self.base_rows + self.item_rows,
            None => self.base_rows,
        }
    }

    pub(super) const fn width(&self) -> usize {
        self.fields.len()
    }

    pub(super) fn header(&self, field: usize) -> Value {
        self.fields
            .get(field)
            .map_or(Value::Blank, |found| Value::text(found.name))
    }

    pub(super) fn value(&self, row: usize, field: usize) -> Value {
        if let Some(item) = row.checked_sub(self.base_rows) {
            return self
                .items
                .as_ref()
                .map_or(Value::Blank, |items| items.value(item, field));
        }
        let Some(field_info) = self.fields.get(field) else {
            return Value::Error(FormulaError::Ref);
        };
        match self.row_in(field_info.route, row as u32) {
            Ok(matched) => field_info.column.value(self.store, matched),
            Err(value) => value,
        }
    }

    /// The error is the value the field shows instead: blank for no match, or the key error.
    fn row_in(&self, route: usize, row: u32) -> Result<u32, Value> {
        let Some(hop) = &self.hops[route] else {
            return Ok(row);
        };

        let parent_row = self.row_in(hop.parent, row)?;
        match hop.rows[parent_row as usize] {
            NO_MATCH | BLANK_KEY => Err(Value::Blank),
            KEY_ERROR => Err(self.store.key_value(hop.from, parent_row)),
            matched => Ok(matched),
        }
    }
}
fn data_rows(table: &Table) -> u32 {
    let first_row = table.row_start + u32::from(table.header_row);
    (table.row_end + 1 - u32::from(table.totals_row)).saturating_sub(first_row)
}

fn model_table_rows(store: &CellStore, id: &str) -> Option<u32> {
    store
        .table_by_id(id)
        .map(data_rows)
        .or_else(|| store.stored_table(id).map(|(_, table)| table.rows))
}

/// The field is a column of a workbook or stored table, or else a calculated column of the model.
fn model_field<'a>(
    store: &'a CellStore,
    column: &ColumnRef,
    route: usize,
) -> Result<Field<'a>, FormulaError> {
    let rows = model_table_rows(store, &column.table).ok_or(FormulaError::Ref)?;
    if let Some(table) = store.table_by_id(&column.table) {
        if let Some(definition) = table.columns.iter().find(|field| field.id == column.column) {
            return Ok(Field {
                column: FieldColumn::Cells(KeyColumn::at(table, definition)),
                name: &definition.name,
                route,
                rows,
            });
        }
    } else if let Some((_, stored)) = store.stored_table(&column.table) {
        if let Some((_, definition)) = stored.column_by_id(&column.column) {
            return Ok(Field {
                column: FieldColumn::Cells(store.key_column(column).map_err(model_error)?),
                name: &definition.id,
                route,
                rows,
            });
        }
    }
    let record = store
        .relationships
        .as_deref()
        .into_iter()
        .flatten()
        .find(|record| {
            record.is_calculated_column()
                && record.id == column.column
                && record.from.table == column.table
        })
        .ok_or(FormulaError::Ref)?;
    Ok(Field {
        column: FieldColumn::Calculated(calculated_values(store, column, rows)),
        name: &record.to.column,
        route,
        rows,
    })
}

/// Gives `#GETTING_DATA` while the DAX family loads, whose arrival recomputes model pivots.
fn calculated_values(store: &CellStore, column: &ColumnRef, rows: u32) -> Rc<[Value]> {
    if !is_resident(Module::Dax) {
        return repeated(Value::Error(FormulaError::Loading), rows);
    }
    calculated_values_family(store, column, rows)
}

#[inline(never)]
fn calculated_values_family(store: &CellStore, column: &ColumnRef, rows: u32) -> Rc<[Value]> {
    let relationships = store
        .relationships
        .as_deref()
        .map_or(&[][..], Vec::as_slice);
    let model = Model::build(store, relationships);
    model
        .column_by_ref(column)
        .and_then(|found| model.calculated_values(found))
        .unwrap_or_else(|| repeated(Value::Error(FormulaError::Ref), rows))
}

impl CellStore {
    /// The XLSX export writes these values into Excel's model. `position` counts the calculated
    /// columns in the order `setRelationships` received them. Another position has no cells; each
    /// row is `#GETTING_DATA` while the DAX family loads.
    pub(super) fn calculated_column_output(&self, position: usize) -> PivotOutput {
        let mut output = PivotOutput::default();
        let Some(record) = self
            .relationships
            .as_deref()
            .into_iter()
            .flatten()
            .filter(|candidate| candidate.is_calculated_column())
            .nth(position)
        else {
            return output;
        };
        let Some(rows) = model_table_rows(self, &record.from.table) else {
            return output;
        };
        let column = ColumnRef {
            table: record.from.table.clone(),
            column: record.id.clone(),
        };
        for value in calculated_values(self, &column, rows).iter() {
            output.push(value);
        }
        output
    }
}

/// Equal values list once, 0 and -0 as one.
#[derive(Hash, Eq, PartialEq)]
enum ItemKey {
    Blank,
    Number(u64),
    Bool(bool),
    Text(Rc<str>),
    Error(FormulaError),
}

/// A filter on a model field lists these items: first seen first, at most `limit`. A column the
/// model does not hold has none.
pub(super) fn model_column_items(
    store: &CellStore,
    column: &ColumnRef,
    limit: usize,
) -> PivotOutput {
    let mut output = PivotOutput::default();
    let Ok(field) = model_field(store, column, 0) else {
        return output;
    };
    let mut seen = FxHashSet::default();
    for row in 0..field.rows {
        if seen.len() >= limit {
            break;
        }
        let value = field.column.value(store, row);
        let key = match &value {
            Value::Blank => ItemKey::Blank,
            // Adding 0 turns -0 into 0, so the two list once.
            Value::Number(number) => ItemKey::Number((number + 0.0).to_bits()),
            Value::Bool(flag) => ItemKey::Bool(*flag),
            Value::Text(text) => ItemKey::Text(Rc::clone(text)),
            Value::Error(error) => ItemKey::Error(*error),
        };
        if seen.insert(key) {
            output.push(&value);
        }
    }
    output
}

pub(crate) const fn model_error(error: RelationshipError) -> FormulaError {
    match error {
        RelationshipError::MissingTable | RelationshipError::MissingColumn => FormulaError::Ref,
        RelationshipError::Keys(_) => FormulaError::Value,
    }
}

/// A table's ID, the route it is reached from, and the relationship of that last hop (`None` for
/// the base).
pub(super) type Route<'a> = (&'a str, usize, Option<&'a Relationship>);

/// Searches breadth-first over active many-to-one relationships. Each reachable table gets one
/// route, the first the search finds, even where two paths lead to it.
pub(super) fn model_routes<'a>(store: &'a CellStore, base: &'a str) -> Vec<Route<'a>> {
    let relationships = store
        .relationships
        .as_deref()
        .map_or(&[][..], Vec::as_slice);
    let mut routes = vec![(base, 0, None)];
    let mut next = 0;
    while next < routes.len() {
        for relationship in relationships {
            let to = relationship.to.table.as_str();
            if relationship.is_link()
                && relationship.active
                && relationship.from.table == routes[next].0
                && !routes.iter().any(|route| route.0 == to)
            {
                routes.push((to, next, Some(relationship)));
            }
        }
        next += 1;
    }
    routes
}
