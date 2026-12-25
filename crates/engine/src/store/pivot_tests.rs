//! Pivot table tests for the store, through the `setPivots` wire format. Like
//! the store's other `*_tests.rs` files, coverage leaves this file out. The
//! GETPIVOTDATA, show-values-as, report-layout and related-table tests are
//! child modules.

use super::pivots::STATUS_STRIDE;
use super::*;

mod getpivotdata_tests;
mod layout_tests;
mod payload;
mod related_tests;
mod show_as_tests;
mod update_tests;
use payload::FirstValueFilter;
pub(super) use payload::ModelSource;
pub(super) use payload::PivotPayload;

// Wire codes of `setPivots` (see `CellStore::set_pivots`), pinned here so the
// tests fail when the format changes.
const SOURCE_RANGE: f64 = 0.0;
const SOURCE_MODEL: f64 = 3.0;
const MEASURE_VALUE: f64 = 7.0;
const FILTER_NUMBER: f64 = 1.0;
const FILTER_TEXT: f64 = 2.0;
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

/// The fixture's source fields.
const REGION: usize = 0;
const QUARTER: usize = 1;
const SALES: usize = 2;

/// Fixture sizes for work counts: an edit that costs the same on both proves
/// its work does not grow with the source.
const WORK_FIXTURE_ROWS: [usize; 2] = [60, 600];

/// The fixture pivot: regions down, quarters across and one sales value field
/// per aggregation, over `rows` data rows of `source`.
fn fixture_pivot(source: u32, rows: usize, aggregations: &[u32]) -> PivotPayload<'_> {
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
pub(crate) fn fixture(rows: usize) -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let source = store.add_sheet(3, rows + 1);
    let output = store.add_sheet(32, rows + 10);

    for (column, header) in ["Region", "Quarter", "Sales"].iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
    }
    for row in 1..=rows {
        store.set_number(source, row, REGION, (row % 2) as f64, 0);
        store.set_number(source, row, QUARTER, (row % 3) as f64, 0);
        store.set_number(source, row, SALES, row as f64, 0);
    }
    store.commit_sources();

    (store, source, output)
}

/// Fills cells of `output` from A1 on.
pub(crate) fn make_fixture_pivot(store: &mut CellStore, source: u32, output: u32) {
    let pivot = fixture_pivot(source, 12, &[SUM]);
    assert!(store.set_pivots(output, &pivot.numbers(), vec!["pivot".into()]));
    store.recompute(output);
}

/// Installs the fixture pivot at A1 of `output` and requires its output.
pub(crate) fn install(store: &mut CellStore, source: u32, output: u32, rows: usize, kinds: &[u32]) {
    let payload = fixture_pivot(source, rows, kinds).numbers();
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
    edit: impl Fn(&mut CellStore, u32),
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
        let updates = store.pivot_aggregate_updates(SheetHandle::from_raw(output), 0);
        let reads = store.pivot_output_reads(SheetHandle::from_raw(output), 0);

        edit(&mut store, source);
        store.recompute(source);

        (
            store.pivot_aggregate_updates(SheetHandle::from_raw(output), 0) - updates,
            store.pivot_output_reads(SheetHandle::from_raw(output), 0) - reads,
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

/// A slicer or timeline click changes only the filters. Row `r` of the fixture sells `r`, so a filter
/// on Sales picks rows by number.
#[test]
fn pivot_filter_change_matches_a_fresh_pivot() {
    const ROWS: usize = 60;
    let sales = |from: usize| (from..=ROWS).map(|row| row as f64).collect::<Vec<_>>();
    let kept = [1, 11, 31].map(sales);
    let [every_sale, from_11, from_31] = kept.each_ref().map(|sales| [(SALES, sales.as_slice())]);
    let top_region = [(REGION, VALUE_TOP_ITEMS, 1.0)];
    let (mut store, source, output) = fixture(ROWS);
    let fresh = store.add_sheet(32, ROWS + 10);
    let plain = || fixture_pivot(source, ROWS, &[SUM]);
    let keep = |filters| PivotPayload { filters, ..plain() };
    let days = |date_filters| PivotPayload {
        date_filters,
        ..plain()
    };
    let top = |filters| PivotPayload {
        filters,
        value_filters: &top_region,
        ..plain()
    };

    // Whether the cache keeps its groups and moves only the rows that a filter adds or drops.
    // A date range leaves out the day after its last.
    let cases = [
        ("keep-list", keep(&every_sale), keep(&from_11), true, "1775"),
        (
            "date range",
            days(&[(SALES, 1.0, 60.0)]),
            days(&[(SALES, 11.0, 59.0)]),
            true,
            "1715",
        ),
        ("filter removed", keep(&from_11), plain(), false, "1830"),
        (
            "keep-list under a value filter",
            top(&every_sale),
            top(&from_31),
            false,
            "690",
        ),
    ];
    for (case, before, after, keeps_groups, total) in cases {
        let updates = [before, after].map(|pivot| {
            assert!(store.set_pivots(output, &pivot.numbers(), vec!["pivot".into()]));
            store.recompute(output);
            assert_matches_fresh_build(&mut store, output, fresh, &pivot.numbers(), case);
            store.pivot_aggregate_updates(SheetHandle::from_raw(output), 0)
        });
        // A rebuild would restart the count below the first build's.
        assert!(
            !keeps_groups || updates[1] > updates[0],
            "{case}: no rebuild"
        );

        // A keep-list adds report filter rows above the pivot.
        let total_row = (0..10)
            .find(|&row| shown(&store, output, row, 0) == "Grand Total")
            .expect("a grand total row");
        assert_eq!(shown(&store, output, total_row, 4), total, "{case}");
    }
}

/// Wire operators of the label and value filters the test uses.
const LABEL_GREATER: u32 = 8;
const LABEL_BETWEEN: u32 = 12;
const VALUE_GREATER: u32 = 2;
const VALUE_TOP_ITEMS: u32 = 8;

/// The output's cell text, or its number as text.
fn shown(store: &CellStore, sheet: u32, row: usize, column: usize) -> String {
    let cell = store.get_cell(sheet, row, column);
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
            .map(|(row, column)| shown(store, output, row, column))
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
    let (row, column) = (2, 1);
    let before = store.get_cell(output, row, column).num();

    store.set_recalculation_tracking(true);
    store.begin_mutation();
    store.set_number(source, 6, SALES, 106.0, 0);
    store.commit_sources();
    assert_ne!(
        store.get_cell(output, row, column).num(),
        before,
        "the edit changes the output"
    );

    // Chart tracking matches these rectangles; a cell listed twice is matched twice.
    let (cell_row, cell_col) = (u32::try_from(row).unwrap(), u32::try_from(column).unwrap());
    let report = store.recalculated_rects();
    let (rects, rest) = report.as_chunks::<5>();
    assert!(rest.is_empty(), "whole rectangles: {report:?}");
    assert!(
        rects.iter().any(|rect| rect[0] == output
            && (rect[1]..rect[2]).contains(&cell_row)
            && (rect[3]..rect[4]).contains(&cell_col)),
        "the changed output cell is reported: {report:?}"
    );
    let overlap = |left: &[u32; 5], right: &[u32; 5]| {
        left[0] == right[0]
            && left[1] < right[2]
            && right[1] < left[2]
            && left[3] < right[4]
            && right[3] < left[4]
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

/// Rows `r` and `r + 6` of the fixture share a region and a quarter: rows 2 and 8 hold 0.1 and 0.2,
/// rows 6 and 12 hold 1.5 and the edited number. Each step gives the sum of rows 6 and 12, `None` for
/// `#NUM!`.
#[test]
fn pivot_sums_stay_exact_through_edits() {
    const SALES_VALUES: [f64; 12] = [
        19.99, 0.1, 0.2, 0.3, 0.1, 1.5, 0.3, 0.2, 0.1, 19.99, 0.2, 0.3,
    ];
    let steps = [
        ("0.1 leaves its pair", 2, None, Some(1.8)),
        ("a large number joins", 12, Some(1e16), Some(1e16 + 2.0)),
        ("the large number leaves", 12, None, Some(1.5)),
        ("0.1 returns", 2, Some(0.1), Some(1.5)),
        (
            "the largest number joins",
            6,
            Some(f64::MAX),
            Some(f64::MAX),
        ),
        ("the pair overflows", 12, Some(f64::MAX), None),
        ("one largest number leaves", 6, None, Some(f64::MAX)),
        ("the other largest number leaves", 12, None, Some(0.0)),
    ];
    for aggregation in [SUM, AVERAGE] {
        let (mut store, source, output) = fixture(12);
        for (row, sales) in SALES_VALUES.into_iter().enumerate() {
            store.set_number(source, row + 1, SALES, sales, 0);
        }
        store.commit_sources();
        install(&mut store, source, output, 12, &[aggregation]);
        let fresh = store.add_sheet(32, 22);
        let payload = fixture_pivot(source, 12, &[aggregation]).numbers();

        for (step, row, sales, sum) in steps {
            match sales {
                Some(amount) => store.set_number(source, row, SALES, amount, 0),
                None => store.clear_cell(source, row, SALES, 0),
            }
            store.recompute_changed();

            assert_matches_fresh_build(&mut store, output, fresh, &payload, step);
            if aggregation == SUM {
                let cell = store.get_cell(output, 2, 1);
                let shown = cell.string().is_none().then(|| cell.num());
                assert_eq!(shown, sum, "{step}");
            }
        }
    }
}

/// The regions that one pass writes, by row, and the items after it.
type NamingEdit<'a> = (&'a [(usize, &'a str)], &'a [&'a str]);

/// Texts that differ in case are one item, named as its first row writes it.
#[test]
fn pivot_text_items_are_named_by_their_first_remaining_row() {
    let (mut store, source, output) = fixture(6);
    for (row, key) in (1..).zip(["apple", "Pear", "zebra", "pear", "Apple", "Pear"]) {
        store.set_string(source, row, REGION, key, 0);
    }
    store.commit_sources();
    install(&mut store, source, output, 6, &[SUM]);

    let edits: [NamingEdit<'_>; 6] = [
        (&[], &["apple", "Pear", "zebra"]),
        (&[(1, "banana")], &["Apple", "banana", "Pear", "zebra"]),
        (&[(2, "PEAR"), (1, "aPPLE")], &["aPPLE", "PEAR", "zebra"]),
        (&[(1, "APPLE")], &["APPLE", "PEAR", "zebra"]),
        // The naming row and the next one leave together, then empty their new item together.
        (
            &[(1, "kiwi"), (2, "KIWI")],
            &["Apple", "kiwi", "pear", "zebra"],
        ),
        (
            &[(1, "fig"), (2, "FIG")],
            &["Apple", "fig", "pear", "zebra"],
        ),
    ];
    for (cells, expected) in edits {
        for &(row, key) in cells {
            store.set_string(source, row, REGION, key, 0);
        }
        store.recompute(source);

        let labels: Vec<_> = (2..=expected.len() + 2)
            .map(|row| shown(&store, output, row, 0))
            .collect();
        assert_eq!(labels, [expected, &["Grand Total"]].concat(), "{cells:?}");
    }
}

#[test]
fn pivot_status_reports_no_output_when_a_source_cell_blocks_the_anchor() {
    let (mut store, source, output) = fixture(12);
    store.set_number(output, 0, 0, 5.0, 0);
    let payload = fixture_pivot(source, 12, &[SUM]).numbers();

    assert!(store.set_pivots(output, &payload, vec!["pivot".into()]));
    store.recompute(output);

    let spill = spill_status();
    assert_eq!(store.pivot_status(output), [spill, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(store.get_cell(output, 0, 0).num(), 5.0);

    // An empty anchor shows the error itself, so the engine owns that cell.
    store.clear_cell(output, 0, 0, 0);
    store.set_number(output, 2, 1, 9.0, 0);
    store.recompute(output);

    assert_eq!(store.pivot_status(output), [spill, 0, 0, 1, 1, 0, 0, 0, 0]);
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
    assert!(metadata(&store) < retained - cache_bytes.div_euclid(2));
    assert_eq!(store.get_cell(output, 2, 1).kind(), KIND_EMPTY);
}

/// Column of a chart copy's anchor, as core sends it: right of the last column of every sheet.
const UNPLACED_COL: u32 = 1 << 30;

/// Checks that the copy (pivot 1 on `output`) computes without placing:
/// both pivots show no error, and each value of the copy, which has no total
/// row or column, equals the placed pivot's cell for the same region and
/// quarter.
fn assert_copy_matches_placed(store: &CellStore, output: u32) {
    let status = store.pivot_status(output);
    assert_eq!(status[STATUS_ERROR], 0, "the placed pivot computes");
    assert_eq!(status[STATUS_STRIDE + STATUS_ERROR], 0, "the copy computes");

    let mut copy = store.pivot_output(output, 1);
    let layout: Vec<usize> = copy
        .layout()
        .into_iter()
        .map(|count| count as usize)
        .collect();
    let (rows, columns, header_rows, label_cols) = (layout[0], layout[1], layout[2], layout[3]);
    assert_eq!(
        (rows - header_rows, columns - label_cols),
        (2, 3),
        "the copy has two regions by three quarters"
    );

    let numbers = copy.take_numbers();
    for row in header_rows..rows {
        for column in label_cols..columns {
            let placed = store.get_cell(output, row, column).num();
            assert_eq!(
                numbers[row * columns + column],
                placed,
                "cell ({row}, {column})"
            );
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
#[expect(
    clippy::type_complexity,
    reason = "a literal table, one source row per line"
)]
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
    tabular: bool,
}

impl LevelCase {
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
}

/// [`LEVEL_ROWS`] on a source sheet, and two empty sheets: `(store, source, output, fresh)`.
fn level_store() -> (CellStore, u32, u32, u32) {
    let mut store = CellStore::new();
    let source = store.add_sheet(LEVEL_HEADERS.len(), LEVEL_ROWS.len() + 1);
    let output = store.add_sheet(LEVEL_SHEET_COLS, LEVEL_SHEET_ROWS);
    let fresh = store.add_sheet(LEVEL_SHEET_COLS, LEVEL_SHEET_ROWS);

    for (column, header) in LEVEL_HEADERS.into_iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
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

    (store, source, output, fresh)
}

/// Requires the pivot on `output`, updated edit by edit, to show what `payload` shows when it is built
/// anew on `fresh`.
fn assert_matches_fresh_build(
    store: &mut CellStore,
    output: u32,
    fresh: u32,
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
    let (rows, columns) = (status[STATUS_ROWS] as usize, status[STATUS_COLS] as usize);
    for row in 0..rows {
        for column in 0..columns {
            let incremental = store.get_cell(output, row, column);
            let built = store.get_cell(fresh, row, column);
            assert_eq!(
                incremental.string(),
                built.string(),
                "{context}, {row}, {column}"
            );
            assert_eq!(incremental.num(), built.num(), "{context}, {row}, {column}");
        }
    }
}

/// What an edit does, its row and column, and the text or number it writes.
type SourceEdit = (&'static str, usize, usize, Result<&'static str, f64>);

#[test]
fn pivot_multi_level_layout_matches_a_fresh_pivot_through_group_edits() {
    let case = |row_fields, descending_field, aggregation, tabular| LevelCase {
        row_fields,
        descending_field,
        aggregation,
        tabular,
    };
    let cases = [
        case(&[0, 1], 1, MAX, true),
        case(&[0, 1, 2], 1, SUM, true),
        case(&[0, 1, 2], 0, MIN, true),
        case(&[0, 1], 1, COUNT, true),
        case(&[0, 1], 0, COUNTA, false),
        case(&[0, 1, 2], 1, DISTINCT_COUNT, false),
    ];
    // Emptying a group with no new group in the same edit is the only change that needs the
    // removal alone to lay the output out again. Row 1 is the label row of column key 1.
    let text = |step, row, column, text| (step, row, column, Ok(text));
    let number = |step, row, column, number| (step, row, column, Err(number));
    let edits: [SourceEdit; 10] = [
        text("new leaf group", 2, 1, "Trondheim"),
        text("row moves to another parent", 6, 0, "South"),
        text("whole group emptied", 12, 0, "East"),
        text("new top-level group", 7, 0, "Central"),
        text("label row changes case", 1, 1, "OSLO"),
        number("column label row moves", 1, LEVEL_QUARTER, 2.0),
        number("row filtered out", 3, LEVEL_FLAG, 3.0),
        number("whole group filtered out", 8, LEVEL_FLAG, 3.0),
        number("moved group filtered out", 12, LEVEL_FLAG, 3.0),
        number("row filtered in", 4, LEVEL_FLAG, 1.0),
    ];

    for case in cases {
        let (mut store, source, output, fresh) = level_store();
        let payload = case.payload();
        assert!(store.set_pivots(output, &payload, vec!["pivot".into()]));
        store.recompute_changed();

        for (step, row, column, value) in edits {
            match value {
                Ok(text) => store.set_string(source, row, column, text, 0),
                Err(number) => store.set_number(source, row, column, number, 0),
            }
            store.recompute_changed();

            let context = format!("{:?}, {step}", case.row_fields);
            assert_matches_fresh_build(&mut store, output, fresh, &payload, &context);
        }

        if matches!(case.aggregation, COUNT | COUNTA) {
            let status = store.pivot_status(output);
            let (rows, columns) = (status[STATUS_ROWS] as usize, status[STATUS_COLS] as usize);
            let total = store.get_cell(output, rows - 1, columns - 1).num();
            assert_eq!(total, 8.0, "the rows that the filter keeps");
        }
    }
}
