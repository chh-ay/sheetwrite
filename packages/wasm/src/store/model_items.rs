//! The item combinations a model pivot lists, as Excel's pivot table over
//! its data model lists them (#1446): every item of an axis field's table,
//! the blank item of a table that some key fails to match, and across
//! tables every combination. Each combination becomes a source row after
//! the base rows, so the pivot cache groups it like an item the base rows
//! reach; the layout then leaves out the items whose every measure is
//! BLANK (see `model_layout`).

use std::hash::{Hash, Hasher};
use std::num::NonZeroU32;

use rustc_hash::{FxHashSet, FxHasher};

use super::relationships::{KeyColumn, Relationship};
use super::CellStore;
use crate::data_model::{BLANK_KEY, KEY_ERROR, NO_MATCH};
use crate::eval::analysis::grouping::{key_part, KeyPart};
use crate::pivot::PivotDefinition;
use crate::types::Value;

/// Combinations past this many are not listed: the pivot then lists the
/// items its base rows reach, as before Excel's rule. Each combination is a
/// source row whose measures every update evaluates.
const MAX_ITEM_COMBINATIONS: usize = 1 << 15;

/// A model field as the item search reads it: its column and its table.
#[derive(Clone, Copy, Debug)]
pub(super) struct ItemField<'a> {
    pub(super) column: KeyColumn,
    pub(super) table: &'a str,
}

/// A relationship whose many-side rows the model source has already mapped
/// to one-side rows or markers, so the search reads its markers instead of
/// mapping the keys again.
#[derive(Clone, Copy, Debug)]
pub(super) struct MappedRelationship<'a> {
    pub(super) relationship: &'a Relationship,
    pub(super) rows: &'a [u32],
}

/// What the item search reads: the store, the base table, the model fields
/// and the relationships already mapped.
#[derive(Clone, Copy, Debug)]
pub(super) struct ItemSource<'a> {
    pub(super) store: &'a CellStore,
    pub(super) base: &'a str,
    pub(super) fields: &'a [ItemField<'a>],
    pub(super) mapped: &'a [MappedRelationship<'a>],
}

/// The combinations of a model pivot's items, one source row each.
#[derive(Debug)]
pub(super) struct ModelItems {
    /// For each model field, its position in a combination; `None` for a
    /// field off the axes and the report filters, which reads BLANK.
    positions: Vec<Option<usize>>,
    width: usize,
    /// The combinations, row-major, `width` values each.
    values: Vec<Value>,
    /// A hash of the combinations: a cache built with combinations of
    /// another digest must build again. 32 bits fit the padding `Pivot`
    /// already has, so keeping it costs a pivot no memory.
    pub(super) digest: NonZeroU32,
}

impl ModelItems {
    /// The number of combinations.
    pub(super) fn rows(&self) -> usize {
        crate::convert::div_floor(self.values.len(), self.width.max(1))
    }

    /// Field `field` of combination `row`.
    pub(super) fn value(&self, row: usize, field: usize) -> Value {
        self.positions
            .get(field)
            .copied()
            .flatten()
            .and_then(|position| self.values.get(row * self.width + position))
            .cloned()
            .unwrap_or(Value::Blank)
    }
}

/// The fields of one table that the axes or the report filters read, and
/// the distinct value tuples of its rows at them.
struct TableItems<'a> {
    table: &'a str,
    /// Model field indices.
    fields: Vec<usize>,
    /// Distinct tuples, row-major, `fields.len()` values each.
    tuples: Vec<Value>,
}

/// The item combinations of a pivot over `source`; `None` when the base
/// rows already reach every item Excel lists, or past
/// [`MAX_ITEM_COMBINATIONS`]. Only a pivot whose every value is a measure
/// lists items its rows do not reach: an aggregate of a column is BLANK
/// without rows.
pub(super) fn model_items(
    source: &ItemSource<'_>,
    definition: &PivotDefinition,
) -> Option<ModelItems> {
    let measures_only = !definition.values.is_empty()
        && definition
            .values
            .iter()
            .all(|value| value.measure.is_some());
    let mut axis: Vec<usize> = definition
        .rows
        .iter()
        .chain(&definition.columns)
        .copied()
        .collect();
    axis.dedup();
    if !measures_only || axis.is_empty() {
        return None;
    }
    let mut tables: Vec<TableItems<'_>> = Vec::new();
    let filters = definition.filters.iter().map(|filter| filter.field);
    for field in axis.iter().copied().chain(filters) {
        let table = source.fields.get(field)?.table;
        match tables.iter_mut().find(|items| items.table == table) {
            Some(items) if !items.fields.contains(&field) => items.fields.push(field),
            Some(_) => {}
            None => tables.push(TableItems {
                table,
                fields: vec![field],
                tuples: Vec::new(),
            }),
        }
    }
    let axis_tables = tables
        .iter()
        .filter(|items| items.fields.iter().any(|field| axis.contains(field)));
    if axis_tables.clone().count() == 1
        && axis_tables.clone().all(|items| items.table == source.base)
        && !has_blank_row(source, source.base)
    {
        return None;
    }
    let mut combinations = 1_usize;
    for items in &mut tables {
        items.tuples = table_tuples(source, &items.fields, items.table, definition)?;
        let count = crate::convert::div_floor(items.tuples.len(), items.fields.len());
        combinations = combinations.checked_mul(count)?;
        if combinations > MAX_ITEM_COMBINATIONS {
            return None;
        }
    }
    Some(cross_join(&tables, source.fields.len(), combinations))
}

/// The distinct tuples of `table`'s rows at `columns` (model field
/// indices) that pass the report filters on them, and the all-blank tuple
/// of the table's blank row when it has one. A tuple holding an error is
/// left out: its row is a key error, which the cache reports. A table with
/// only report filters keeps one passing tuple, which every combination
/// shares; `None` when none passes.
fn table_tuples(
    source: &ItemSource<'_>,
    columns: &[usize],
    table: &str,
    definition: &PivotDefinition,
) -> Option<Vec<Value>> {
    let only_filters = columns
        .iter()
        .all(|field| !definition.rows.contains(field) && !definition.columns.contains(field));
    let rows = source.fields.get(*columns.first()?)?.column.rows;
    let mut seen: FxHashSet<Vec<KeyPart>> = FxHashSet::default();
    let mut keys: Vec<KeyPart> = Vec::with_capacity(columns.len());
    let mut tuples = Vec::new();
    let mut folded = String::new();
    let blank_row = has_blank_row(source, table).then_some(None);
    for row in (0..rows).map(Some).chain(blank_row) {
        // A repeated tuple costs its keys only.
        if !row_keys(source, columns, row, &mut keys) || seen.contains(keys.as_slice()) {
            continue;
        }
        seen.insert(keys.clone());
        let tuple: Vec<Value> = columns
            .iter()
            .map(|&field| cell_value(source, field, row))
            .collect();
        let passes = definition.filters.iter().all(|filter| {
            columns
                .iter()
                .position(|&field| field == filter.field)
                .is_none_or(|position| filter.keeps(&tuple[position], &mut folded))
        });
        if passes {
            tuples.extend(tuple);
            if only_filters {
                break;
            }
        }
    }
    (!tuples.is_empty()).then_some(tuples)
}

/// Field `field` of data row `row`, or BLANK for the blank row (`None`).
fn cell_value(source: &ItemSource<'_>, field: usize, row: Option<u32>) -> Value {
    row.map_or(Value::Blank, |found| {
        source.store.key_value(source.fields[field].column, found)
    })
}

/// Fills `keys` with the group keys of `row` at `columns`; `false` when one
/// holds an error, which no item lists.
fn row_keys(
    source: &ItemSource<'_>,
    columns: &[usize],
    row: Option<u32>,
    keys: &mut Vec<KeyPart>,
) -> bool {
    keys.clear();
    for &field in columns {
        match key_part(&cell_value(source, field, row)) {
            Ok(key) => keys.push(key),
            Err(_) => return false,
        }
    }
    true
}

/// Every combination of one tuple per table, the first table's tuples
/// varying slowest.
fn cross_join(tables: &[TableItems<'_>], field_count: usize, combinations: usize) -> ModelItems {
    let mut positions = vec![None; field_count];
    let mut width = 0;
    for items in tables {
        for &field in &items.fields {
            positions[field] = Some(width);
            width += 1;
        }
    }
    let mut values = Vec::with_capacity(combinations * width);
    for combination in 0..combinations {
        let mut rest = combination;
        let mut row = Vec::with_capacity(width);
        for items in tables.iter().rev() {
            let span = items.fields.len();
            let count = crate::convert::div_floor(items.tuples.len(), span);
            let tuple = crate::convert::rem_floor(rest, count);
            rest = crate::convert::div_floor(rest, count);
            row.push(&items.tuples[tuple * span..(tuple + 1) * span]);
        }
        values.extend(row.iter().rev().flat_map(|tuple| tuple.iter().cloned()));
    }
    let mut hasher = FxHasher::default();
    positions.hash(&mut hasher);
    for value in &values {
        key_part(value).ok().hash(&mut hasher);
    }
    // The high half: Fx mixes its input into the high bits.
    let [first, second, third, fourth, ..] = hasher.finish().to_be_bytes();
    let digest = NonZeroU32::new(u32::from_be_bytes([first, second, third, fourth]))
        .unwrap_or(NonZeroU32::MIN);
    ModelItems {
        positions,
        width,
        values,
        digest,
    }
}

/// Whether a key of a relationship into `table`, active or not, matches
/// no row of it, so `table` has the blank row that DAX relates such keys
/// to and Excel lists as "(blank)". A relationship the model source has
/// mapped is read from its map; any other is mapped here.
fn has_blank_row(source: &ItemSource<'_>, table: &str) -> bool {
    let unmatched = |rows: &[u32]| {
        rows.iter()
            .any(|&row| matches!(row, NO_MATCH | BLANK_KEY | KEY_ERROR))
    };
    source
        .store
        .relationships
        .as_deref()
        .into_iter()
        .flatten()
        .filter(|relationship| !relationship.is_measure() && relationship.to.table == table)
        .any(|relationship| {
            match source
                .mapped
                .iter()
                .find(|mapped| std::ptr::eq(mapped.relationship, relationship))
            {
                Some(mapped) => unmatched(mapped.rows),
                None => source
                    .store
                    .relationship_rows(relationship)
                    .is_ok_and(|mapping| unmatched(&mapping.rows)),
            }
        })
}
