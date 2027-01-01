//! Pivot updates that must show what a new pivot over the same data shows.

use super::*;
use crate::tests::live_bytes::live_bytes;

const SHOW_DIFFERENCE: f64 = 1.0;
const SHOW_RUNNING_TOTAL: f64 = 4.0;
const PREVIOUS_ITEM: [f64; 3] = [0.0, 0.0, 0.0];
const VALUE_TOP_SUM: u32 = 10;

/// A source row's region, quarter and sales.
type Sale = (Option<f64>, f64, f64);

/// A field and the values its filter keeps.
type Filter<'a> = (usize, &'a [f64]);

/// A store with `rows` on its source sheet, and an empty output sheet.
fn sales_by_region(rows: &[Sale]) -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let source = store.add_sheet(3, rows.len() + 1);
    let output = store.add_sheet(8, 20);
    for (column, header) in ["Region", "Quarter", "Sales"].iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
    }
    for (index, &(region, quarter, sales)) in rows.iter().enumerate() {
        if let Some(number) = region {
            store.set_number(source, index + 1, REGION, number, 0);
        }
        store.set_number(source, index + 1, QUARTER, quarter, 0);
        store.set_number(source, index + 1, SALES, sales, 0);
    }
    store.commit_sources();
    (store, source, output)
}

fn show(store: &mut CellStore, output: u32, pivot: &PivotPayload<'_>) {
    assert!(store.set_pivots(output, &pivot.numbers(), vec!["pivot".into()]));
    store.commit_sources();
}

fn column(
    store: &CellStore,
    output: u32,
    column: usize,
    rows: std::ops::Range<usize>,
) -> Vec<String> {
    rows.map(|row| {
        if store.get_cell(output, row, column).kind() == KIND_EMPTY {
            String::new()
        } else {
            shown(store, output, row, column)
        }
    })
    .collect()
}

/// The regions and a Show Values As `calculation` of their sales 3, 7 and,
/// without a region, 11, sorted Z to A.
fn descending_regions(calculation: f64) -> [Vec<String>; 2] {
    let (mut store, source, output) = sales_by_region(&[
        (Some(1.0), 1.0, 3.0),
        (Some(2.0), 1.0, 7.0),
        (None, 1.0, 11.0),
    ]);
    let mut calculations = vec![0.0, 0.0, 1.0, calculation, REGION as f64];
    calculations.extend(PREVIOUS_ITEM);
    calculations.push(0.0);
    let pivot = PivotPayload {
        columns: &[],
        descending_rows: &[REGION],
        calculations: &calculations,
        ..fixture_pivot(source, 3, &[SUM])
    };
    show(&mut store, output, &pivot);
    [0, 1].map(|index| column(&store, output, index, 1..4))
}

#[test]
fn running_total_follows_the_order_shown() {
    assert_eq!(
        descending_regions(SHOW_RUNNING_TOTAL),
        [["(blank)", "2", "1"], ["11", "18", "21"]]
    );
}

#[test]
fn difference_from_previous_follows_the_order_shown() {
    assert_eq!(
        descending_regions(SHOW_DIFFERENCE),
        [["(blank)", "2", "1"], ["", "-4", "-4"]]
    );
}

#[test]
fn report_filter_caption_follows_the_filter() {
    let (mut store, source, output) = fixture(60);
    let mut caption_with = |keep: &[f64]| {
        let pivot = PivotPayload {
            columns: &[],
            filters: &[(QUARTER, keep)],
            ..fixture_pivot(source, 60, &[SUM])
        };
        show(&mut store, output, &pivot);
        shown(&store, output, 0, 1)
    };
    assert_eq!(caption_with(&[1.0, 2.0]), "(Multiple Items)");
    assert_eq!(caption_with(&[]), "(All)");
    assert_eq!(caption_with(&[1.0, 2.0]), "(Multiple Items)");
    assert_eq!(caption_with(&[1.0]), "1");
    assert_eq!(caption_with(&[1.0, 2.0]), "(Multiple Items)");
}

/// A field and the items that its filter keeps, or the ones that it leaves out.
type ChosenItems<'a> = (&'a [Filter<'a>], &'a [Filter<'a>]);

/// As recorded in Excel 16.0.20625: `A` 10, `B` 20, `C` 30, `A` 40 and `D` 50, here with the
/// numbers 1 to 4, and then the second `A` becomes a new item.
#[test]
fn a_new_item_counts_unless_only_some_items_were_chosen() {
    const NEW: f64 = 9.0;
    let all: ChosenItems<'_> = (&[(REGION, &[])], &[]);
    let without_b: ChosenItems<'_> = (&[(REGION, &[1.0, 3.0, 4.0])], &[]);
    let without_b_with_new: ChosenItems<'_> = (&[], &[(REGION, &[2.0])]);
    let only_a: ChosenItems<'_> = (&[(REGION, &[1.0])], &[]);

    for (chosen, caption, before, after) in [
        (all, "(All)", "150", "150"),
        (without_b, "(Multiple Items)", "130", "90"),
        (without_b_with_new, "(Multiple Items)", "130", "130"),
        (only_a, "1", "50", "10"),
    ] {
        for rows in [&[QUARTER][..], &[REGION]] {
            let (mut store, source, output) = sales_by_region(&[
                (Some(1.0), 1.0, 10.0),
                (Some(2.0), 1.0, 20.0),
                (Some(3.0), 1.0, 30.0),
                (Some(1.0), 1.0, 40.0),
                (Some(4.0), 1.0, 50.0),
            ]);
            store.set_formula(output, 19, 7, "=GETPIVOTDATA(\"Sales\",A1)", 0);
            let (filters, left_out) = chosen;
            let pivot = PivotPayload {
                rows,
                columns: &[],
                filters,
                left_out,
                ..fixture_pivot(source, 5, &[SUM])
            };
            show(&mut store, output, &pivot);
            let total = |store: &CellStore| shown(store, output, 19, 7);
            assert_eq!(total(&store), before, "{caption} over {rows:?}");

            store.set_number(source, 4, REGION, NEW, 0);
            store.commit_sources();
            assert_eq!(total(&store), after, "{caption} over {rows:?}");
            if rows == [QUARTER] {
                assert_eq!(shown(&store, output, 0, 1), caption);
            }
        }
    }
}

/// With one item chosen, a report filter shows it also when the source holds nothing else.
#[test]
fn a_chosen_item_stays_chosen_when_it_is_the_only_one() {
    let (mut store, source, output) =
        sales_by_region(&[(Some(1.0), 1.0, 3.0), (Some(2.0), 1.0, 4.0)]);
    let one_region = "=GETPIVOTDATA(\"Sales\",A1,\"Region\",1)";
    store.set_formula(output, 19, 7, one_region, 0);
    let pivot = PivotPayload {
        rows: &[QUARTER],
        columns: &[],
        filters: &[(REGION, &[1.0])],
        ..fixture_pivot(source, 2, &[SUM])
    };
    show(&mut store, output, &pivot);
    let seen =
        |store: &CellStore| [(0, 1), (19, 7)].map(|(row, col)| shown(store, output, row, col));
    assert_eq!(seen(&store), ["1", "3"]);

    store.set_number(source, 2, REGION, 1.0, 0);
    store.commit_sources();
    assert_eq!(seen(&store), ["1", "7"]);
}

#[test]
fn report_filter_names_follow_the_filtered_fields() {
    let (mut store, source, output) =
        sales_by_region(&[(Some(1.0), 1.0, 3.0), (Some(2.0), 1.0, 3.0)]);
    let mut names_with = |filters: &[Filter<'_>]| {
        let pivot = PivotPayload {
            columns: &[],
            filters,
            ..fixture_pivot(source, 2, &[SUM])
        };
        show(&mut store, output, &pivot);
        column(&store, output, 0, 0..filters.len())
    };

    let quarter: Filter<'_> = (QUARTER, &[1.0]);
    let sales: Filter<'_> = (SALES, &[3.0]);
    assert_eq!(names_with(&[quarter]), ["Quarter"]);
    assert_eq!(names_with(&[sales]), ["Sales"]);
    assert_eq!(names_with(&[quarter, sales]), ["Quarter", "Sales"]);
    assert_eq!(names_with(&[sales, quarter]), ["Sales", "Quarter"]);
}

#[test]
fn value_filtered_pivot_does_not_grow_with_edits() {
    let (mut store, source, output) = fixture(60);
    let pivot = PivotPayload {
        value_filters: &[(REGION, VALUE_TOP_ITEMS, 1.0)],
        ..fixture_pivot(source, 60, &[SUM])
    };
    show(&mut store, output, &pivot);
    let mut live_after = |edits: u32| {
        for edit in 0..edits {
            store.set_number(source, 1, SALES, f64::from(edit % 7), 0);
            store.commit_sources();
        }
        live_bytes()
    };
    assert_eq!(live_after(10), live_after(2_000));
}

/// Items with sales 5, 3, 3, 3 and 1, in Excel: a count keeps every item
/// tied at the limit, a sum stops at the item that reaches it.
#[test]
fn top_items_keep_every_tie_and_top_sum_splits_one() {
    let (mut store, source, output) = sales_by_region(&[
        (Some(4.0), 1.0, 5.0),
        (Some(3.0), 1.0, 3.0),
        (Some(2.0), 1.0, 3.0),
        (Some(1.0), 1.0, 3.0),
        (Some(5.0), 1.0, 1.0),
    ]);
    let mut regions_with = |rule: u32, limit: f64| {
        let pivot = PivotPayload {
            columns: &[],
            value_filters: &[(REGION, rule, limit)],
            ..fixture_pivot(source, 5, &[SUM])
        };
        show(&mut store, output, &pivot);
        column(&store, output, 0, 1..5)
    };
    assert_eq!(regions_with(VALUE_TOP_ITEMS, 2.0), ["1", "2", "3", "4"]);
    assert_eq!(
        regions_with(VALUE_TOP_SUM, 8.0)[..3],
        ["1", "4", "Grand Total"]
    );
}

/// The filter takes out region 2's first row while its other row moves to
/// another region and another column.
#[test]
fn row_edited_as_the_filter_changes_moves_once() {
    let (mut store, source, output) = sales_by_region(&[
        (Some(2.0), 2.0, 8.0),
        (Some(1.0), 1.0, 20.0),
        (Some(2.0), 3.0, 11.0),
    ]);
    let pivot = |keep: &'static [f64]| {
        PivotPayload {
            columns: &[SALES],
            filters: &[(QUARTER, keep)],
            ..fixture_pivot(source, 3, &[SUM])
        }
        .numbers()
    };
    assert!(store.set_pivots(output, &pivot(&[1.0, 2.0, 3.0]), vec!["pivot".into()]));
    store.commit_sources();

    store.set_number(source, 3, REGION, 3.0, 0);
    store.set_number(source, 3, SALES, 9.0, 0);
    assert!(store.set_pivots(output, &pivot(&[1.0, 3.0]), vec!["pivot".into()]));
    store.commit_sources();

    assert_eq!(column(&store, output, 0, 4..7), ["1", "3", "Grand Total"]);
    assert_eq!(column(&store, output, 1, 4..7), ["", "9", "9"]);
    assert_eq!(column(&store, output, 2, 4..7), ["20", "", "20"]);
}
