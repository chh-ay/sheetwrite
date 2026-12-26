//! The one builder of `setPivots` payloads in the tests.

use super::*;

/// A label filter with number operands: `(field, op, first, second)`.
pub(in crate::store) type NumberLabelFilter = (usize, u32, f64, f64);

/// A value filter on the first value field: `(field, op, first)`.
pub(in crate::store) type FirstValueFilter = (usize, u32, f64);

/// One pivot in the `setPivots` wire layout (see `CellStore::set_pivots`),
/// the one builder of that layout in the tests. The source is a range from A1
/// of sheet `source` whose row 0 holds the field headers, or `model`. Every
/// value field reads `value_field` without a custom name, unless `measures`
/// lists measures.
pub(in crate::store) struct PivotPayload<'a> {
    /// Index of the pivot id in the strings sent alongside.
    pub(in crate::store) id: u32,
    pub(in crate::store) source: u32,
    pub(in crate::store) last_row: usize,
    pub(in crate::store) last_col: usize,
    /// A Data Model source instead of the range.
    pub(in crate::store) model: Option<ModelSource<'a>>,
    pub(in crate::store) anchor: (u32, u32),
    pub(in crate::store) rows: &'a [usize],
    pub(in crate::store) columns: &'a [usize],
    /// The string slots of measure ids, one value field each, in place of
    /// `aggregations`.
    pub(in crate::store) measures: &'a [usize],
    pub(in crate::store) value_field: usize,
    /// One value field per aggregation.
    pub(in crate::store) aggregations: &'a [u32],
    /// Number keep-lists per field; an empty one is a filter at "(All)".
    pub(in crate::store) filters: &'a [KeepList<'a>],
    /// All numbers but these, per field.
    pub(in crate::store) left_out: &'a [KeepList<'a>],
    /// Text keep-lists per field, as string slots; sent after `filters`.
    pub(in crate::store) text_filters: &'a [KeepList<'a>],
    /// Row fields sorted descending; the rest sort ascending.
    pub(in crate::store) descending_rows: &'a [usize],
    pub(in crate::store) flags: u32,
    pub(in crate::store) label_filters: &'a [NumberLabelFilter],
    pub(in crate::store) value_filters: &'a [FirstValueFilter],
    /// The groups, calculated fields, Show Values As and value sorts, as
    /// wire numbers.
    pub(in crate::store) calculations: &'a [f64],
    /// Date filters: `(field, first day, last day)`.
    pub(in crate::store) date_filters: &'a [DateRange],
    /// Each row level's option bits; empty takes them from `flags`.
    pub(in crate::store) row_levels: &'a [u32],
    /// Σ Values on the rows, at this position among the row fields.
    pub(in crate::store) values_on_rows: Option<usize>,
    /// String slots of the empty-cell and error captions, or `NO_NAME`.
    pub(in crate::store) captions: [f64; 2],
    /// The collapsed items in the wire layout, their count first; empty for none.
    pub(in crate::store) collapsed: &'a [f64],
    /// The manual item orders in the wire layout, their count first; empty for none.
    pub(in crate::store) item_orders: &'a [f64],
}

/// A date filter on the wire: `(field, first day, last day)`.
pub(in crate::store) type DateRange = (usize, f64, f64);
/// A keep-list of numbers on one field.
pub(in crate::store) type KeepList<'a> = (usize, &'a [f64]);
/// No groups, calculated fields, Show Values As or value sorts.
const NO_CALCULATIONS: [f64; 4] = [0.0; 4];

/// A Data Model pivot source: the base table's string slot and each field's
/// `(table, column)` string slots.
#[derive(Clone, Copy)]
pub(in crate::store) struct ModelSource<'a> {
    pub(in crate::store) table: usize,
    pub(in crate::store) fields: &'a [(usize, usize)],
}

impl Default for PivotPayload<'_> {
    fn default() -> Self {
        Self {
            id: 0,
            source: 0,
            last_row: 0,
            last_col: 0,
            model: None,
            anchor: (0, 0),
            rows: &[],
            columns: &[],
            measures: &[],
            value_field: 0,
            aggregations: &[],
            filters: &[],
            left_out: &[],
            text_filters: &[],
            descending_rows: &[],
            flags: ROW_TOTALS | COLUMN_TOTALS,
            label_filters: &[],
            value_filters: &[],
            calculations: &NO_CALCULATIONS,
            date_filters: &[],
            row_levels: &[],
            values_on_rows: None,
            captions: [NO_NAME; 2],
            collapsed: &[],
            item_orders: &[],
        }
    }
}

impl PivotPayload<'_> {
    pub(in crate::store) fn numbers(&self) -> Vec<f64> {
        let mut numbers = vec![f64::from(self.id)];
        match self.model {
            None => numbers.extend([
                SOURCE_RANGE,
                f64::from(self.source),
                0.0,
                0.0,
                self.last_row as f64,
                self.last_col as f64,
            ]),
            Some(model) => {
                numbers.extend([SOURCE_MODEL, model.table as f64, model.fields.len() as f64]);
                for &(table, column) in model.fields {
                    numbers.extend([table as f64, column as f64]);
                }
            }
        }
        numbers.extend([f64::from(self.anchor.0), f64::from(self.anchor.1)]);

        for fields in [self.rows, self.columns] {
            numbers.push(fields.len() as f64);
            numbers.extend(fields.iter().map(|&field| field as f64));
        }

        if self.measures.is_empty() {
            numbers.push(self.aggregations.len() as f64);
            for &aggregation in self.aggregations {
                numbers.extend([self.value_field as f64, f64::from(aggregation), NO_NAME]);
            }
        } else {
            numbers.push(self.measures.len() as f64);
            for &slot in self.measures {
                numbers.extend([slot as f64, MEASURE_VALUE, NO_NAME]);
            }
        }

        self.push_filters(&mut numbers);

        numbers.push(self.descending_rows.len() as f64);
        for &field in self.descending_rows {
            numbers.extend([SORT_ROWS, field as f64, DESCENDING]);
        }

        numbers.push(f64::from(self.flags & (ROW_TOTALS | COLUMN_TOTALS)));

        numbers.push(self.label_filters.len() as f64);
        for &(field, op, first, second) in self.label_filters {
            numbers.extend([field as f64, f64::from(op), FILTER_NUMBER, first]);
            numbers.extend([FILTER_NUMBER, second]);
        }

        numbers.push(self.value_filters.len() as f64);
        for &(field, op, first) in self.value_filters {
            numbers.extend([field as f64, 0.0, f64::from(op), first, 0.0]);
        }
        numbers.extend(self.calculations);
        numbers.push(self.date_filters.len() as f64);
        for &(field, start, end) in self.date_filters {
            numbers.extend([field as f64, start, end]);
        }
        self.push_output_options(&mut numbers);
        numbers
    }

    fn push_filters(&self, numbers: &mut Vec<f64>) {
        let lists: Vec<_> = (self
            .filters
            .iter()
            .map(|list| (CHOICE_ONLY, FILTER_NUMBER, list)))
        .chain(
            self.left_out
                .iter()
                .map(|list| (CHOICE_ALL_BUT, FILTER_NUMBER, list)),
        )
        .chain(
            self.text_filters
                .iter()
                .map(|list| (CHOICE_ONLY, FILTER_TEXT, list)),
        )
        .collect();
        numbers.push(lists.len() as f64);
        for (choice, kind, &(field, items)) in lists {
            let is_all = choice == CHOICE_ONLY && items.is_empty();
            let sent = if is_all { CHOICE_ALL } else { choice };
            numbers.extend([field as f64, sent, items.len() as f64]);
            numbers.extend(items.iter().flat_map(|&value| [kind, value]));
        }
    }

    /// The output options: the levels `flags` or `row_levels` name, the
    /// captions, no custom names, the collapsed items and the item orders.
    fn push_output_options(&self, numbers: &mut Vec<f64>) {
        let level = level_bits(self.flags);
        let output_flags = OUTPUT_FIELD_HEADERS
            | OUTPUT_REPORT_FILTER_ROWS
            | if self.values_on_rows.is_some() {
                OUTPUT_VALUES_ON_ROWS
            } else {
                0
            };
        let position = self.values_on_rows.unwrap_or(VALUES_INNERMOST);
        numbers.extend([
            f64::from(output_flags),
            position as f64,
            f64::from(level & LEVEL_TABULAR),
        ]);
        numbers.extend(self.captions);
        numbers.extend([NO_NAME, NO_NAME]);
        if self.row_levels.is_empty() {
            numbers.extend(self.rows.iter().map(|_| f64::from(level)));
        } else {
            numbers.extend(self.row_levels.iter().map(|&bits| f64::from(bits)));
        }
        numbers.extend(self.columns.iter().map(|_| f64::from(level)));
        numbers.extend([0.0, 0.0]);
        for list in [self.collapsed, self.item_orders] {
            if list.is_empty() {
                numbers.push(0.0);
            } else {
                numbers.extend(list);
            }
        }
    }
}

/// The option bits of every level of a pivot with the test-only `flags`:
/// compact form with subtotals on top, or tabular form, with or without
/// subtotals.
const fn level_bits(flags: u32) -> u32 {
    let form = if flags & TABULAR != 0 {
        LEVEL_TABULAR
    } else {
        LEVEL_SUBTOTAL_TOP
    };
    form | if flags & SUBTOTALS != 0 {
        LEVEL_SUBTOTAL
    } else {
        0
    }
}
