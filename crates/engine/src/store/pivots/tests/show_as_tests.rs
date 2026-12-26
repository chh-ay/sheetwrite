//! Pivot date grouping, values shown as, calculated fields and sorting by value, over the sales fixture.

use super::*;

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
fn sales_fixture() -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let source = store.add_sheet(4, 5);
    let output = store.add_sheet(8, 12);
    for (column, header) in ["Date", "Region", "Amount", "Cost"].iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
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
fn install_sales(store: &mut CellStore, output: u32, payload: &PivotPayload<'_>, strings: &[&str]) {
    let owned = strings.iter().map(|text| (*text).to_owned()).collect();
    assert!(
        store.set_pivots(output, &payload.numbers(), owned),
        "the pivot installs"
    );
    store.recompute(output);
}

/// The sum of Amount by `rows` over the sales fixture, with `calculations`.
fn sales_pivot(
    source: u32,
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

/// The text of the first seven cells of output column `column`, empty for a blank.
fn sales_column(store: &CellStore, output: u32, column: usize) -> Vec<String> {
    (0..7)
        .map(|row| {
            if store.get_cell(output, row, column).kind() == KIND_EMPTY {
                String::new()
            } else {
                shown(store, output, row, column)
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

    // Verified in Excel, 26 December 2026: a month goes by its number or its shown text.
    let report = store.add_sheet(1, 1);
    store.set_sheet_name(output, "output", "Output");
    for (month, expected) in [
        ("2", "50"),
        ("\"Feb\"", "50"),
        ("\"February\"", "#REF!"),
        ("3", "#REF!"),
    ] {
        let formula = format!(
            "=GETPIVOTDATA(\"Amount\",Output!A1,\"Years (Date)\",2024,\"Months (Date)\",{month})"
        );
        store.set_formula(report, 0, 0, &formula, 0);
        store.recompute(report);
        assert_eq!(shown(&store, report, 0, 0), expected, "{month}");
    }
}

/// Show Values As, a calculated field and a sort by value, with Excel's
/// results.
#[test]
fn pivot_shows_values_as_calculates_fields_and_sorts_by_value() {
    let (mut store, source, output) = sales_fixture();
    let column = |store: &CellStore, column: usize| sales_column(store, output, column);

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
