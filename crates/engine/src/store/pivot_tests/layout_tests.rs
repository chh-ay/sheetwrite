//! Pivot report layouts against Excel's: compact, outline and tabular forms, values on rows, report filters, captions, summaries, and cell paths.

use super::*;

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

fn layout_store() -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let source = store.add_sheet(4, LAYOUT_ROWS.len() + 1);
    let output = store.add_sheet(12, 30);
    for (column, header) in ["Region", "City", "Sales", "Year"].into_iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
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
fn layout_pivot(source: u32, rows: &[usize]) -> PivotPayload<'_> {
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
    output: u32,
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
    output_grid(store, output)
}

/// The output of the pivot on sheet `output` as text, a blank cell as "".
fn output_grid(store: &CellStore, output: u32) -> Vec<Vec<String>> {
    let status = store.pivot_status(output);
    assert_eq!(status[STATUS_ERROR], 0, "the pivot computes");
    (0..status[STATUS_ROWS] as usize)
        .map(|row| {
            (0..status[STATUS_COLS] as usize)
                .map(|column| {
                    if store.get_cell(output, row, column).kind() == KIND_EMPTY {
                        String::new()
                    } else {
                        shown(store, output, row, column)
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

/// A region, one of its cities, and the city's sale of kind B and of C.
type CitySales = (&'static str, &'static str, f64, f64);

const CITY_SALES: [CitySales; 6] = [
    ("East", "Aa", 10.0, 20.0),
    ("East", "Bb", 30.0, 40.0),
    ("North", "Cc", 50.0, 60.0),
    ("North", "Dd", 70.0, 80.0),
    ("West", "Ee", 90.0, 100.0),
    ("West", "Ff", 110.0, 120.0),
];

/// A pivot's output cells as text, and its +/- buttons.
struct ShownPivot {
    cells: Vec<Vec<String>>,
    buttons: Vec<u32>,
}

/// The output of a pivot of Sum and Count of Sales over [`CITY_SALES`] with
/// `collapsed` regions, and its +/- buttons.
fn city_pivot(collapsed: &[&str], overrides: PivotPayload<'_>) -> ShownPivot {
    let mut store = CellStore::new();
    let source = store.add_sheet(4, 2 * CITY_SALES.len() + 1);
    let output = store.add_sheet(16, 50);
    for (column, header) in ["Region", "City", "Kind", "Sales"].into_iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
    }
    for (city, (region, name, sales_b, sales_c)) in CITY_SALES.into_iter().enumerate() {
        for (offset, (kind, sales)) in [("B", sales_b), ("C", sales_c)].into_iter().enumerate() {
            let row = 2 * city + offset + 1;
            store.set_string(source, row, 0, region, 0);
            store.set_string(source, row, 1, name, 0);
            store.set_string(source, row, 2, kind, 0);
            store.set_number(source, row, 3, sales, 0);
        }
    }

    let mut wire = vec![1.0, 0.0, 0.0, collapsed.len() as f64];
    for (index, _) in collapsed.iter().enumerate() {
        wire.extend([ITEM_TEXT, (index + 1) as f64]);
    }
    let payload = PivotPayload {
        source,
        last_row: 2 * CITY_SALES.len(),
        last_col: 3,
        value_field: 3,
        aggregations: &[SUM, COUNT],
        collapsed: &wire,
        ..overrides
    };
    let mut texts = vec!["pivot"];
    texts.extend(collapsed);

    let cells = installed_grid(&mut store, output, &payload, &texts);
    let handle = SheetHandle::from_raw(output);
    let buttons = store.pivot_expand_buttons(handle, 0, 0, cells.len());
    ShownPivot { cells, buttons }
}

/// A collapsed item keeps one line per value field below it, as Excel
/// 16.0.20625 shows it.
#[test]
fn pivot_collapsed_items_keep_their_values_on_rows() {
    let by_region_and_city = || PivotPayload {
        rows: &[0, 1],
        columns: &[2],
        row_levels: &[COMPACT_TOP; 2],
        values_on_rows: Some(2),
        ..PivotPayload::default()
    };

    assert_eq!(
        city_pivot(&["North"], by_region_and_city()).cells[1..],
        grid(&[
            &["Row Labels", "B", "C", "Grand Total"],
            &["East", "", "", ""],
            &["Aa", "", "", ""],
            &["Sum of Sales", "10", "20", "30"],
            &["Count of Sales", "1", "1", "2"],
            &["Bb", "", "", ""],
            &["Sum of Sales", "30", "40", "70"],
            &["Count of Sales", "1", "1", "2"],
            &["East Sum of Sales", "40", "60", "100"],
            &["East Count of Sales", "2", "2", "4"],
            &["North", "", "", ""],
            &["Sum of Sales", "120", "140", "260"],
            &["Count of Sales", "2", "2", "4"],
            &["West", "", "", ""],
            &["Ee", "", "", ""],
            &["Sum of Sales", "90", "100", "190"],
            &["Count of Sales", "1", "1", "2"],
            &["Ff", "", "", ""],
            &["Sum of Sales", "110", "120", "230"],
            &["Count of Sales", "1", "1", "2"],
            &["West Sum of Sales", "200", "220", "420"],
            &["West Count of Sales", "2", "2", "4"],
            &["Total Sum of Sales", "360", "420", "780"],
            &["Total Count of Sales", "6", "6", "12"],
        ])
    );
    assert_eq!(
        city_pivot(&["East", "North", "West"], by_region_and_city()).cells[1..],
        grid(&[
            &["Row Labels", "B", "C", "Grand Total"],
            &["East", "", "", ""],
            &["Sum of Sales", "40", "60", "100"],
            &["Count of Sales", "2", "2", "4"],
            &["North", "", "", ""],
            &["Sum of Sales", "120", "140", "260"],
            &["Count of Sales", "2", "2", "4"],
            &["West", "", "", ""],
            &["Sum of Sales", "200", "220", "420"],
            &["Count of Sales", "2", "2", "4"],
            &["Total Sum of Sales", "360", "420", "780"],
            &["Total Count of Sales", "6", "6", "12"],
        ])
    );
}

/// In tabular form a collapsed item starts on its first value's line. The
/// levels it hides show no label there and no +/- button.
#[test]
fn pivot_collapsed_items_hide_their_inner_levels_in_tabular_form() {
    let ShownPivot { cells, buttons } = city_pivot(
        &["North"],
        PivotPayload {
            rows: &[0, 1, 2],
            row_levels: &[LEVEL_TABULAR; 3],
            values_on_rows: Some(3),
            ..PivotPayload::default()
        },
    );

    let north = cells.iter().position(|row| row[0] == "North").unwrap();
    assert_eq!(
        cells[north..north + 3],
        grid(&[
            &["North", "", "", "Sum of Sales", "260"],
            &["", "", "", "Count of Sales", "4"],
            &["West", "Ee", "B", "Sum of Sales", "90"],
        ])
    );
    let row = u32::try_from(north).unwrap();
    let of_north: Vec<_> = buttons
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|button| (row..row + 2).contains(&button[0]))
        .collect();
    assert_eq!(of_north, [&[row, 0, 1, 1]]);
}

/// A report filter's kept years, its caption, the grand total, and what
/// GETPIVOTDATA returns for the year 2024.
type PageCase = (&'static [f64], &'static str, &'static str, &'static str);

/// A field in the Filters area shows as a report filter row above the
/// report, with "(All)", its one selected item, or "(Multiple Items)", and
/// a blank row below
/// (<https://support.microsoft.com/en-us/office/filter-data-in-a-pivottable-cc1ed287-3a97-4e95-b377-ddfafe79fa8f>).
/// GETPIVOTDATA finds a report filter's item only when the filter shows
/// that one item (verified in Excel 16.0.20625).
#[test]
fn pivot_report_filters_show_their_selection_above_the_report() {
    let cases: [PageCase; 3] = [
        (&[2023.0, 2024.0, 2025.0], "(All)", "65", "#REF!"),
        (&[2024.0], "2024", "25", "25"),
        (&[2023.0, 2024.0], "(Multiple Items)", "35", "#REF!"),
    ];
    let (mut store, source, output) = layout_store();
    let (reader_row, reader_col) = (20, 10);
    store.set_formula(
        output,
        reader_row,
        reader_col,
        "=GETPIVOTDATA(\"Sales\",A3,\"Year\",2024)",
        0,
    );
    for (keep, caption, total, year_sales) in cases {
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
        assert_eq!(
            crate::tests::support::shown(&store, output, reader_row, reader_col),
            year_sales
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

/// A pivot without a row field: its column fields, value fields and the kept
/// quarters of its report filter, and its output.
type RowlessCase = (
    &'static [usize],
    &'static [u32],
    Option<&'static [f64]>,
    Grid,
);

/// Recorded in Excel 16.0.20625, over East and West selling 10 and 20 in
/// quarter 1, and 30 and 40 in quarter 2. No row is in quarter 3.
const ROWLESS_PIVOTS: [RowlessCase; 11] = [
    (&[], &[SUM], None, &[&["Sum of Sales"], &["100"]]),
    (
        &[],
        &[SUM],
        Some(&[1.0]),
        &[
            &["Quarter", "1"],
            &["", ""],
            &["Sum of Sales", ""],
            &["30", ""],
        ],
    ),
    (
        &[REGION],
        &[SUM],
        None,
        &[
            &["", "Column Labels", "", ""],
            &["", "East", "West", "Grand Total"],
            &["Sum of Sales", "40", "60", "100"],
        ],
    ),
    (
        &[REGION],
        &[SUM],
        Some(&[1.0]),
        &[
            &["Quarter", "1", "", ""],
            &["", "", "", ""],
            &["", "Column Labels", "", ""],
            &["", "East", "West", "Grand Total"],
            &["Sum of Sales", "10", "20", "30"],
        ],
    ),
    (
        &[],
        &[SUM, COUNT],
        None,
        &[&["Sum of Sales", "Count of Sales"], &["100", "4"]],
    ),
    (
        &[],
        &[SUM, COUNT],
        Some(&[1.0]),
        &[
            &["Quarter", "1"],
            &["", ""],
            &["Sum of Sales", "Count of Sales"],
            &["30", "2"],
        ],
    ),
    (
        &[REGION],
        &[],
        None,
        &[&["Column Labels", "", ""], &["East", "West", "Grand Total"]],
    ),
    (
        &[REGION],
        &[SUM, COUNT],
        None,
        &[
            &["Column Labels", "", "", "", "", ""],
            &[
                "East",
                "",
                "West",
                "",
                "Total Sum of Sales",
                "Total Count of Sales",
            ],
            &[
                "Sum of Sales",
                "Count of Sales",
                "Sum of Sales",
                "Count of Sales",
                "",
                "",
            ],
            &["40", "2", "60", "2", "100", "4"],
        ],
    ),
    (
        &[],
        &[SUM],
        Some(&[3.0]),
        &[
            &["Quarter", "3"],
            &["", ""],
            &["Sum of Sales", ""],
            &["", ""],
        ],
    ),
    (
        &[],
        &[SUM, COUNT],
        Some(&[3.0]),
        &[
            &["Quarter", "3"],
            &["", ""],
            &["Sum of Sales", "Count of Sales"],
            &["", ""],
        ],
    ),
    (
        &[REGION],
        &[SUM],
        Some(&[3.0]),
        &[
            &["Quarter", "3"],
            &["", ""],
            &["", "Column Labels"],
            &["", "Grand Total"],
            &["Sum of Sales", ""],
        ],
    ),
];

#[test]
fn pivots_without_a_row_field_match_excel() {
    let mut store = CellStore::new();
    let source = store.add_sheet(3, 5);
    let output = store.add_sheet(12, 30);
    for (column, header) in ["Region", "Quarter", "Sales"].into_iter().enumerate() {
        store.set_string(source, 0, column, header, 0);
    }
    for (row, sales) in [10.0, 20.0, 30.0, 40.0].into_iter().enumerate() {
        let region = if row % 2 == 0 { "East" } else { "West" };
        store.set_string(source, row + 1, REGION, region, 0);
        store.set_number(source, row + 1, QUARTER, if row < 2 { 1.0 } else { 2.0 }, 0);
        store.set_number(source, row + 1, SALES, sales, 0);
    }
    store.commit_sources();

    for (columns, aggregations, keep, expected) in ROWLESS_PIVOTS {
        let filters = keep.map(|quarters| [(QUARTER, quarters)]);
        let payload = PivotPayload {
            rows: &[],
            columns,
            filters: filters.as_ref().map_or(&[], |filter| &filter[..]),
            ..fixture_pivot(source, 4, aggregations)
        };
        let shown = installed_grid(&mut store, output, &payload, &["pivot"]);
        assert_eq!(
            shown,
            grid(expected),
            "{columns:?} {aggregations:?} {keep:?}"
        );
    }

    let values_on_rows = PivotPayload {
        rows: &[],
        columns: &[REGION],
        values_on_rows: Some(0),
        ..fixture_pivot(source, 4, &[SUM, COUNT])
    };
    assert_eq!(
        installed_grid(&mut store, output, &values_on_rows, &["pivot"]),
        grid(&[
            &["", "Column Labels", "", ""],
            &["Values", "East", "West", "Grand Total"],
            &["Sum of Sales", "40", "60", "100"],
            &["Count of Sales", "2", "2", "4"],
        ])
    );
}

/// Changes the pivot `before` into `after` together with a source edit, and
/// requires what a new `after` shows.
fn assert_change_matches_a_new_pivot(before: &PivotPayload<'_>, after: &PivotPayload<'_>) {
    let (mut store, source, output) = layout_store();
    installed_grid(&mut store, output, before, &["pivot"]);

    assert!(store.set_pivots(output, &after.numbers(), vec!["pivot".into()]));
    store.set_number(source, 1, LAYOUT_SALES, 30.0, 0);
    store.recompute(source);
    let updated = output_grid(&store, output);

    let new = installed_grid(&mut store, output, after, &["pivot"]);
    assert_eq!(
        updated, new,
        "rows {:?}, columns {:?}, values {:?}, filters {:?} to {:?}",
        after.rows, after.columns, after.aggregations, before.filters, after.filters
    );
}

/// Every mix of up to two row fields, a column field and a value, without a
/// filter and with report filters that keep some rows or none.
#[test]
fn pivot_of_every_field_mix_updates_to_what_a_new_one_shows() {
    let no_field: &[usize] = &[];
    let no_value: &[u32] = &[];
    let (_, source, _) = layout_store();
    let some = [(LAYOUT_SALES, &[10.0, 30.0][..])];
    let none = [(LAYOUT_SALES, &[999.0][..])];

    for rows in [no_field, &[LAYOUT_REGION], &[LAYOUT_REGION, LAYOUT_CITY]] {
        for (columns, aggregations) in [
            (no_field, no_value),
            (no_field, &[SUM]),
            (&[LAYOUT_YEAR], no_value),
            (&[LAYOUT_YEAR], &[SUM]),
        ] {
            let pivot = |filters| PivotPayload {
                columns,
                aggregations,
                filters,
                ..layout_pivot(source, rows)
            };
            let pivots = [pivot(&[]), pivot(&some), pivot(&none)];
            let changes = pivots
                .iter()
                .flat_map(|before| pivots.iter().map(move |after| (before, after)));
            for (before, after) in changes {
                assert_change_matches_a_new_pivot(before, after);
            }
        }
    }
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

    let close = |store: &CellStore, row: usize, column: usize, expected: f64| {
        let actual = store.get_cell(output, row, column).num();
        assert!(
            (actual - expected).abs() < 1e-9,
            "({row}, {column}): {actual} vs {expected}"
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
    let handle = SheetHandle::from_raw(output);
    let compact = [COMPACT_TOP; 2];
    let payload = PivotPayload {
        row_levels: &compact,
        ..layout_pivot(source, &[LAYOUT_REGION, LAYOUT_CITY])
    };
    installed_grid(&mut store, output, &payload, &["pivot"]);
    let mut path = store.pivot_cell_path(handle, 0, 3, 0);
    // NYC: a row label of the City field, depth 2, with its two row items.
    assert_eq!(
        path.take_numbers()[..7],
        [AREA_ROW_LABEL, 0, 1, 2, 0, 2, 0].map(f64::from)
    );
    assert_eq!(
        store.pivot_cell_path(handle, 0, 1, 1).take_numbers()[0],
        f64::from(AREA_VALUE)
    );
    assert_eq!(store.pivot_detail_rows(handle, 0, 1, 1), [0, 1], "East");
    assert_eq!(store.pivot_detail_rows(handle, 0, 3, 1), [1], "NYC");
    assert_eq!(
        store.pivot_detail_rows(handle, 0, 8, 1),
        [0, 1, 2, 3],
        "Grand Total"
    );
    assert!(
        store.pivot_detail_rows(handle, 0, 2, 0).is_empty(),
        "a label lists none"
    );
    // Region items have buttons; City is innermost.
    assert_eq!(
        store.pivot_expand_buttons(handle, 0, 0, 9),
        [1, 0, 0, 1, 4, 0, 0, 1, 6, 0, 0, 1]
    );
    assert_eq!(store.pivot_expand_buttons(handle, 0, 5, 9), [6, 0, 0, 1]);

    let tabular = [LEVEL_TABULAR | LEVEL_SUBTOTAL; 2];
    let payload = PivotPayload {
        row_levels: &tabular,
        ..layout_pivot(source, &[LAYOUT_REGION, LAYOUT_CITY])
    };
    installed_grid(&mut store, output, &payload, &["pivot"]);
    // Row 3 is "East Total": its value lists East's rows; its blank City cell is blank.
    assert_eq!(
        store.pivot_detail_rows(handle, 0, 3, 2),
        [0, 1],
        "East Total"
    );
    assert_eq!(
        store.pivot_cell_path(handle, 0, 3, 1).take_numbers()[0],
        f64::from(AREA_BLANK)
    );
    // East's label starts on Boston's row, in the Region column.
    assert_eq!(store.pivot_expand_buttons(handle, 0, 0, 3), [1, 0, 0, 1]);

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
        store.pivot_detail_rows(handle, 0, 1, 1),
        [0, 1],
        "collapsed East"
    );
    assert_eq!(&store.pivot_expand_buttons(handle, 0, 1, 2), &[1, 0, 1, 1]);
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
