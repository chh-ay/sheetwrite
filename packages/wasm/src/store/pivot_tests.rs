//! Pivot table tests for the store, through the `setPivots` wire format. Like
//! the store's other `*_tests.rs` files, coverage leaves this file out.

use super::pivots::STATUS_STRIDE;
use super::*;

// Wire codes of `setPivots` (see `CellStore::set_pivots`), pinned here so the
// tests fail when the format changes.
const SOURCE_RANGE: f64 = 0.0;
const FILTER_NUMBER: f64 = 1.0;
const SORT_ROWS: f64 = 0.0;
const DESCENDING: f64 = 1.0;
const NO_NAME: f64 = -1.0;
const ROW_TOTALS: u32 = 1;
const COLUMN_TOTALS: u32 = 1 << 1;
/// Test-only flags, sent as each level's options: subtotals on every
/// level, and tabular rather than compact form.
const SUBTOTALS: u32 = 1 << 2;
const TABULAR: u32 = 1 << 3;

/// Wire bits of one axis level (see `LevelOptions::from_bits`).
const LEVEL_OUTLINE: u32 = 1;
const LEVEL_TABULAR: u32 = 2;
const LEVEL_SUBTOTAL: u32 = 1 << 2;
const LEVEL_SUBTOTAL_TOP: u32 = 1 << 3;
const LEVEL_REPEAT_LABELS: u32 = 1 << 4;
const LEVEL_BLANK_AFTER: u32 = 1 << 5;
/// Bits of the output options' flags.
const OUTPUT_VALUES_ON_ROWS: u32 = 1;
const OUTPUT_FIELD_HEADERS: u32 = 1 << 1;
/// A worksheet pivot's report filter rows.
const OUTPUT_REPORT_FILTER_ROWS: u32 = 1 << 2;
/// A Σ Values position past every field: innermost.
const VALUES_INNERMOST: usize = u16::MAX as usize;

/// Aggregation codes of a value field.
pub(super) const SUM: u32 = 0;
const COUNT: u32 = 1;
const AVERAGE: u32 = 2;
const MIN: u32 = 3;
const MAX: u32 = 4;
const COUNTA: u32 = 5;
const DISTINCT_COUNT: u32 = 6;
const PRODUCT: u32 = 8;
const STDEV: u32 = 9;
const STDEVP: u32 = 10;
const VAR: u32 = 11;
const VARP: u32 = 12;

// Slots of one `pivotStatus` record.
const STATUS_ERROR: usize = 0;
const STATUS_ANCHOR: std::ops::Range<usize> = 1..3;
const STATUS_ROWS: usize = 3;
const STATUS_COLS: usize = 4;
const STATUS_HEADER_ROWS: usize = 5;

/// The fixture's source fields.
const REGION: usize = 0;
const QUARTER: usize = 1;
const SALES: usize = 2;

/// Fixture sizes for work counts: an edit that costs the same on both proves
/// its work does not grow with the source.
const WORK_FIXTURE_ROWS: [usize; 2] = [60, 600];

/// A label filter with number operands: `(field, op, first, second)`.
pub(super) type NumberLabelFilter = (usize, u32, f64, f64);

/// A value filter on the first value field: `(field, op, first)`.
pub(super) type FirstValueFilter = (usize, u32, f64);

/// One pivot in the `setPivots` wire layout: `[id, sourceKind, sourceSheet,
/// r0, c0, r1, c1, anchorRow, anchorCol, nRows, ...rowFields, nCols,
/// ...colFields, nValues, ...(field, aggregation, name), nFilters,
/// ...(field, nValues, ...(kind, value)), nSort, ...(axis, field,
/// descending), flags, nLabelFilters, ...(field, op, kind, value, kind,
/// value), nValueFilters, ...(field, slot, op, first, second), calculations,
/// nDateFilters, ...(field, start, end), ...output options]`. The source is a
/// range from A1 whose row 0 holds the field headers; every value field reads
/// `value_field` without a custom name.
pub(super) struct PivotPayload<'a> {
    /// Index of the pivot id in the strings sent alongside.
    pub(super) id: u32,
    pub(super) source: usize,
    pub(super) last_row: usize,
    pub(super) last_col: usize,
    pub(super) anchor: (u32, u32),
    pub(super) rows: &'a [usize],
    pub(super) columns: &'a [usize],
    pub(super) value_field: usize,
    /// One value field per aggregation.
    pub(super) aggregations: &'a [u32],
    /// Number keep-lists per field.
    pub(super) filters: &'a [(usize, &'a [f64])],
    /// Row fields sorted descending; the rest sort ascending.
    pub(super) descending_rows: &'a [usize],
    pub(super) flags: u32,
    /// Label filters with number operands.
    pub(super) label_filters: &'a [NumberLabelFilter],
    /// Value filters on the first value field.
    pub(super) value_filters: &'a [FirstValueFilter],
    /// The groups, calculated fields, Show Values As and value sorts, as
    /// wire numbers.
    pub(super) calculations: &'a [f64],
    /// Date filters: `(field, first day, last day)`.
    pub(super) date_filters: &'a [DateRange],
    /// Each row level's option bits; empty takes them from `flags`.
    pub(super) row_levels: &'a [u32],
    /// Σ Values on the rows, at this position among the row fields.
    pub(super) values_on_rows: Option<usize>,
    /// String slots of the empty-cell and error captions, or `NO_NAME`.
    pub(super) captions: [f64; 2],
    /// The collapsed items in the wire layout, their count first; empty for none.
    pub(super) collapsed: &'a [f64],
    /// The manual item orders in the wire layout, their count first; empty for none.
    pub(super) item_orders: &'a [f64],
}

/// A date filter on the wire: `(field, first day, last day)`.
pub(super) type DateRange = (usize, f64, f64);
/// A keep-list of numbers on one field.
pub(super) type KeepList<'a> = (usize, &'a [f64]);
/// No groups, calculated fields, Show Values As or value sorts.
const NO_CALCULATIONS: [f64; 4] = [0.0; 4];

impl Default for PivotPayload<'_> {
    fn default() -> Self {
        Self {
            id: 0,
            source: 0,
            last_row: 0,
            last_col: 0,
            anchor: (0, 0),
            rows: &[],
            columns: &[],
            value_field: 0,
            aggregations: &[],
            filters: &[],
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
    pub(super) fn numbers(&self) -> Vec<f64> {
        let mut numbers = vec![
            f64::from(self.id),
            SOURCE_RANGE,
            self.source as f64,
            0.0,
            0.0,
            self.last_row as f64,
            self.last_col as f64,
            f64::from(self.anchor.0),
            f64::from(self.anchor.1),
        ];

        for fields in [self.rows, self.columns] {
            numbers.push(fields.len() as f64);
            numbers.extend(fields.iter().map(|&field| field as f64));
        }

        numbers.push(self.aggregations.len() as f64);
        for &aggregation in self.aggregations {
            numbers.extend([self.value_field as f64, f64::from(aggregation), NO_NAME]);
        }

        numbers.push(self.filters.len() as f64);
        for &(field, keep) in self.filters {
            numbers.extend([field as f64, keep.len() as f64]);
            for &value in keep {
                numbers.extend([FILTER_NUMBER, value]);
            }
        }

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

/// The wire output options of a pivot with `rows` and `columns` fields and
/// the test-only `flags`, for tests that build the rest of the payload.
pub(super) fn output_options(rows: usize, columns: usize, flags: u32) -> Vec<f64> {
    let level = f64::from(level_bits(flags));
    let mut numbers = vec![
        f64::from(OUTPUT_FIELD_HEADERS | OUTPUT_REPORT_FILTER_ROWS),
        f64::from(u16::MAX),
        f64::from(level_bits(flags) & LEVEL_TABULAR),
        NO_NAME,
        NO_NAME,
        NO_NAME,
        NO_NAME,
    ];
    numbers.extend(std::iter::repeat_n(level, rows + columns));
    // No field names, item names, collapsed items or item orders.
    numbers.extend([0.0; 4]);
    numbers
}

/// The fixture pivot: regions down, quarters across and one sales value field
/// per aggregation, over `rows` data rows of `source`.
fn fixture_pivot(source: usize, rows: usize, aggregations: &[u32]) -> PivotPayload<'_> {
    PivotPayload {
        source,
        last_row: rows,
        last_col: SALES,
        rows: &[REGION],
        columns: &[QUARTER],
        value_field: SALES,
        aggregations,
        ..PivotPayload::default()
    }
}

/// A store whose `source` sheet holds `rows` data rows (row `r` is in region
/// `r % 2` and quarter `r % 3` and sells `r`), and an empty `output` sheet.
fn fixture(rows: usize) -> (CellStore, usize, usize) {
    let mut store = CellStore::new();
    let source = store.add_sheet(3, rows + 1);
    let output = store.add_sheet(32, rows + 10);

    for (col, header) in ["Region", "Quarter", "Sales"].iter().enumerate() {
        store.set_string(source, 0, col, header, 0);
    }
    for row in 1..=rows {
        store.set_number(source, row, REGION, (row % 2) as f64, 0);
        store.set_number(source, row, QUARTER, (row % 3) as f64, 0);
        store.set_number(source, row, SALES, row as f64, 0);
    }
    store.commit_sources();

    (store, source, output)
}

/// Installs the fixture pivot at A1 of `output` and requires its output.
fn install(store: &mut CellStore, source: usize, output: usize, rows: usize, aggregations: &[u32]) {
    let payload = fixture_pivot(source, rows, aggregations).numbers();
    assert!(
        store.set_pivots(output, &payload, vec!["pivot".into()]),
        "the pivot installs"
    );
    store.recompute(output);

    let status = store.pivot_status(output);
    assert_eq!(status[STATUS_ERROR], 0, "the pivot computes");
    assert!(status[STATUS_ROWS] > 0, "the pivot installed output");
}

const fn spill_status() -> u32 {
    FormulaError::Spill.slot() as u32 + 1
}

/// The aggregate updates and output cell reads that `edit` costs the fixture
/// SUM pivot with `value_filters`, for each size in [`WORK_FIXTURE_ROWS`].
fn edit_work(
    value_filters: &[FirstValueFilter],
    edit: impl Fn(&mut CellStore, usize),
) -> [(usize, usize); 2] {
    WORK_FIXTURE_ROWS.map(|rows| {
        let (mut store, source, output) = fixture(rows);
        let payload = PivotPayload {
            value_filters,
            ..fixture_pivot(source, rows, &[SUM])
        };
        assert!(
            store.set_pivots(output, &payload.numbers(), vec!["pivot".into()]),
            "the pivot installs"
        );
        store.recompute(output);
        assert_eq!(
            store.pivot_status(output)[STATUS_ERROR],
            0,
            "the pivot computes"
        );
        let updates = store.pivot_aggregate_updates(output, 0);
        let reads = store.pivot_output_reads(output, 0);

        edit(&mut store, source);
        store.recompute(source);

        (
            store.pivot_aggregate_updates(output, 0) - updates,
            store.pivot_output_reads(output, 0) - reads,
        )
    })
}

#[test]
fn pivot_edit_work_does_not_grow_with_source_rows() {
    let sales = |store: &mut CellStore, source| store.set_number(source, 6, SALES, 106.0, 0);
    let sales_edit = edit_work(&[], sales);
    // Row 1 is the first member, so the label row, of region 1 and quarter 1;
    // both groups keep other rows that must name them without a rebuild.
    let key_edit = edit_work(&[], |store, source| {
        store.set_number(source, 1, REGION, 0.0, 0);
        store.set_number(source, 1, QUARTER, 0.0, 0);
    });
    // Top 2 of the two regions keeps both: the edit re-ranks them, and only
    // its own row updates.
    let top_two = [(REGION, VALUE_TOP_ITEMS, 2.0)];
    let value_filtered_edit = edit_work(&top_two, sales);

    // A rebuild restarts the counter at its build count, so equal deltas alone
    // could hide one; an update touches fewer rows than the small fixture has.
    for (edit, [small, large]) in [
        ("sales edit", sales_edit),
        ("key edit", key_edit),
        ("value-filtered sales edit", value_filtered_edit),
    ] {
        assert!(small.0 > 0 && small.1 > 0, "{edit}: the pivot updated");
        assert!(small.0 < WORK_FIXTURE_ROWS[0], "{edit}: no rebuild");
        assert_eq!(small, large, "{edit}: work per fixture size");
    }
}

/// A slicer or timeline click changes only a pivot's row filters (#1068):
/// the cache keeps its groups and moves the rows the new filters add or
/// drop, and the output matches a pivot built with those filters. Row `r`
/// of the fixture sells `r`, so a filter on Sales picks rows by number.
#[test]
fn pivot_filter_change_moves_only_the_rows_it_adds_or_drops() {
    const ROWS: usize = 60;
    let sales = |from: usize| (from..=ROWS).map(|row| row as f64).collect::<Vec<_>>();
    let (every_sale, from_11) = (sales(1), sales(11));
    let every_day = [(SALES, 1.0, ROWS as f64)];
    // Each case moves rows 1 to 10 out; the date range also leaves out the
    // day after its last, so its total lacks 60 too.
    type Filters<'a> = (&'a [KeepList<'a>], &'a [DateRange]);
    type Case<'a> = (&'a str, Filters<'a>, Filters<'a>, &'a str);
    let cases: [Case<'_>; 2] = [
        (
            "keep-list",
            (&[(SALES, &every_sale)], &[]),
            (&[(SALES, &from_11)], &[]),
            "1775",
        ),
        (
            "date range",
            (&[], &every_day),
            (&[], &[(SALES, 11.0, 59.0)]),
            "1715",
        ),
    ];
    for (case, (filters, date_filters), changed_filters, total) in cases {
        let (mut store, source, output) = fixture(ROWS);
        let first = PivotPayload {
            filters,
            date_filters,
            ..fixture_pivot(source, ROWS, &[SUM])
        };
        assert!(store.set_pivots(output, &first.numbers(), vec!["pivot".into()]));
        store.recompute(output);
        let built = store.pivot_aggregate_updates(output, 0);

        let changed = PivotPayload {
            filters: changed_filters.0,
            date_filters: changed_filters.1,
            ..fixture_pivot(source, ROWS, &[SUM])
        };
        assert!(store.set_pivots(output, &changed.numbers(), vec!["pivot".into()]));
        store.recompute(output);
        // A rebuild would restart the count below the first build's.
        let updates = store.pivot_aggregate_updates(output, 0);
        assert!(updates > built, "{case}: no rebuild");
        // A keep-list adds report filter rows above the pivot, so find the
        // grand total row by its label.
        let total_row = (0..10)
            .find(|&row| shown(&store, output, row, 0) == "Grand Total")
            .expect("a grand total row");
        assert_eq!(
            shown(&store, output, total_row, 4),
            total,
            "{case}: grand total"
        );

        let (mut fresh, fresh_source, fresh_output) = fixture(ROWS);
        let rebuilt = PivotPayload {
            source: fresh_source,
            ..changed
        };
        assert!(fresh.set_pivots(fresh_output, &rebuilt.numbers(), vec!["pivot".into()]));
        fresh.recompute(fresh_output);
        for row in 0..8 {
            for col in 0..5 {
                assert_eq!(
                    shown(&store, output, row, col),
                    shown(&fresh, fresh_output, row, col),
                    "{case}: cell ({row}, {col})"
                );
            }
        }
    }
}

/// Clear Filter on a slicer over a field off both axes removes a report
/// filter: the output matches a pivot built without it.
#[test]
fn pivot_report_filter_removal_matches_a_fresh_pivot() {
    const ROWS: usize = 60;
    let from_11 = (11..=ROWS).map(|row| row as f64).collect::<Vec<_>>();
    let (mut store, source, output) = fixture(ROWS);
    let filtered = PivotPayload {
        filters: &[(SALES, &from_11)],
        ..fixture_pivot(source, ROWS, &[SUM])
    };
    assert!(store.set_pivots(output, &filtered.numbers(), vec!["pivot".into()]));
    store.recompute(output);
    let cleared = fixture_pivot(source, ROWS, &[SUM]);
    assert!(store.set_pivots(output, &cleared.numbers(), vec!["pivot".into()]));
    store.recompute(output);

    let (mut fresh, fresh_source, fresh_output) = fixture(ROWS);
    let built = fixture_pivot(fresh_source, ROWS, &[SUM]);
    assert!(fresh.set_pivots(fresh_output, &built.numbers(), vec!["pivot".into()]));
    fresh.recompute(fresh_output);
    for row in 0..8 {
        for col in 0..5 {
            assert_eq!(
                shown(&store, output, row, col),
                shown(&fresh, fresh_output, row, col),
                "cell ({row}, {col})"
            );
        }
    }
}

/// A slicer click on a pivot with a Top 10 value filter: the value filter
/// ranks the items the new keep-list leaves, as a pivot built with both.
#[test]
fn pivot_keep_list_change_under_a_value_filter_matches_a_fresh_pivot() {
    const ROWS: usize = 60;
    let every_sale = (1..=ROWS).map(|row| row as f64).collect::<Vec<_>>();
    let from_31 = (31..=ROWS).map(|row| row as f64).collect::<Vec<_>>();
    let top = [(REGION, VALUE_TOP_ITEMS, 1.0)];
    let pivot = |source: usize, keep: &[f64]| -> Vec<f64> {
        PivotPayload {
            filters: &[(SALES, keep)],
            value_filters: &top,
            ..fixture_pivot(source, ROWS, &[SUM])
        }
        .numbers()
    };
    let (mut store, source, output) = fixture(ROWS);
    assert!(store.set_pivots(output, &pivot(source, &every_sale), vec!["pivot".into()]));
    store.recompute(output);
    assert!(store.set_pivots(output, &pivot(source, &from_31), vec!["pivot".into()]));
    store.recompute(output);

    let (mut fresh, fresh_source, fresh_output) = fixture(ROWS);
    assert!(fresh.set_pivots(
        fresh_output,
        &pivot(fresh_source, &from_31),
        vec!["pivot".into()]
    ));
    fresh.recompute(fresh_output);
    for row in 0..8 {
        for col in 0..5 {
            assert_eq!(
                shown(&store, output, row, col),
                shown(&fresh, fresh_output, row, col),
                "cell ({row}, {col})"
            );
        }
    }
}

#[test]
fn pivot_formula_free_output_survives_edits() {
    let (mut store, source, output) = fixture(600);
    install(&mut store, source, output, 600, &[SUM]);
    assert_eq!(store.get_cell(output, 2, 1).num(), 30_300.0);

    store.set_number(source, 6, SALES, 106.0, 0);
    store.recompute(source);
    assert_eq!(store.get_cell(output, 2, 1).num(), 30_400.0);

    store.set_number(output, 9, 20, 7.0, 0);
    store.recompute(output);

    assert_eq!(store.get_cell(output, 2, 1).num(), 30_400.0);
    assert_eq!(store.formula_source(output, 0, 0), None);
    assert!(store.sheets[output].formulas.is_empty());
}

/// Wire operators of the label and value filters the test uses.
const LABEL_GREATER: u32 = 8;
const LABEL_BETWEEN: u32 = 12;
const VALUE_GREATER: u32 = 2;
const VALUE_TOP_ITEMS: u32 = 8;

/// The output's cell text, or its number as text.
fn shown(store: &CellStore, sheet: usize, row: usize, col: usize) -> String {
    let cell = store.get_cell(sheet, row, col);
    cell.string().unwrap_or_else(|| cell.num().to_string())
}

/// Excel's header captions ("Sum of Sales" in the corner, "Column Labels"
/// above the column items, "Row Labels" above the row items, "Grand
/// Total"), and its Label Filters and Value Filters, which leave items out
/// of the totals too. Row `r` of the fixture is in region `r % 2` and
/// quarter `r % 3` and sells `r`.
#[test]
fn pivot_shows_excel_captions_and_applies_label_and_value_filters() {
    let (mut store, source, output) = fixture(12);
    let install_with = |store: &mut CellStore, payload: PivotPayload<'_>| {
        assert!(store.set_pivots(output, &payload.numbers(), vec!["pivot".into()]));
        store.recompute(output);
    };
    let header = |store: &CellStore| {
        [(0, 0), (0, 1), (1, 0), (1, 1), (1, 4), (4, 0)]
            .map(|(row, col)| shown(store, output, row, col))
    };

    install_with(&mut store, fixture_pivot(source, 12, &[SUM]));
    assert_eq!(
        header(&store),
        [
            "Sum of Sales",
            "Column Labels",
            "Row Labels",
            "0",
            "Grand Total",
            "Grand Total"
        ]
    );
    assert_eq!(store.get_cell(output, 4, 4).num(), 78.0);

    // Quarter labels above 0: quarters 1 and 2 leave 3 + 6 + 9 + 12 out.
    let label_filters = [(QUARTER, LABEL_GREATER, 0.0, 0.0)];
    install_with(
        &mut store,
        PivotPayload {
            label_filters: &label_filters,
            ..fixture_pivot(source, 12, &[SUM])
        },
    );
    assert_eq!(shown(&store, output, 1, 1), "1");
    assert_eq!(shown(&store, output, 1, 3), "Grand Total");
    assert_eq!(store.get_cell(output, 4, 3).num(), 48.0);

    // Between 1 and 1 keeps quarter 1 only: 1 + 4 + 7 + 10.
    let between = [(QUARTER, LABEL_BETWEEN, 1.0, 1.0)];
    install_with(
        &mut store,
        PivotPayload {
            label_filters: &between,
            ..fixture_pivot(source, 12, &[SUM])
        },
    );
    assert_eq!(store.get_cell(output, 4, 2).num(), 22.0);

    // Top 1 region by Sum of Sales: region 0 (42) beats region 1 (36), and
    // the grand total counts region 0 only.
    let top = [(REGION, VALUE_TOP_ITEMS, 1.0)];
    install_with(
        &mut store,
        PivotPayload {
            value_filters: &top,
            ..fixture_pivot(source, 12, &[SUM])
        },
    );
    assert_eq!(shown(&store, output, 2, 0), "0");
    assert_eq!(shown(&store, output, 3, 0), "Grand Total");
    assert_eq!(store.get_cell(output, 3, 4).num(), 42.0);

    // Greater than 40 keeps region 0 too, and follows a source edit: region 1
    // passes once it sells 36 - 1 + 10 = 45.
    let greater = [(REGION, VALUE_GREATER, 40.0)];
    install_with(
        &mut store,
        PivotPayload {
            value_filters: &greater,
            ..fixture_pivot(source, 12, &[SUM])
        },
    );
    assert_eq!(shown(&store, output, 3, 0), "Grand Total");
    store.set_number(source, 1, SALES, 10.0, 0);
    store.recompute(source);
    assert_eq!(shown(&store, output, 3, 0), "1");
    assert_eq!(store.get_cell(output, 4, 4).num(), 87.0);
}

#[test]
fn pivot_source_edit_reports_each_changed_output_cell_once() {
    let (mut store, source, output) = fixture(60);
    install(&mut store, source, output, 60, &[SUM]);
    // The value cell of row 6's group; the edit also changes its totals.
    let (row, col) = (2, 1);
    let before = store.get_cell(output, row, col).num();

    store.set_recalculation_tracking(true);
    store.begin_mutation();
    store.set_number(source, 6, SALES, 106.0, 0);
    store.commit_sources();
    assert_ne!(
        store.get_cell(output, row, col).num(),
        before,
        "the edit changes the output"
    );

    // Chart tracking matches these rectangles; a cell listed twice is matched twice.
    let sheet = u32::try_from(output).unwrap();
    let (cell_row, cell_col) = (u32::try_from(row).unwrap(), u32::try_from(col).unwrap());
    let report = store.recalculated_rects();
    let (rects, rest) = report.as_chunks::<5>();
    assert!(rest.is_empty(), "whole rectangles: {report:?}");
    assert!(
        rects.iter().any(|rect| rect[0] == sheet
            && (rect[1]..rect[2]).contains(&cell_row)
            && (rect[3]..rect[4]).contains(&cell_col)),
        "the changed output cell is reported: {report:?}"
    );
    let overlap = |a: &[u32; 5], b: &[u32; 5]| {
        a[0] == b[0] && a[1] < b[2] && b[1] < a[2] && a[3] < b[4] && b[3] < a[4]
    };
    for (index, first) in rects.iter().enumerate() {
        for second in &rects[index + 1..] {
            assert!(
                !overlap(first, second),
                "a cell is reported twice: {report:?}"
            );
        }
    }
}

#[test]
fn pivot_output_over_its_own_source_spills() {
    let (mut store, source, _) = fixture(12);
    // Widen the source over five blank columns that no field reads, and
    // anchor there. Output into those cells would not change the pivot, so
    // only the own-source check, not a feedback loop, can refuse it.
    const BLANK_COLS: usize = 5;
    store.insert_cols(source, SALES + 1, BLANK_COLS);
    store.recompute(source);
    let overlap = PivotPayload {
        last_col: SALES + BLANK_COLS,
        anchor: (5, 3),
        ..fixture_pivot(source, 12, &[SUM])
    };

    assert!(store.set_pivots(source, &overlap.numbers(), vec!["overlap".into()]));
    store.recompute(source);

    assert_eq!(store.pivot_status(source)[STATUS_ERROR], spill_status());
    assert_eq!(
        store.get_cell(source, 5, 3).string().as_deref(),
        Some("#SPILL!")
    );
    assert_eq!(store.get_cell(source, 6, 4).kind(), KIND_EMPTY);
}

#[test]
fn pivot_formula_source_and_output_dependents_settle() {
    let (mut store, source, output) = fixture(12);
    let input = store.add_sheet(1, 1);
    store.set_sheet_name(input, "input", "Input");
    store.set_number(input, 0, 0, 10.0, 0);
    store.set_formula(source, 6, SALES, "=Input!A1*2", 0);
    store.recompute_changed();
    store.set_formula(output, 9, 20, "=B3*2", 0);
    install(&mut store, source, output, 12, &[SUM]);
    assert_eq!(store.get_cell(output, 9, 20).num(), 64.0);

    store.set_number(input, 0, 0, 20.0, 0);
    store.recompute(input);

    assert_eq!(store.get_cell(output, 2, 1).num(), 52.0);
    assert_eq!(store.get_cell(output, 9, 20).num(), 104.0);
}

#[test]
fn pivot_structural_edits_shift_and_clamp_the_anchor() {
    let (mut store, source, output) = fixture(12);
    // `fixture(12)` gives the output sheet 22 rows; the pivot spills 5 rows
    // and 5 columns, with region 0, quarter 0 at offset (2, 1).
    let mut height = 22;
    let pivot = PivotPayload {
        anchor: (14, 2),
        ..fixture_pivot(source, 12, &[SUM])
    };
    assert!(store.set_pivots(output, &pivot.numbers(), vec!["pivot".into()]));
    store.recompute(output);
    assert_eq!(store.get_cell(output, 16, 3).num(), 18.0);

    store.add_rows(source, 6, 1);
    store.set_number(source, 6, REGION, 0.0, 0);
    store.set_number(source, 6, QUARTER, 0.0, 0);
    store.set_number(source, 6, SALES, 100.0, 0);
    store.recompute(source);
    assert_eq!(store.get_cell(output, 16, 3).num(), 118.0);

    store.remove_rows(source, 6, 1);
    store.recompute(source);
    assert_eq!(store.get_cell(output, 16, 3).num(), 18.0);

    store.remove_rows(output, 0, 1);
    height -= 1;
    store.remove_cols(output, 0, 1);
    store.recompute(output);
    let anchor_row = 13;
    assert_eq!(&store.pivot_status(output)[STATUS_ANCHOR], &[anchor_row, 1]);
    assert_eq!(store.get_cell(output, 15, 2).num(), 18.0);

    // Deleting the trailing rows that hold the anchor leaves it on the new
    // last row, as core moves it, where the output no longer fits.
    store.remove_rows(output, anchor_row as usize, height - anchor_row as usize);
    store.recompute(output);

    let last_row = anchor_row - 1;
    let status = store.pivot_status(output);
    assert_eq!(&status[STATUS_ANCHOR], &[last_row, 1]);
    assert_eq!(status[STATUS_ERROR], spill_status());
    assert_eq!(
        store
            .get_cell(output, last_row as usize, 1)
            .string()
            .as_deref(),
        Some("#SPILL!")
    );
}

/// Whether `a` and `b` are at most `ulps` adjacent numbers apart.
fn within_ulps(a: f64, b: f64, ulps: u64) -> bool {
    a == b || (a.signum() == b.signum() && a.to_bits().abs_diff(b.to_bits()) <= ulps)
}

/// A new sheet with `PIVOTBY` over the first `rows` data rows of the
/// fixture's `source`, with the fixture pivot's keys and totals.
fn pivotby_sheet(store: &mut CellStore, source: usize, rows: usize, function: &str) -> usize {
    let sheet = store.add_sheet(10, 20);
    let last = rows + 1;
    store.set_sheet_name(source, "source", "Source");
    let formula = format!(
        "=PIVOTBY(Source!A2:A{last},Source!B2:B{last},Source!C2:C{last},{function},0,1,,1)"
    );
    store.set_formula(sheet, 0, 0, &formula, 0);
    store.recompute(sheet);
    sheet
}

#[test]
fn pivot_sums_stay_exact_through_edits_and_match_pivotby() {
    // `fixture` row r is in region r % 2 and quarter r % 3, so rows r and
    // r + 6 share a pair: rows 2 and 8 hold 0.1 and 0.2, rows 6 and 12 hold
    // 1.5 and the edited number.
    const SALES_VALUES: [f64; 12] = [
        19.99, 0.1, 0.2, 0.3, 0.1, 1.5, 0.3, 0.2, 0.1, 19.99, 0.2, 0.3,
    ];
    const LARGE: f64 = 1e16;
    // Row 12 is the last row, so PIVOTBY's running sum adds the edited
    // number last.
    let steps: [(&str, usize, Option<f64>); 8] = [
        ("0.1 leaves its pair", 2, None),
        ("a large number joins", 12, Some(LARGE)),
        ("the large number leaves", 12, None),
        ("0.1 returns", 2, Some(0.1)),
        ("the largest number joins", 6, Some(f64::MAX)),
        ("the pair overflows", 12, Some(f64::MAX)),
        ("one largest number leaves", 6, None),
        ("the other largest number leaves", 12, None),
    ];
    // The pivot rounds the exact sum once. PIVOTBY rounds after each row,
    // which in general can drift far ({1e16, 0.5, -1e16} gives 0, not 0.5);
    // with this data its sums stay within one ULP of the exact ones. An
    // average divides that difference by the count, which leaves less than
    // two ULPs of the average.
    for (aggregation, function, ulps) in [(SUM, "SUM", 1), (AVERAGE, "AVERAGE", 2)] {
        let (mut store, source, output) = fixture(12);
        for (row, sales) in SALES_VALUES.into_iter().enumerate() {
            store.set_number(source, row + 1, SALES, sales, 0);
        }
        store.commit_sources();
        install(&mut store, source, output, 12, &[aggregation]);
        let fresh = store.add_sheet(32, 22);
        let formula_sheet = pivotby_sheet(&mut store, source, 12, function);
        let payload = fixture_pivot(source, 12, &[aggregation]).numbers();

        let assert_near_pivotby = |store: &CellStore, step: &str| {
            for row in 0..3 {
                for col in 0..4 {
                    let pivot = store.get_cell(output, row + 2, col + 1);
                    let formula = store.get_cell(formula_sheet, row + 1, col + 1);
                    let context = format!("{function}, {step}, {row}, {col}");
                    assert_eq!(pivot.string(), formula.string(), "{context}");
                    assert!(
                        within_ulps(pivot.num(), formula.num(), ulps),
                        "{context}: pivot {} PIVOTBY {}",
                        pivot.num(),
                        formula.num()
                    );
                }
            }
        };
        assert_near_pivotby(&store, "build");

        for (step, row, sales) in steps {
            match sales {
                Some(sales) => store.set_number(source, row, SALES, sales, 0),
                None => store.clear_cell(source, row, SALES, 0),
            }
            store.recompute_changed();

            assert_matches_fresh_build(
                &mut store,
                output,
                fresh,
                &payload,
                &format!("{function}, {step}"),
            );
            assert_near_pivotby(&store, step);
        }
    }
}

#[test]
fn pivot_text_key_labels_follow_first_remaining_row_like_pivotby() {
    let (mut store, source, output) = fixture(6);
    for (row, key) in ["apple", "Pear", "zebra", "pear", "Apple", "Pear"]
        .into_iter()
        .enumerate()
    {
        store.set_string(source, row + 1, REGION, key, 0);
    }
    store.commit_sources();
    install(&mut store, source, output, 6, &[SUM]);
    let formula_sheet = pivotby_sheet(&mut store, source, 6, "SUM");

    let assert_parity = |store: &CellStore, step: &str| {
        for row in 0..6 {
            for col in 0..5 {
                let pivot = store.get_cell(output, row + 2, col);
                let formula = store.get_cell(formula_sheet, row + 1, col);
                assert_eq!(
                    as_pivotby(pivot.string()),
                    formula.string(),
                    "{step}, {row}, {col}"
                );
                assert_eq!(pivot.num(), formula.num(), "{step}, {row}, {col}");
            }
        }
    };
    assert_parity(&store, "build");

    // The donor row leaves: the next remaining row names the group.
    store.set_string(source, 1, REGION, "banana", 0);
    store.recompute(source);
    assert_parity(&store, "donor left");

    // A lower row joins with other casing and names the group.
    store.set_string(source, 2, REGION, "PEAR", 0);
    store.recompute(source);
    store.set_string(source, 1, REGION, "aPPLE", 0);
    store.recompute(source);
    assert_parity(&store, "lower row joined");

    // The donor row changes only its casing.
    store.set_string(source, 1, REGION, "APPLE", 0);
    store.recompute(source);
    assert_parity(&store, "donor recased");
}

#[test]
fn pivot_batch_moving_label_rows_together_keeps_groups_consistent() {
    let (mut store, source, output) = fixture(6);
    for (row, key) in ["apple", "apple", "Pear", "pear", "Apple", "Pear"]
        .into_iter()
        .enumerate()
    {
        store.set_string(source, row + 1, REGION, key, 0);
    }
    store.commit_sources();
    install(&mut store, source, output, 6, &[SUM]);
    let row_labels = |store: &CellStore| -> Vec<_> {
        (2..6)
            .map(|row| store.get_cell(output, row, 0).string())
            .collect()
    };

    // One pass moves the label row and the next member of `apple` together.
    store.set_string(source, 1, REGION, "banana", 0);
    store.set_string(source, 2, REGION, "BANANA", 0);
    store.recompute(source);

    assert_eq!(
        row_labels(&store),
        [
            Some("Apple".into()),
            Some("banana".into()),
            Some("Pear".into()),
            Some("Grand Total".into())
        ]
    );

    // One pass moves both `banana` rows away, emptying that group after its
    // label row left. The group must leave its hash chain under its own key.
    store.set_string(source, 1, REGION, "kiwi", 0);
    store.set_string(source, 2, REGION, "KIWI", 0);
    store.recompute(source);

    assert_eq!(
        row_labels(&store),
        [
            Some("Apple".into()),
            Some("kiwi".into()),
            Some("Pear".into()),
            Some("Grand Total".into())
        ]
    );
}

#[test]
fn pivot_status_reports_no_output_when_a_source_cell_blocks_the_anchor() {
    let (mut store, source, output) = fixture(12);
    store.set_number(output, 0, 0, 5.0, 0);
    let payload = fixture_pivot(source, 12, &[SUM]).numbers();

    assert!(store.set_pivots(output, &payload, vec!["pivot".into()]));
    store.recompute(output);

    let spill = spill_status();
    assert_eq!(store.pivot_status(output), [spill, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(store.get_cell(output, 0, 0).num(), 5.0);

    // An empty anchor shows the error itself, so the engine owns that cell.
    store.clear_cell(output, 0, 0, 0);
    store.set_number(output, 2, 1, 9.0, 0);
    store.recompute(output);

    assert_eq!(store.pivot_status(output), [spill, 0, 0, 1, 1, 0, 0, 0]);
    assert_eq!(
        store.get_cell(output, 0, 0).string().as_deref(),
        Some("#SPILL!")
    );
}

#[test]
fn pivot_extents_report_the_blocked_output_past_the_last_row() {
    const SOURCE_ROWS: usize = 12;
    const OUTPUT_COLS: usize = 32;
    let (mut store, source, _) = fixture(SOURCE_ROWS);
    let short = store.add_sheet(OUTPUT_COLS, 1);
    let payload = fixture_pivot(source, SOURCE_ROWS, &[SUM]).numbers();

    assert!(store.set_pivots(short, &payload, vec!["pivot".into()]));
    store.recompute(short);
    assert_eq!(store.pivot_status(short)[STATUS_ERROR], spill_status());

    // The same pivot on a tall enough sheet installs exactly that range.
    let (mut tall_store, tall_source, tall) = fixture(SOURCE_ROWS);
    install(&mut tall_store, tall_source, tall, SOURCE_ROWS, &[SUM]);
    let status = tall_store.pivot_status(tall);
    assert_eq!(
        store.pivot_extents(short),
        [status[STATUS_ROWS], status[STATUS_ROWS + 1]]
    );
}

#[test]
fn pivot_memory_stats_release_cache_when_definition_is_removed() {
    const ROWS: usize = 600;
    // Each source row keeps two group ids and one value contribution.
    const ROW_INDEX_BYTES: usize = 2 * 4 + 1 + 8;
    let (mut store, source, output) = fixture(ROWS);
    let metadata = |store: &CellStore| {
        store.store_memory_stats().owners[SHEET_INDEXES_METADATA].allocated_bytes
    };
    let before = metadata(&store);

    install(&mut store, source, output, ROWS, &[SUM]);

    let retained = metadata(&store);
    let cache_bytes = store
        .pivots
        .as_ref()
        .expect("installed registry")
        .retained_bytes();
    assert!(cache_bytes > ROWS * ROW_INDEX_BYTES);
    assert!(retained >= before + cache_bytes);

    assert!(store.set_pivots(output, &[], Vec::new()));
    store.recompute(output);

    assert!(store.pivots.is_none());
    // This owner also counts the dependency graph and sheet indexes, whose
    // capacity estimates can change when the removal recomputes, so require
    // only that most of the cache was released, not its exact size.
    assert!(metadata(&store) < retained - cache_bytes / 2);
    assert_eq!(store.get_cell(output, 2, 1).kind(), KIND_EMPTY);
}

/// Column of a chart copy's anchor, as core sends it: right of the last column of every sheet.
const UNPLACED_COL: u32 = 1 << 30;

/// Checks that the copy (pivot 1 on `output`) computes without placing:
/// both pivots show no error, and each value of the copy, which has no total
/// row or column, equals the placed pivot's cell for the same region and
/// quarter.
fn assert_copy_matches_placed(store: &CellStore, output: usize) {
    let status = store.pivot_status(output);
    assert_eq!(status[STATUS_ERROR], 0, "the placed pivot computes");
    assert_eq!(status[STATUS_STRIDE + STATUS_ERROR], 0, "the copy computes");

    let mut copy = store.pivot_output(output, 1);
    let layout: Vec<usize> = copy
        .layout()
        .into_iter()
        .map(|count| count as usize)
        .collect();
    let (rows, cols, header_rows, label_cols) = (layout[0], layout[1], layout[2], layout[3]);
    assert_eq!(
        (rows - header_rows, cols - label_cols),
        (2, 3),
        "the copy has two regions by three quarters"
    );

    let numbers = copy.take_numbers();
    for row in header_rows..rows {
        for col in label_cols..cols {
            let placed = store.get_cell(output, row, col).num();
            assert_eq!(numbers[row * cols + col], placed, "cell ({row}, {col})");
        }
    }
}

#[test]
fn pivot_anchored_right_of_its_sheet_computes_without_placing() {
    let (mut store, source, output) = fixture(12);
    let placed = fixture_pivot(source, 12, &[SUM]);
    let copy = PivotPayload {
        id: 1,
        anchor: (0, UNPLACED_COL),
        flags: 0,
        ..fixture_pivot(source, 12, &[SUM])
    };
    let mut definitions = placed.numbers();
    definitions.extend(copy.numbers());
    assert!(store.set_pivots(output, &definitions, vec!["pivot".into(), "copy".into()]));
    store.recompute(output);
    assert_copy_matches_placed(&store, output);

    // A source edit reaches the copy.
    store.set_number(source, 6, SALES, 106.0, 0);
    store.recompute(source);
    assert_copy_matches_placed(&store, output);

    // Deleting a column left of the copy leaves it right of the sheet.
    store.remove_cols(output, 10, 1);
    store.recompute(output);
    assert_copy_matches_placed(&store, output);
}

/// Source for the multi-level cases: region, city, product, flag (the
/// filter field), quarter (the column field) and sales.
const LEVEL_ROWS: [(&str, &str, &str, f64, f64, f64); 12] = [
    ("North", "Oslo", "Pen", 1.0, 1.0, 10.0),
    ("North", "Bergen", "Ink", 2.0, 2.0, 20.0),
    ("South", "Rome", "Pen", 1.0, 1.0, 30.0),
    ("South", "Rome", "Ink", 3.0, 2.0, 40.0),
    ("North", "oslo", "Pen", 2.0, 2.0, 50.0),
    ("East", "Tokyo", "Ink", 1.0, 1.0, 60.0),
    ("East", "Kyoto", "Pen", 2.0, 2.0, 70.0),
    ("South", "Milan", "Ink", 1.0, 1.0, 80.0),
    ("North", "Bergen", "Pen", 3.0, 1.0, 90.0),
    ("East", "Tokyo", "Pen", 2.0, 2.0, 100.0),
    ("South", "Rome", "Pen", 2.0, 1.0, 110.0),
    ("West", "Lima", "Ink", 1.0, 2.0, 120.0),
];
const LEVEL_HEADERS: [&str; 6] = ["Region", "City", "Product", "Flag", "Quarter", "Sales"];
const LEVEL_FLAG: usize = 3;
const LEVEL_QUARTER: usize = 4;
const LEVEL_SALES: usize = 5;
/// The flags the multi-level filter keeps; flag 3 rows are filtered out.
const LEVEL_KEPT_FLAGS: [f64; 2] = [1.0, 2.0];
const LEVEL_SHEET_ROWS: usize = 40;
const LEVEL_SHEET_COLS: usize = 16;

/// One multi-level case over [`LEVEL_ROWS`]: all totals and subtotals, the
/// [`LEVEL_KEPT_FLAGS`] filter, and one descending row level.
struct LevelCase {
    row_fields: &'static [usize],
    descending_field: usize,
    aggregation: u32,
    /// The `PIVOTBY` function to compare with; `None` for an aggregation
    /// that only the fresh-build check covers.
    function: Option<&'static str>,
    tabular: bool,
}

impl LevelCase {
    fn label(&self) -> String {
        format!(
            "{} {:?} desc {} tabular {}",
            self.function.unwrap_or("DISTINCTCOUNT"),
            self.row_fields,
            self.descending_field,
            self.tabular
        )
    }

    fn payload(&self) -> Vec<f64> {
        let layout = if self.tabular { TABULAR } else { 0 };
        PivotPayload {
            last_row: LEVEL_ROWS.len(),
            last_col: LEVEL_SALES,
            rows: self.row_fields,
            columns: &[LEVEL_QUARTER],
            value_field: LEVEL_SALES,
            aggregations: &[self.aggregation],
            filters: &[(LEVEL_FLAG, &LEVEL_KEPT_FLAGS[..])],
            descending_rows: &[self.descending_field],
            flags: ROW_TOTALS | COLUMN_TOTALS | SUBTOTALS | layout,
            ..PivotPayload::default()
        }
        .numbers()
    }

    /// The `PIVOTBY` formula with the same levels, sort, totals and filter.
    fn pivotby(&self, function: &str) -> String {
        let depth = self.row_fields.len();
        let last_field = ["A", "B", "C"][depth - 1];
        let sort = -(self
            .row_fields
            .iter()
            .position(|&field| field == self.descending_field)
            .expect("the sorted field is a row field") as i32
            + 1);
        // A negative total depth puts subtotals above their children, as the
        // compact layout does.
        let total_depth = if self.tabular {
            depth as i32
        } else {
            -(depth as i32)
        };
        format!(
            "=PIVOTBY(Source!A2:{last_field}13,Source!E2:E13,Source!F2:F13,{function},0,{total_depth},{sort},1,1,Source!D2:D13<>3)"
        )
    }

    /// The pivot's label columns: one per row level in the tabular layout,
    /// one in the compact layout.
    const fn pivot_label_cols(&self) -> usize {
        if self.tabular {
            self.row_fields.len()
        } else {
            1
        }
    }

    /// The `PIVOTBY` row, counting its header row, that shows pivot data
    /// row `row` of `data_rows`. Compact rows list the grand total last;
    /// `PIVOTBY` with totals on top lists it first.
    const fn formula_row(&self, row: usize, data_rows: usize) -> usize {
        if self.tabular {
            row + 1
        } else if row + 1 == data_rows {
            1
        } else {
            row + 2
        }
    }
}

/// The sheets of a multi-level case: [`LEVEL_ROWS`] on `source`, the pivot
/// on `output`, `PIVOTBY` on `formula_sheet`, and `fresh` for
/// [`assert_matches_fresh_build`].
struct LevelStore {
    store: CellStore,
    source: usize,
    output: usize,
    formula_sheet: usize,
    fresh: usize,
}

fn level_store() -> LevelStore {
    let mut store = CellStore::new();
    let source = store.add_sheet(LEVEL_HEADERS.len(), LEVEL_ROWS.len() + 1);
    let output = store.add_sheet(LEVEL_SHEET_COLS, LEVEL_SHEET_ROWS);
    let formula_sheet = store.add_sheet(LEVEL_SHEET_COLS, LEVEL_SHEET_ROWS);
    let fresh = store.add_sheet(LEVEL_SHEET_COLS, LEVEL_SHEET_ROWS);
    store.set_sheet_name(source, "source", "Source");

    for (col, header) in LEVEL_HEADERS.into_iter().enumerate() {
        store.set_string(source, 0, col, header, 0);
    }
    for (row, (region, city, product, flag, quarter, sales)) in LEVEL_ROWS.into_iter().enumerate() {
        store.set_string(source, row + 1, 0, region, 0);
        store.set_string(source, row + 1, 1, city, 0);
        store.set_string(source, row + 1, 2, product, 0);
        store.set_number(source, row + 1, LEVEL_FLAG, flag, 0);
        store.set_number(source, row + 1, LEVEL_QUARTER, quarter, 0);
        store.set_number(source, row + 1, LEVEL_SALES, sales, 0);
    }
    store.commit_sources();

    LevelStore {
        store,
        source,
        output,
        formula_sheet,
        fresh,
    }
}

/// A pivot label as `PIVOTBY` shows it: the pivot's "Grand Total" is
/// `PIVOTBY`'s `Total`.
fn as_pivotby(label: Option<String>) -> Option<String> {
    label.map(|text| {
        if text == "Grand Total" {
            "Total".into()
        } else {
            text
        }
    })
}

/// The compact label that a `PIVOTBY` row shows across its label columns:
/// `Total` in the first column is the grand total; `Total` after a key marks
/// that key's subtotal; otherwise the row is a leaf.
fn compact_label(formula: &[Option<String>]) -> Option<String> {
    match formula
        .iter()
        .position(|cell| cell.as_deref() == Some("Total"))
    {
        Some(0) => Some("Total".into()),
        Some(level) => formula[level - 1].clone(),
        None => formula.last().cloned().flatten(),
    }
}

/// The tabular labels Excel shows for a `PIVOTBY` row: an outer key only on
/// the first row of its block, and "<key> Total" in the key's own column
/// for its subtotal. `previous` holds the last leaf row's keys.
fn tabular_labels(
    formula: &[Option<String>],
    previous: &mut Vec<Option<String>>,
) -> Vec<Option<String>> {
    let mut labels = vec![None; formula.len()];
    match formula
        .iter()
        .position(|cell| cell.as_deref() == Some("Total"))
    {
        Some(0) => labels[0] = Some("Total".into()),
        Some(level) => {
            let key = formula[level - 1].as_deref().unwrap_or_default();
            labels[level - 1] = Some(format!("{key} Total"));
        }
        None => {
            for col in 0..formula.len() {
                let starts_block = previous.get(..=col) != Some(&formula[..=col]);
                if starts_block || col + 1 == formula.len() {
                    labels[col].clone_from(&formula[col]);
                }
            }
            *previous = formula.to_vec();
        }
    }
    labels
}

/// Requires the pivot of `case` to match a fresh build and, when the case
/// has a `PIVOTBY` function, the formula's grid cell by cell.
fn assert_level_parity(level: &mut LevelStore, case: &LevelCase, step: &str) {
    let context = format!("{}, {step}", case.label());
    assert_matches_fresh_build(
        &mut level.store,
        level.output,
        level.fresh,
        &case.payload(),
        &context,
    );
    if case.function.is_none() {
        return;
    }

    let status = level.store.pivot_status(level.output);
    assert_eq!(status[STATUS_ERROR], 0, "{context}");

    // The report filter rows and the header rows (captions, column keys)
    // precede the pivot's data rows; PIVOTBY shows one header row.
    let header_rows = status[STATUS_HEADER_ROWS] as usize;
    let data_rows = status[STATUS_ROWS] as usize - header_rows;
    assert_eq!(data_rows, formula_data_rows(level), "{context}: data rows");
    assert!(
        data_rows > case.row_fields.len(),
        "{context}: the fixture shows groups"
    );
    assert_level_column_keys(level, case, header_rows, &context);
    assert_level_data_rows(level, case, header_rows, data_rows, &context);
}

/// The rows the `PIVOTBY` spill shows below its header row.
fn formula_data_rows(level: &LevelStore) -> usize {
    (1..LEVEL_SHEET_ROWS)
        .take_while(|&row| {
            (0..LEVEL_SHEET_COLS)
                .any(|col| level.store.get_cell(level.formula_sheet, row, col).kind() != KIND_EMPTY)
        })
        .count()
}

/// Requires the column keys in the pivot's last header row to match the
/// `PIVOTBY` header row; `PIVOTBY` without field headers shows only the
/// keys.
fn assert_level_column_keys(
    level: &LevelStore,
    case: &LevelCase,
    header_rows: usize,
    context: &str,
) {
    let depth = case.row_fields.len();
    let pivot_label_cols = case.pivot_label_cols();
    for col in 0..LEVEL_SHEET_COLS - depth {
        let pivot = level
            .store
            .get_cell(level.output, header_rows - 1, pivot_label_cols + col);
        let formula = level.store.get_cell(level.formula_sheet, 0, depth + col);
        assert_eq!(
            as_pivotby(pivot.string()),
            formula.string(),
            "{context}, header {col}"
        );
        assert_eq!(pivot.num(), formula.num(), "{context}, header {col}");
    }
}

/// Requires each pivot data row below `header_rows` to show the labels and
/// values of the `PIVOTBY` row it corresponds to.
fn assert_level_data_rows(
    level: &LevelStore,
    case: &LevelCase,
    header_rows: usize,
    data_rows: usize,
    context: &str,
) {
    let store = &level.store;
    let (output, formula_sheet) = (level.output, level.formula_sheet);
    let depth = case.row_fields.len();
    let pivot_label_cols = case.pivot_label_cols();
    let mut previous = Vec::new();
    for row in 0..data_rows {
        let formula_row = case.formula_row(row, data_rows);
        // A label PIVOTBY leaves empty is empty text, since a spilled blank
        // would show 0; the pivot leaves the cell blank. Both show nothing.
        let formula_labels: Vec<_> = (0..depth)
            .map(|col| {
                store
                    .get_cell(formula_sheet, formula_row, col)
                    .string()
                    .filter(|text| !text.is_empty())
            })
            .collect();
        let pivot_labels: Vec<_> = (0..pivot_label_cols)
            .map(|col| as_pivotby(store.get_cell(output, header_rows + row, col).string()))
            .collect();
        let expected = if case.tabular {
            tabular_labels(&formula_labels, &mut previous)
        } else {
            vec![compact_label(&formula_labels)]
        };
        assert_eq!(pivot_labels, expected, "{context}, row {row} labels");

        for col in 0..LEVEL_SHEET_COLS - depth {
            let pivot = store.get_cell(output, header_rows + row, pivot_label_cols + col);
            let formula = store.get_cell(formula_sheet, formula_row, depth + col);
            assert_eq!(pivot.string(), formula.string(), "{context}, {row}, {col}");
            assert_eq!(pivot.num(), formula.num(), "{context}, {row}, {col}");
        }
    }
}

/// Installs `payload` on the empty sheet `fresh` as a new pivot, so it is
/// built from scratch, and requires it to match the incremental pivot on
/// `output` cell by cell. This covers what no `PIVOTBY` grid shows, such as
/// DISTINCTCOUNT.
fn assert_matches_fresh_build(
    store: &mut CellStore,
    output: usize,
    fresh: usize,
    payload: &[f64],
    context: &str,
) {
    assert!(
        store.set_pivots(fresh, &[], Vec::new()),
        "the empty pivot list installs"
    );
    store.recompute(fresh);
    assert!(
        store.set_pivots(fresh, payload, vec!["pivot".into()]),
        "the pivot installs"
    );
    store.recompute(fresh);

    let status = store.pivot_status(output);
    assert_eq!(status, store.pivot_status(fresh), "{context}: status");
    let (rows, cols) = (status[STATUS_ROWS] as usize, status[STATUS_COLS] as usize);
    for row in 0..rows {
        for col in 0..cols {
            let incremental = store.get_cell(output, row, col);
            let built = store.get_cell(fresh, row, col);
            assert_eq!(
                incremental.string(),
                built.string(),
                "{context}, {row}, {col}"
            );
            assert_eq!(incremental.num(), built.num(), "{context}, {row}, {col}");
        }
    }
}

#[test]
fn pivot_multi_level_layout_matches_pivotby_through_group_edits() {
    let case = |row_fields, descending_field, aggregation, function, tabular| LevelCase {
        row_fields,
        descending_field,
        aggregation,
        function,
        tabular,
    };
    let cases = [
        case(&[0, 1], 0, SUM, Some("SUM"), true),
        case(&[0, 1], 1, MAX, Some("MAX"), true),
        case(&[0, 1, 2], 1, SUM, Some("SUM"), true),
        case(&[0, 1, 2], 0, MIN, Some("MIN"), true),
        case(&[0, 1], 1, COUNT, Some("COUNT"), true),
        case(&[0, 1], 0, COUNTA, Some("COUNTA"), false),
        // The default layout: one label column, subtotals above their
        // children.
        case(&[0, 1], 0, SUM, Some("SUM"), false),
        case(&[0, 1, 2], 1, MAX, Some("MAX"), false),
        case(&[0, 1], 0, DISTINCT_COUNT, None, true),
        case(&[0, 1, 2], 1, DISTINCT_COUNT, None, false),
    ];
    let group_edits: [(&str, usize, usize, &str); 5] = [
        ("new leaf group", 2, 1, "Trondheim"),
        ("row moves to another parent", 6, 0, "South"),
        ("whole group emptied", 12, 0, "East"),
        ("new top-level group", 7, 0, "Central"),
        ("label row changes case", 1, 1, "OSLO"),
    ];
    // Emptying a group with no new group in the same edit is the only
    // change that needs the removal alone to lay the output out again.
    let filter_edits = [
        ("row filtered out", 3, 3.0),
        ("whole group filtered out", 8, 3.0),
        ("moved group filtered out", 12, 3.0),
        ("row filtered in", 4, 1.0),
    ];

    for case in cases {
        let mut level = level_store();
        if let Some(function) = case.function {
            let formula = case.pivotby(function);
            level
                .store
                .set_formula(level.formula_sheet, 0, 0, &formula, 0);
        }

        assert!(level
            .store
            .set_pivots(level.output, &case.payload(), vec!["pivot".into()]));
        level.store.recompute_changed();
        assert_level_parity(&mut level, &case, "build");

        for (step, row, col, text) in group_edits {
            level.store.set_string(level.source, row, col, text, 0);
            level.store.recompute_changed();
            assert_level_parity(&mut level, &case, step);
        }
        // Source row 1 is the label row of column key 1; it moves to key 2.
        level
            .store
            .set_number(level.source, 1, LEVEL_QUARTER, 2.0, 0);
        level.store.recompute_changed();
        assert_level_parity(&mut level, &case, "column label row moves");
        for (step, row, flag) in filter_edits {
            level
                .store
                .set_number(level.source, row, LEVEL_FLAG, flag, 0);
            level.store.recompute_changed();
            assert_level_parity(&mut level, &case, step);
        }
    }
}

/// A lookup-flattened range and model pivot over the same generated orders.
/// The oracle joins by a linear scan, independent of the engine's index.
struct RelatedFixture {
    store: CellStore,
    orders: usize,
    customers: usize,
    regions: usize,
    flat: usize,
    model_output: usize,
    flat_output: usize,
    keys: Vec<Option<usize>>,
    customer_regions: Vec<Option<usize>>,
}

impl RelatedFixture {
    fn new(rows: usize) -> Self {
        let mut store = CellStore::new();
        let orders = store.add_sheet(2, rows + 1);
        let customers = store.add_sheet(3, 10);
        let regions = store.add_sheet(2, 5);
        let flat = store.add_sheet(4, rows + 1);
        let model_output = store.add_sheet(32, 100);
        let flat_output = store.add_sheet(32, 100);
        let keys: Vec<_> = (0..rows)
            .map(|row| (row % 11 != 0).then_some(row * 7 % 12))
            .collect();
        let customer_regions: Vec<_> = (0..9)
            .map(|row| (row % 4 != 0).then_some(row % 5))
            .collect();
        let mut fixture = Self {
            store,
            orders,
            customers,
            regions,
            flat,
            model_output,
            flat_output,
            keys,
            customer_regions,
        };
        fixture.install_tables();
        fixture.write_tables();
        fixture.relate_tables();
        for (col, header) in ["name", "credit", "amount", "customer"].iter().enumerate() {
            fixture.store.set_string(flat, 0, col, header, 0);
        }
        fixture.flatten();
        fixture
    }

    /// Installs the `orders`, `customers` and `regions` tables over their
    /// sheets, each with a header row.
    fn install_tables(&mut self) {
        for (table_id, sheet, last_row, ids) in [
            (
                "orders",
                self.orders,
                self.keys.len(),
                vec!["customer", "amount"],
            ),
            (
                "customers",
                self.customers,
                9,
                vec!["id", "region", "credit"],
            ),
            ("regions", self.regions, 4, vec!["id", "name"]),
        ] {
            assert!(
                self.store.set_table(
                    table_id,
                    table_id,
                    sheet,
                    0,
                    0,
                    last_row,
                    ids.len() - 1,
                    true,
                    false,
                    ids.iter().map(|id| id.to_string()).collect(),
                    ids.iter().map(|id| id.to_string()).collect(),
                ),
                "the table installs"
            );
        }
    }

    /// Writes the generated orders, the customers with their regions and
    /// credit, and the four regions below the table headers.
    fn write_tables(&mut self) {
        let store = &mut self.store;
        for (row, key) in self.keys.iter().enumerate() {
            if let Some(key) = key {
                store.set_string(self.orders, row + 1, 0, &format!("c{key}"), 0);
            }
            store.set_number(self.orders, row + 1, 1, (row % 17) as f64, 0);
        }
        for (row, region) in self.customer_regions.iter().enumerate() {
            store.set_string(self.customers, row + 1, 0, &format!("C{row}"), 0);
            if let Some(region) = region {
                store.set_number(self.customers, row + 1, 1, *region as f64, 0);
            }
            store.set_number(self.customers, row + 1, 2, (row * 3) as f64, 0);
        }
        for row in 0..4 {
            store.set_number(self.regions, row + 1, 0, row as f64, 0);
            store.set_string(self.regions, row + 1, 1, &format!("Region {row}"), 0);
        }
    }

    /// Relates orders to customers by customer id, and customers to regions
    /// by region id.
    fn relate_tables(&mut self) {
        assert!(
            self.store.set_relationships(
                [
                    "r1",
                    "orders",
                    "customer",
                    "customers",
                    "id",
                    "r2",
                    "customers",
                    "region",
                    "regions",
                    "id"
                ]
                .map(String::from)
                .to_vec(),
            ),
            "the relationships install"
        );
    }

    fn flatten(&mut self) {
        for (row, key) in self.keys.iter().enumerate() {
            let customer = key.and_then(|key| (0..9).find(|&candidate| candidate == key));
            let region = customer
                .and_then(|customer| self.customer_regions[customer])
                .and_then(|key| (0..4).find(|&candidate| candidate == key));
            for col in 0..4 {
                self.store.clear_cell(self.flat, row + 1, col, 0);
            }
            if let Some(region) = region {
                self.store
                    .set_string(self.flat, row + 1, 0, &format!("Region {region}"), 0);
            }
            if let Some(customer) = customer {
                self.store
                    .set_number(self.flat, row + 1, 1, (customer * 3) as f64, 0);
            }
            self.store
                .set_number(self.flat, row + 1, 2, (row % 17) as f64, 0);
            if let Some(key) = key {
                self.store
                    .set_string(self.flat, row + 1, 3, &format!("c{key}"), 0);
            }
        }
    }

    fn install(&mut self, value_field: usize, aggregations: &[u32]) {
        let payload = PivotPayload {
            source: self.flat,
            last_row: self.keys.len(),
            last_col: 3,
            rows: &[0],
            columns: &[],
            value_field,
            aggregations,
            ..PivotPayload::default()
        }
        .numbers();
        assert!(
            self.store
                .set_pivots(self.flat_output, &payload, vec!["flat".into()]),
            "the flat pivot installs"
        );

        // Model source: kind 3, base table, field count, then table/column pairs.
        let mut model = payload;
        model.splice(
            1..7,
            [3.0, 1.0, 4.0, 2.0, 3.0, 4.0, 5.0, 1.0, 6.0, 1.0, 7.0],
        );
        assert!(
            self.store.set_pivots(
                self.model_output,
                &model,
                [
                    "model",
                    "orders",
                    "regions",
                    "name",
                    "customers",
                    "credit",
                    "amount",
                    "customer"
                ]
                .map(String::from)
                .to_vec()
            ),
            "the model pivot installs"
        );
        self.store.recompute_changed();
    }

    fn assert_equal(&self) {
        let actual = self.store.pivot_status(self.model_output);
        let expected = self.store.pivot_status(self.flat_output);
        assert_eq!(
            actual, expected,
            "the model pivot has the flat pivot's status"
        );
        for row in 0..actual[STATUS_ROWS] as usize {
            for col in 0..actual[STATUS_COLS] as usize {
                let actual = self.store.get_cell(self.model_output, row, col);
                let expected = self.store.get_cell(self.flat_output, row, col);
                assert_eq!(
                    (actual.kind(), actual.num().to_bits(), actual.string()),
                    (expected.kind(), expected.num().to_bits(), expected.string()),
                    "at ({row}, {col})",
                );
            }
        }
    }
}

#[test]
fn related_pivots_equal_a_lookup_flattened_range_through_key_and_value_edits() {
    let mut fixture = RelatedFixture::new(199);
    for value_field in [1, 2] {
        fixture.install(
            value_field,
            &[SUM, COUNT, AVERAGE, MIN, MAX, COUNTA, DISTINCT_COUNT],
        );
        fixture.assert_equal();

        // A fact key moves between groups; a dimension key changes every fact that uses it.
        fixture.keys[13] = Some(3);
        fixture.store.set_string(fixture.orders, 14, 0, "c3", 0);
        fixture.flatten();
        fixture.store.recompute_changed();
        fixture.assert_equal();

        fixture.customer_regions[3] = Some(2);
        fixture.store.set_number(fixture.customers, 4, 1, 2.0, 0);
        fixture.flatten();
        fixture.store.recompute_changed();
        fixture.assert_equal();

        fixture
            .store
            .set_string(fixture.regions, 3, 1, "Renamed", 0);
        for row in 0..fixture.keys.len() {
            let customer = fixture.keys[row].filter(|&key| key < 9);
            if customer.is_some_and(|customer| fixture.customer_regions[customer] == Some(2)) {
                fixture
                    .store
                    .set_string(fixture.flat, row + 1, 0, "Renamed", 0);
            }
        }
        fixture.store.recompute_changed();
        fixture.assert_equal();
        fixture
            .store
            .set_string(fixture.regions, 3, 1, "Region 2", 0);
        fixture.flatten();
    }
}

#[test]
fn related_pivot_key_failures_recover_and_missing_relationships_show_ref() {
    let mut fixture = RelatedFixture::new(31);
    // An initially invalid key set must wake when a dimension key is repaired.
    fixture.store.set_string(fixture.customers, 9, 0, "c0", 0);
    fixture.install(2, &[SUM]);
    let value_error = FormulaError::Value.slot() as u32 + 1;
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        value_error
    );

    fixture.store.set_string(fixture.customers, 9, 0, "C8", 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();

    fixture.store.set_string(fixture.customers, 1, 1, "0", 0);
    fixture.store.recompute_changed();
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        value_error
    );
    fixture.store.clear_cell(fixture.customers, 1, 1, 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();

    // A many-side error is the related field's error, not a missing match.
    fixture.store.set_formula(fixture.orders, 2, 0, "=NA()", 0);
    fixture.store.set_formula(fixture.flat, 2, 0, "=NA()", 0);
    fixture.store.set_formula(fixture.flat, 2, 1, "=NA()", 0);
    fixture.store.recompute_changed();
    fixture.assert_equal();

    assert!(fixture.store.set_relationships(Vec::new()));
    let ref_error = FormulaError::Ref.slot() as u32 + 1;
    assert_eq!(
        fixture.store.pivot_status(fixture.model_output)[0],
        ref_error
    );
    assert!(fixture.store.set_relationships(
        [
            "r1",
            "orders",
            "customer",
            "customers",
            "id",
            "r2",
            "customers",
            "region",
            "regions",
            "id"
        ]
        .map(String::from)
        .to_vec(),
    ));
    fixture.assert_equal();

    // Malformed field indices must not access memory outside the virtual source.
    let payload = PivotPayload {
        source: fixture.flat,
        last_row: 31,
        last_col: 3,
        rows: &[0],
        value_field: 2,
        aggregations: &[SUM],
        anchor: (1, 0),
        ..PivotPayload::default()
    }
    .numbers();
    let mut model = payload;
    model.splice(1..7, [3.0, 1.0, 1.0, 2.0, 3.0]);
    assert!(fixture.store.set_pivots(
        fixture.regions,
        &model,
        ["overlap", "orders", "regions", "name"]
            .map(String::from)
            .to_vec()
    ));
    fixture.store.recompute_changed();
    // The field count is one but the value references field 2: reject as a
    // missing field, rather than accessing unrelated memory.
    assert_eq!(fixture.store.pivot_status(fixture.regions)[0], ref_error);
}

#[test]
fn related_pivot_output_over_a_related_table_spills() {
    let mut fixture = RelatedFixture::new(31);
    let payload = PivotPayload {
        source: fixture.flat,
        last_row: 31,
        last_col: 3,
        rows: &[0],
        value_field: 1,
        aggregations: &[SUM],
        anchor: (2, 1),
        ..PivotPayload::default()
    }
    .numbers();
    let mut model = payload;
    model.splice(1..7, [3.0, 1.0, 2.0, 2.0, 3.0, 4.0, 5.0]);
    let strings = ["related", "orders", "regions", "name", "orders", "amount"];
    assert!(fixture
        .store
        .set_pivots(fixture.regions, &model, strings.map(String::from).to_vec()));
    fixture.store.recompute_changed();

    let status = fixture.store.pivot_status(fixture.regions);
    assert_eq!(status[STATUS_ERROR], FormulaError::Spill.slot() as u32 + 1);
    assert_eq!(
        fixture
            .store
            .get_cell(fixture.regions, 2, 1)
            .string()
            .as_deref(),
        Some("Region 1")
    );
}

/// The fixture with named sheets, its SUM pivot at A1 of `Output`, and a
/// `Report` sheet for formulas that read the pivot:
/// `(store, source, output, report)`.
fn pivot_data_fixture() -> (CellStore, usize, usize, usize) {
    let (mut store, source, output) = fixture(12);
    let report = store.add_sheet(4, 20);
    store.set_sheet_name(source, "source", "Source");
    store.set_sheet_name(output, "output", "Output");
    store.set_sheet_name(report, "report", "Report");
    install(&mut store, source, output, 12, &[SUM]);
    (store, source, output, report)
}

fn report_cell(store: &mut CellStore, report: usize, formula: &str) -> CellOut {
    store.set_formula(report, 0, 0, formula, 0);
    store.recompute(report);
    store.get_cell(report, 0, 0)
}

/// GETPIVOTDATA reads the value cell that the field and item pairs name,
/// as on Microsoft's GETPIVOTDATA page: the data field by its source name or
/// its caption, the pivot by any cell of its output, and the pairs in any
/// order. Row `r` of the fixture is in region `r % 2` and quarter `r % 3`
/// and sells `r`.
#[test]
fn getpivotdata_reads_the_value_cell_of_the_named_items() {
    let (mut store, _, _, report) = pivot_data_fixture();
    let cases: &[(&str, f64)] = &[
        // Every row: 1 + 2 + ... + 12.
        ("=GETPIVOTDATA(\"Sales\",Output!A1)", 78.0),
        ("=GETPIVOTDATA(\"Sum of Sales\",Output!$C$4)", 78.0),
        ("=GETPIVOTDATA(\"sales\",Output!B2)", 78.0),
        ("=GETPIVOTDATA(\"sUM oF sALES\",Output!A1)", 78.0),
        // Odd rows: 1 + 3 + 5 + 7 + 9 + 11.
        ("=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1)", 36.0),
        // Rows divisible by 3: 3 + 6 + 9 + 12.
        ("=GETPIVOTDATA(\"Sales\",Output!A1,\"quarter\",0)", 30.0),
        // Odd rows in quarter 2: 5 + 11, with the pairs in either order.
        (
            "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1,\"Quarter\",2)",
            16.0,
        ),
        (
            "=GETPIVOTDATA(\"Sales\",Output!A1,\"Quarter\",2,\"Region\",1)",
            16.0,
        ),
        // A date item is its serial: 1900-01-02 is 2, so quarter 2 is
        // 2 + 5 + 8 + 11.
        (
            "=GETPIVOTDATA(\"Sales\",Output!A1,\"Quarter\",DATE(1900,1,2))",
            26.0,
        ),
    ];

    for &(formula, expected) in cases {
        assert_eq!(
            report_cell(&mut store, report, formula).num(),
            expected,
            "{formula}"
        );
    }
}

/// Microsoft's page: a pivot reference that holds no pivot, an item or
/// field the pivot does not show, and an unknown data field are `#REF!`.
#[test]
fn getpivotdata_shows_ref_for_what_the_pivot_does_not_show() {
    let (mut store, _, _, report) = pivot_data_fixture();
    for formula in [
        "=GETPIVOTDATA(\"Sales\",Output!Z20)",
        "=GETPIVOTDATA(\"Sales\",Report!B2)",
        "=GETPIVOTDATA(\"Count of Sales\",Output!A1)",
        "=GETPIVOTDATA(\"Units\",Output!A1)",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",7)",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Sales\",1)",
    ] {
        assert_eq!(
            report_cell(&mut store, report, formula).string().as_deref(),
            Some("#REF!"),
            "{formula}"
        );
    }
    assert_eq!(
        report_cell(
            &mut store,
            report,
            "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\")"
        )
        .string()
        .as_deref(),
        Some("#VALUE!")
    );
}

/// GETPIVOTDATA depends on its pivot, as in Excel; it is not volatile. An
/// edit that changes no pivot output does not recalculate it, so it reads
/// no output cell.
#[test]
fn getpivotdata_skips_edits_that_leave_its_pivot_unchanged() {
    let (mut store, _, output, report) = pivot_data_fixture();
    let formula = "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1)";
    assert_eq!(report_cell(&mut store, report, formula).num(), 36.0);
    let entry = store.sheets[report]
        .formulas
        .get((0, 0), &store.formula_slots)
        .expect("the formula is stored");
    assert!(!entry.volatile(), "GETPIVOTDATA is not volatile");
    let reads = store.pivot_output_reads(output, 0);

    store.set_number(report, 5, 3, 1.0, 0);
    store.recompute(report);

    assert_eq!(store.pivot_output_reads(output, 0), reads);
    assert_eq!(store.get_cell(report, 0, 0).num(), 36.0);
}

/// A new definition of its pivot recalculates GETPIVOTDATA: another
/// aggregation, then no pivot at the reference (`#REF!`), then the pivot
/// installed again after the formula.
#[test]
fn getpivotdata_follows_pivot_definition_changes() {
    let (mut store, source, output, report) = pivot_data_fixture();
    let formula = "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1)";
    assert_eq!(report_cell(&mut store, report, formula).num(), 36.0);

    // Six odd rows.
    let count = fixture_pivot(source, 12, &[COUNT]).numbers();
    assert!(store.set_pivots(output, &count, vec!["pivot".into()]));
    store.recompute(output);
    assert_eq!(store.get_cell(report, 0, 0).num(), 6.0);

    assert!(store.set_pivots(output, &[], Vec::new()));
    store.recompute(output);
    assert_eq!(
        store.get_cell(report, 0, 0).string().as_deref(),
        Some("#REF!")
    );

    install(&mut store, source, output, 12, &[SUM]);
    assert_eq!(store.get_cell(report, 0, 0).num(), 36.0);
}

/// A source edit recalculates GETPIVOTDATA once, after its pivot updates,
/// and a reader on the pivot's own sheet follows it too.
#[test]
fn getpivotdata_follows_source_edits_on_any_sheet() {
    let (mut store, source, output, report) = pivot_data_fixture();
    let formula = "=GETPIVOTDATA(\"Sales\",$A$1,\"Region\",0)";
    store.set_formula(output, 0, 20, formula, 0);
    let across = "=GETPIVOTDATA(\"Sales\",Output!B2)";
    assert_eq!(report_cell(&mut store, report, across).num(), 78.0);
    store.recompute(output);
    // Even rows: 2 + 4 + ... + 12.
    assert_eq!(store.get_cell(output, 0, 20).num(), 42.0);

    // Row 2 (region 0) sells 102 instead of 2.
    store.set_number(source, 2, SALES, 102.0, 0);
    store.recompute(source);

    assert_eq!(store.get_cell(output, 0, 20).num(), 142.0);
    assert_eq!(store.get_cell(report, 0, 0).num(), 178.0);
}

/// Fields of the sales fixture of [`sales_fixture`].
const DATE: usize = 0;
const SALES_REGION: usize = 1;
const AMOUNT: usize = 2;
const COST: usize = 3;
/// Wire codes after the value filters (see `Payload::groups`).
const GROUPED_FIELD: usize = 16_384;
const CALCULATED_FIELD: usize = 32_768;
const GROUP_DATES: f64 = 0.0;
const YEARS: f64 = 6.0;
const MONTHS: f64 = 4.0;
const AUTO_BOUNDS: [f64; 4] = [0.0; 4];
const SHOW_PERCENT_OF_TOTAL: f64 = 7.0;
const SHOW_RUNNING_TOTAL: f64 = 4.0;
const NO_BASE_ITEM: [f64; 3] = [0.0, 0.0, 0.0];

/// Four sales: 1/15/2024 East 10 (cost 4), 2/10/2024 East 20 (5),
/// 2/20/2024 West 30 (6) and 1/5/2025 West 40 (8), and an output sheet.
fn sales_fixture() -> (CellStore, usize, usize) {
    let mut store = CellStore::new();
    let source = store.add_sheet(4, 5);
    let output = store.add_sheet(8, 12);
    for (col, header) in ["Date", "Region", "Amount", "Cost"].iter().enumerate() {
        store.set_string(source, 0, col, header, 0);
    }
    let sales = [
        (45_306.0, "East", 10.0, 4.0),
        (45_332.0, "East", 20.0, 5.0),
        (45_342.0, "West", 30.0, 6.0),
        (45_662.0, "West", 40.0, 8.0),
    ];
    for (index, (date, region, amount, cost)) in sales.into_iter().enumerate() {
        let row = index + 1;
        store.set_number(source, row, DATE, date, 0);
        store.set_string(source, row, SALES_REGION, region, 0);
        store.set_number(source, row, AMOUNT, amount, 0);
        store.set_number(source, row, COST, cost, 0);
    }
    store.commit_sources();
    (store, source, output)
}

/// Installs `payload` with `strings` and recomputes the output.
fn install_sales(
    store: &mut CellStore,
    output: usize,
    payload: &PivotPayload<'_>,
    strings: &[&str],
) {
    let owned = strings.iter().map(|text| (*text).to_owned()).collect();
    assert!(
        store.set_pivots(output, &payload.numbers(), owned),
        "the pivot installs"
    );
    store.recompute(output);
}

/// The sum of Amount by `rows` over the sales fixture, with `calculations`.
fn sales_pivot(
    source: usize,
    rows: &'static [usize],
    calculations: &'static [f64],
) -> PivotPayload<'static> {
    PivotPayload {
        source,
        last_row: 4,
        last_col: COST,
        rows,
        value_field: AMOUNT,
        aggregations: &[SUM],
        calculations,
        ..PivotPayload::default()
    }
}

/// The text of the first seven cells of output column `col`, empty for a blank.
fn sales_column(store: &CellStore, output: usize, col: usize) -> Vec<String> {
    (0..7)
        .map(|row| {
            if store.get_cell(output, row, col).kind() == crate::types::KIND_EMPTY {
                String::new()
            } else {
                shown(store, output, row, col)
            }
        })
        .collect()
}

/// Years, then months of a date field: Excel's items `2024`, `Jan`, `Feb`.
#[test]
fn pivot_groups_dates_by_years_and_months() {
    let (mut store, source, output) = sales_fixture();
    let mut date_numbers = vec![2.0];
    for part in [YEARS, MONTHS] {
        date_numbers.extend([DATE as f64, GROUP_DATES, NO_NAME, part, 1.0]);
        date_numbers.extend(AUTO_BOUNDS);
    }
    date_numbers.extend([0.0, 0.0, 0.0]);
    let dates: &'static [f64] = date_numbers.leak();
    let by_month: &'static [usize] = &[GROUPED_FIELD, GROUPED_FIELD + 1];
    install_sales(
        &mut store,
        output,
        &sales_pivot(source, by_month, dates),
        &["pivot"],
    );
    assert_eq!(
        sales_column(&store, output, 0),
        [
            "Row Labels",
            "2024",
            "Jan",
            "Feb",
            "2025",
            "Jan",
            "Grand Total"
        ]
    );
    assert_eq!(
        sales_column(&store, output, 1)[2..],
        ["10", "50", "", "40", "100"]
    );
}

/// Show Values As, a calculated field and a sort by value, with Excel's
/// results.
#[test]
fn pivot_shows_values_as_calculates_fields_and_sorts_by_value() {
    let (mut store, source, output) = sales_fixture();
    let column = |store: &CellStore, col: usize| sales_column(store, output, col);

    // % of Grand Total, and Running Total In Region on a second copy.
    let mut show_numbers = vec![0.0, 0.0, 2.0, SHOW_PERCENT_OF_TOTAL, NO_NAME];
    show_numbers.extend(NO_BASE_ITEM);
    show_numbers.extend([SHOW_RUNNING_TOTAL, SALES_REGION as f64]);
    show_numbers.extend(NO_BASE_ITEM);
    show_numbers.push(0.0);
    let shows: &'static [f64] = show_numbers.leak();
    let payload = PivotPayload {
        aggregations: &[SUM, SUM],
        ..sales_pivot(source, &[SALES_REGION], shows)
    };
    install_sales(&mut store, output, &payload, &["pivot"]);
    assert_eq!(column(&store, 1)[1..4], ["0.3", "0.7", "1"]);
    assert_eq!(column(&store, 2)[1..4], ["30", "100", ""]);
    // An edit lays the output out again: East sells 10 more.
    store.set_number(source, 1, AMOUNT, 20.0, 0);
    store.recompute(source);
    assert_eq!(store.get_cell(output, 1, 1).num(), 40.0 / 110.0);
    assert_eq!(store.get_cell(output, 2, 1).num(), 70.0 / 110.0);
    assert_eq!(column(&store, 2)[1..3], ["40", "110"]);
    store.set_number(source, 1, AMOUNT, 10.0, 0);
    store.recompute(source);

    // Margin = (Amount - Cost) / Amount on the sums: East (30 - 9) / 30,
    // and the grand total (100 - 23) / 100, not the sum of the regions.
    let margin: &'static [f64] = &[0.0, 1.0, 1.0, 2.0, 0.0, 0.0];
    let payload = PivotPayload {
        value_field: CALCULATED_FIELD,
        ..sales_pivot(source, &[SALES_REGION], margin)
    };
    let strings = ["pivot", "Margin", "=(Amount - Cost) / Amount"];
    install_sales(&mut store, output, &payload, &strings);
    assert_eq!(
        column(&store, 1)[..4],
        ["Sum of Margin", "0.7", "0.8", "0.77"]
    );

    // Sort Largest to Smallest by Sum of Amount puts West (70) first.
    let by_value: &'static [f64] = &[0.0, 0.0, 0.0, 1.0, 0.0, SALES_REGION as f64, 0.0, 1.0, 0.0];
    let payload = sales_pivot(source, &[SALES_REGION], by_value);
    install_sales(&mut store, output, &payload, &["pivot"]);
    assert_eq!(column(&store, 0)[1..4], ["West", "East", "Grand Total"]);
}

/// One source row of Excel's report layouts: region, city (blank for
/// North), sales and year.
type LayoutRow = (&'static str, &'static str, f64, f64);

const LAYOUT_ROWS: [LayoutRow; 4] = [
    ("East", "Boston", 10.0, 2023.0),
    ("East", "NYC", 20.0, 2024.0),
    ("North", "", 5.0, 2024.0),
    ("West", "LA", 30.0, 2025.0),
];
const LAYOUT_REGION: usize = 0;
const LAYOUT_CITY: usize = 1;
const LAYOUT_SALES: usize = 2;
const LAYOUT_YEAR: usize = 3;

fn layout_store() -> (CellStore, usize, usize) {
    let mut store = CellStore::new();
    let source = store.add_sheet(4, LAYOUT_ROWS.len() + 1);
    let output = store.add_sheet(12, 30);
    for (col, header) in ["Region", "City", "Sales", "Year"].into_iter().enumerate() {
        store.set_string(source, 0, col, header, 0);
    }
    for (row, (region, city, sales, year)) in LAYOUT_ROWS.into_iter().enumerate() {
        store.set_string(source, row + 1, LAYOUT_REGION, region, 0);
        if !city.is_empty() {
            store.set_string(source, row + 1, LAYOUT_CITY, city, 0);
        }
        store.set_number(source, row + 1, LAYOUT_SALES, sales, 0);
        store.set_number(source, row + 1, LAYOUT_YEAR, year, 0);
    }
    store.commit_sources();
    (store, source, output)
}

/// A Sum of Sales pivot over [`LAYOUT_ROWS`] grouped by `rows`.
fn layout_pivot(source: usize, rows: &[usize]) -> PivotPayload<'_> {
    PivotPayload {
        source,
        last_row: LAYOUT_ROWS.len(),
        last_col: LAYOUT_YEAR,
        rows,
        value_field: LAYOUT_SALES,
        aggregations: &[SUM],
        ..PivotPayload::default()
    }
}

/// Installs `payload` on the empty sheet `output` and returns its output as
/// text, a blank cell as "".
fn installed_grid(
    store: &mut CellStore,
    output: usize,
    payload: &PivotPayload<'_>,
    strings: &[&str],
) -> Vec<Vec<String>> {
    assert!(
        store.set_pivots(output, &[], Vec::new()),
        "the old pivot goes"
    );
    store.recompute(output);
    let owned = strings.iter().map(|&text| text.to_owned()).collect();
    assert!(
        store.set_pivots(output, &payload.numbers(), owned),
        "the pivot installs"
    );
    store.recompute(output);

    let status = store.pivot_status(output);
    assert_eq!(status[STATUS_ERROR], 0, "the pivot computes");
    (0..status[STATUS_ROWS] as usize)
        .map(|row| {
            (0..status[STATUS_COLS] as usize)
                .map(|col| {
                    if store.get_cell(output, row, col).kind() == KIND_EMPTY {
                        String::new()
                    } else {
                        shown(store, output, row, col)
                    }
                })
                .collect()
        })
        .collect()
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| row.iter().map(|&cell| cell.to_owned()).collect())
        .collect()
}

/// An expected output, row by row.
type Grid = &'static [&'static [&'static str]];

const COMPACT_TOP: u32 = LEVEL_SUBTOTAL | LEVEL_SUBTOTAL_TOP;

/// A report layout case: its name, each row level's option bits, and the output.
type LayoutCase = (&'static str, u32, Grid);

/// Excel's report layouts over [`LAYOUT_ROWS`].
const REPORT_LAYOUTS: [LayoutCase; 5] = [
    (
        "compact, subtotals at the top",
        COMPACT_TOP,
        &[
            &["Row Labels", "Sum of Sales"],
            &["East", "30"],
            &["Boston", "10"],
            &["NYC", "20"],
            &["North", "5"],
            &["(blank)", "5"],
            &["West", "30"],
            &["LA", "30"],
            &["Grand Total", "65"],
        ],
    ),
    (
        "compact, subtotals at the bottom",
        LEVEL_SUBTOTAL,
        &[
            &["Row Labels", "Sum of Sales"],
            &["East", ""],
            &["Boston", "10"],
            &["NYC", "20"],
            &["East Total", "30"],
            &["North", ""],
            &["(blank)", "5"],
            &["North Total", "5"],
            &["West", ""],
            &["LA", "30"],
            &["West Total", "30"],
            &["Grand Total", "65"],
        ],
    ),
    (
        "outline, subtotals at the top",
        LEVEL_OUTLINE | COMPACT_TOP,
        &[
            &["Region", "City", "Sum of Sales"],
            &["East", "", "30"],
            &["", "Boston", "10"],
            &["", "NYC", "20"],
            &["North", "", "5"],
            &["", "(blank)", "5"],
            &["West", "", "30"],
            &["", "LA", "30"],
            &["Grand Total", "", "65"],
        ],
    ),
    (
        "tabular, repeated labels",
        LEVEL_TABULAR | LEVEL_SUBTOTAL | LEVEL_REPEAT_LABELS,
        &[
            &["Region", "City", "Sum of Sales"],
            &["East", "Boston", "10"],
            &["East", "NYC", "20"],
            &["East Total", "", "30"],
            &["North", "(blank)", "5"],
            &["North Total", "", "5"],
            &["West", "LA", "30"],
            &["West Total", "", "30"],
            &["Grand Total", "", "65"],
        ],
    ),
    (
        "compact, no subtotals, blank rows",
        LEVEL_BLANK_AFTER,
        &[
            &["Row Labels", "Sum of Sales"],
            &["East", ""],
            &["Boston", "10"],
            &["NYC", "20"],
            &["", ""],
            &["North", ""],
            &["(blank)", "5"],
            &["", ""],
            &["West", ""],
            &["LA", "30"],
            &["", ""],
            &["Grand Total", "65"],
        ],
    ),
];

/// Excel's report layouts
/// (<https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80>):
/// compact form indents inner items under their outer item in one column;
/// outline form gives each field its own column and each item its own row;
/// tabular form starts an item's label on its first child's row. Subtotals
/// show at the top of their group (in the item's own row) or at the bottom
/// as "<item> Total"; Repeat All Item Labels fills outer labels down; Blank
/// Rows adds a line after each outer item. An empty item is "(blank)".
#[test]
fn pivot_report_layouts_match_excel() {
    let (mut store, source, output) = layout_store();
    for (name, level, expected) in REPORT_LAYOUTS {
        let levels = [level; 2];
        let payload = PivotPayload {
            row_levels: &levels,
            ..layout_pivot(source, &[LAYOUT_REGION, LAYOUT_CITY])
        };
        let shown = installed_grid(&mut store, output, &payload, &["pivot"]);
        assert_eq!(shown, grid(expected), "{name}");
    }
}

/// Σ Values in the Rows area lists each value field under each item, and
/// the grand totals as "Total <value>"
/// (<https://support.microsoft.com/en-us/office/pivot-data-in-a-pivottable-or-pivotchart-b8592a65-87ee-44ec-a5c4-56c052206ab1>).
#[test]
fn pivot_values_on_rows_list_each_value_under_its_item() {
    let (mut store, source, output) = layout_store();
    let payload = PivotPayload {
        aggregations: &[SUM, COUNT],
        values_on_rows: Some(1),
        ..layout_pivot(source, &[LAYOUT_REGION])
    };
    let shown = installed_grid(&mut store, output, &payload, &["pivot"]);

    assert_eq!(
        shown[1..],
        grid(&[
            &["East", ""],
            &["Sum of Sales", "30"],
            &["Count of Sales", "2"],
            &["North", ""],
            &["Sum of Sales", "5"],
            &["Count of Sales", "1"],
            &["West", ""],
            &["Sum of Sales", "30"],
            &["Count of Sales", "1"],
            &["Total Sum of Sales", "65"],
            &["Total Count of Sales", "4"],
        ])
    );
}

/// A report filter's kept years, its caption and the grand total.
type PageCase = (&'static [f64], &'static str, &'static str);

/// A field in the Filters area shows as a report filter row above the
/// report, with "(All)", its one selected item, or "(Multiple Items)", and
/// a blank row below
/// (<https://support.microsoft.com/en-us/office/filter-data-in-a-pivottable-cc1ed287-3a97-4e95-b377-ddfafe79fa8f>).
#[test]
fn pivot_report_filters_show_their_selection_above_the_report() {
    let cases: [PageCase; 3] = [
        (&[2023.0, 2024.0, 2025.0], "(All)", "65"),
        (&[2024.0], "2024", "25"),
        (&[2023.0, 2024.0], "(Multiple Items)", "35"),
    ];
    let (mut store, source, output) = layout_store();
    for (keep, caption, total) in cases {
        let filters = [(LAYOUT_YEAR, keep)];
        let payload = PivotPayload {
            filters: &filters,
            ..layout_pivot(source, &[LAYOUT_REGION])
        };
        let shown = installed_grid(&mut store, output, &payload, &["pivot"]);
        assert_eq!(
            shown[..3],
            grid(&[
                &["Year", caption],
                &["", ""],
                &["Row Labels", "Sum of Sales"]
            ])
        );
        assert_eq!(
            shown.last(),
            Some(&vec!["Grand Total".to_owned(), total.to_owned()])
        );
    }

    // A source edit that brings a hidden year in changes "(All)".
    let filters = [(LAYOUT_YEAR, &[2023.0, 2024.0, 2025.0][..])];
    let payload = PivotPayload {
        filters: &filters,
        ..layout_pivot(source, &[LAYOUT_REGION])
    };
    installed_grid(&mut store, output, &payload, &["pivot"]);
    store.set_number(source, 4, LAYOUT_YEAR, 2026.0, 0);
    store.recompute(source);
    assert_eq!(shown(&store, output, 0, 1), "(Multiple Items)");
}

/// Excel's pivot table options "For empty cells show" fills a pair without data, and
/// "For error values show" replaces an error
/// (<https://support.microsoft.com/en-us/excel/pivottable-options>).
#[test]
fn pivot_shows_the_captions_for_empty_cells_and_errors() {
    let (mut store, source, output) = layout_store();
    // AVERAGE of a text field has no numbers: #DIV/0! in every pair.
    let payload = PivotPayload {
        columns: &[LAYOUT_YEAR],
        value_field: LAYOUT_CITY,
        aggregations: &[AVERAGE],
        captions: [1.0, 2.0],
        ..layout_pivot(source, &[LAYOUT_REGION])
    };
    let shown = installed_grid(&mut store, output, &payload, &["pivot", "-", "n/a"]);

    // Two header rows; East has 2023 and 2024, North only 2024.
    assert_eq!(shown[2][..3], ["East", "n/a", "n/a"]);
    assert_eq!(shown[3][..3], ["North", "-", "n/a"]);
}

/// Excel's `Product`, `StdDev`, `StdDevp`, `Var` and `Varp` summaries
/// (<https://support.microsoft.com/en-us/excel/change-the-summary-function-or-custom-calculation-for-a-field-in-a-pivottable>)
/// equal the worksheet functions over each item's numbers, through edits.
#[test]
fn pivot_product_and_deviation_summaries_match_the_worksheet_functions() {
    let (mut store, source, output) = layout_store();
    let payload = PivotPayload {
        aggregations: &[PRODUCT, STDEV, STDEVP, VAR, VARP],
        ..layout_pivot(source, &[LAYOUT_REGION])
    };
    let shown = installed_grid(&mut store, output, &payload, &["pivot"]);
    assert_eq!(
        shown[0],
        [
            "Row Labels",
            "Product of Sales",
            "StdDev of Sales",
            "StdDevp of Sales",
            "Var of Sales",
            "Varp of Sales"
        ]
    );

    let close = |store: &CellStore, row: usize, col: usize, expected: f64| {
        let actual = store.get_cell(output, row, col).num();
        assert!(
            (actual - expected).abs() < 1e-9,
            "({row}, {col}): {actual} vs {expected}"
        );
    };
    // East sells 10 and 20.
    close(&store, 1, 1, 200.0);
    close(&store, 1, 2, 50f64.sqrt());
    close(&store, 1, 3, 5.0);
    close(&store, 1, 4, 50.0);
    close(&store, 1, 5, 25.0);
    // North sells 5 once: the sample forms divide by zero.
    assert_eq!(shown[2][2], "#DIV/0!");
    assert_eq!(shown[2][4], "#DIV/0!");
    close(&store, 2, 3, 0.0);
    // The grand total over 10, 20, 5 and 30.
    close(&store, 4, 1, 30_000.0);
    close(&store, 4, 4, 368.75 / 3.0);
    close(&store, 4, 5, 368.75 / 4.0);

    // An edit updates them as a fresh build computes them.
    store.set_number(source, 1, LAYOUT_SALES, 12.0, 0);
    store.recompute(source);
    close(&store, 1, 1, 240.0);
    close(&store, 1, 4, 32.0);
}

/// An empty pivot table reserves Excel's placeholder box, 18 rows by 3
/// columns, so the overlap rules cover it
/// (<https://support.microsoft.com/en-us/excel/get-started/create-a-pivottable-to-analyze-worksheet-data>).
#[test]
fn empty_pivot_reserves_the_placeholder_box() {
    let (mut store, source, output) = layout_store();
    let payload = PivotPayload {
        aggregations: &[],
        ..layout_pivot(source, &[])
    };
    let shown = installed_grid(&mut store, output, &payload, &["pivot"]);
    assert_eq!((shown.len(), shown[0].len()), (18, 3));
}

/// Wire kind of a text item, whose value is a string slot.
const ITEM_TEXT: f64 = 2.0;
/// Area codes of `pivotCellPath`'s info (see `CellArea`).
const AREA_ROW_LABEL: u32 = 5;
const AREA_VALUE: u32 = 7;
const AREA_BLANK: u32 = 8;

/// What a pivot cell is and the source rows behind a value follow the
/// report layout: a compact label names its own item, a tabular one its
/// field's, a bottom subtotal its outer item, and Show Details lists the
/// rows a collapsed item's total counts
/// (<https://support.microsoft.com/en-us/excel/expand-collapse-or-show-details-in-a-pivottable-or-pivotchart>).
#[test]
fn pivot_cell_paths_and_detail_rows_follow_the_report_layout() {
    let (mut store, source, output) = layout_store();
    let compact = [COMPACT_TOP; 2];
    let payload = PivotPayload {
        row_levels: &compact,
        ..layout_pivot(source, &[LAYOUT_REGION, LAYOUT_CITY])
    };
    installed_grid(&mut store, output, &payload, &["pivot"]);
    let mut path = store.pivot_cell_path(output, 0, 3, 0);
    // NYC: a row label of the City field, depth 2, with its two row items.
    assert_eq!(
        path.take_numbers()[..7],
        [AREA_ROW_LABEL, 0, 1, 2, 0, 2, 0].map(f64::from)
    );
    assert_eq!(
        store.pivot_cell_path(output, 0, 1, 1).take_numbers()[0],
        f64::from(AREA_VALUE)
    );
    assert_eq!(store.pivot_detail_rows(output, 0, 1, 1), [0, 1], "East");
    assert_eq!(store.pivot_detail_rows(output, 0, 3, 1), [1], "NYC");
    assert_eq!(
        store.pivot_detail_rows(output, 0, 8, 1),
        [0, 1, 2, 3],
        "Grand Total"
    );
    assert!(
        store.pivot_detail_rows(output, 0, 2, 0).is_empty(),
        "a label lists none"
    );
    // Region items have buttons; City is innermost.
    assert_eq!(
        store.pivot_expand_buttons(output, 0, 0, 9),
        [1, 0, 0, 1, 4, 0, 0, 1, 6, 0, 0, 1]
    );
    assert_eq!(store.pivot_expand_buttons(output, 0, 5, 9), [6, 0, 0, 1]);

    let tabular = [LEVEL_TABULAR | LEVEL_SUBTOTAL; 2];
    let payload = PivotPayload {
        row_levels: &tabular,
        ..layout_pivot(source, &[LAYOUT_REGION, LAYOUT_CITY])
    };
    installed_grid(&mut store, output, &payload, &["pivot"]);
    // Row 3 is "East Total": its value lists East's rows; its blank City cell is blank.
    assert_eq!(
        store.pivot_detail_rows(output, 0, 3, 2),
        [0, 1],
        "East Total"
    );
    assert_eq!(
        store.pivot_cell_path(output, 0, 3, 1).take_numbers()[0],
        f64::from(AREA_BLANK)
    );
    // East's label starts on Boston's row, in the Region column.
    assert_eq!(store.pivot_expand_buttons(output, 0, 0, 3), [1, 0, 0, 1]);

    // A collapsed East shows one row with its total and keeps its rows.
    let collapsed = [1.0, LAYOUT_REGION as f64, 0.0, 1.0, ITEM_TEXT, 1.0];
    let payload = PivotPayload {
        row_levels: &compact,
        collapsed: &collapsed,
        ..layout_pivot(source, &[LAYOUT_REGION, LAYOUT_CITY])
    };
    let shown = installed_grid(&mut store, output, &payload, &["pivot", "East"]);
    assert_eq!(shown[2], ["North", "5"]);
    assert_eq!(
        store.pivot_detail_rows(output, 0, 1, 1),
        [0, 1],
        "collapsed East"
    );
    assert_eq!(&store.pivot_expand_buttons(output, 0, 1, 2), &[1, 0, 1, 1]);
}

/// Excel's manual item order: typing an item's name over another item's
/// label moves it there, and the field keeps that order; items the order
/// does not list follow in label order
/// (<https://support.microsoft.com/en-us/excel/rename-a-field-or-item-in-a-pivottable-or-pivotchart>).
#[test]
fn pivot_manual_item_order_puts_listed_items_first() {
    let (mut store, source, output) = layout_store();
    // West, then East; North is not listed and follows.
    let order = [
        1.0,
        LAYOUT_REGION as f64,
        2.0,
        ITEM_TEXT,
        1.0,
        ITEM_TEXT,
        2.0,
    ];
    let payload = PivotPayload {
        item_orders: &order,
        ..layout_pivot(source, &[LAYOUT_REGION])
    };
    let shown = installed_grid(&mut store, output, &payload, &["pivot", "West", "East"]);
    let labels: Vec<&str> = shown[1..].iter().map(|row| row[0].as_str()).collect();
    assert_eq!(labels, ["West", "East", "North", "Grand Total"]);
}
