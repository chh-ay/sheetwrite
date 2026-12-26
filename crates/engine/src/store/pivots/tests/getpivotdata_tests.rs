//! GETPIVOTDATA over a placed pivot: the value cells it reads, the #REF! it shows for what the pivot does not show, and the edits it follows.

use super::*;

/// The fixture with named sheets, its SUM pivot at A1 of `Output`, and a
/// `Report` sheet for formulas that read the pivot:
/// `(store, source, output, report)`.
fn pivot_data_fixture() -> (CellStore, u32, u32, u32) {
    let (mut store, source, output) = fixture(12);
    let report = store.add_sheet(4, 20);
    store.set_sheet_name(source, "source", "Source");
    store.set_sheet_name(output, "output", "Output");
    store.set_sheet_name(report, "report", "Report");
    install(&mut store, source, output, 12, &[SUM]);
    (store, source, output, report)
}

fn report_cell(store: &mut CellStore, report: u32, formula: &str) -> CellOut {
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
        // A list of items gives one value for each: 36 + 42.
        (
            "=SUM(GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",{0,1}))",
            78.0,
        ),
        (
            "=SUM(GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",{0;1},\"Quarter\",{0,1,2}))",
            78.0,
        ),
        ("=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",\"1\")", 36.0),
        (
            "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1,\"region\",\"1\")",
            36.0,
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

/// Moves rows 6 and 12, the only ones in region 0 and quarter 0, to quarter
/// 1, so the pivot shows that pair with an empty value cell.
#[test]
fn getpivotdata_reads_an_empty_value_cell_as_0() {
    let (mut store, source, _, report) = pivot_data_fixture();
    for row in [6, 12] {
        store.set_number(source, row, QUARTER, 1.0, 0);
    }
    store.recompute(source);
    let cell = report_cell(
        &mut store,
        report,
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",0,\"Quarter\",0)",
    );
    assert_eq!((cell.string(), cell.num()), (None, 0.0));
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
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",\"1.0\")",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",\" 1\")",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",TRUE)",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1/0)",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",(Output!A1,Output!A2))",
        "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1,\"Region\",0)",
        "=INDEX(GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",{0,1},\"Quarter\",{0,1,2}),1,3)",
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

/// Verified in Excel, 26 December 2026: after a Custom Name the old name gives `#REF!`.
#[test]
fn getpivotdata_knows_a_field_only_by_its_custom_name() {
    let (mut store, source, output, report) = pivot_data_fixture();
    let named = PivotPayload {
        // One name: field 0, `Region`, has the string in slot 1.
        field_names: &[1.0, 0.0, 1.0],
        ..fixture_pivot(source, 12, &[SUM])
    };
    let strings = vec!["pivot".into(), "Area".into()];
    assert!(store.set_pivots(output, &named.numbers(), strings));
    store.recompute(output);

    for (formula, expected) in [
        ("=GETPIVOTDATA(\"Sales\",Output!A1,\"area\",1)", "36"),
        (
            "=GETPIVOTDATA(\"Sales\",Output!A1,\"Quarter\",2,\"Area\",1)",
            "16",
        ),
        ("=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1)", "#REF!"),
    ] {
        let cell = report_cell(&mut store, report, formula);
        let shown = cell.string().unwrap_or_else(|| cell.num().to_string());
        assert_eq!(shown, expected, "{formula}");
    }
}

/// GETPIVOTDATA depends on its pivot, as in Excel; it is not volatile. An
/// edit that changes no pivot output does not recalculate it, so it reads
/// no output cell.
#[test]
fn getpivotdata_skips_edits_that_leave_its_pivot_unchanged() {
    let (mut store, _, output, report) = pivot_data_fixture();
    let formula = "=GETPIVOTDATA(\"Sales\",Output!A1,\"Region\",1)";
    assert_eq!(report_cell(&mut store, report, formula).num(), 36.0);
    let entry = store.sheets[SheetHandle::from_raw(report)]
        .formulas
        .get((0, 0), &store.formula_slots)
        .expect("the formula is stored");
    assert!(!entry.volatile(), "GETPIVOTDATA is not volatile");
    let reads = store.pivot_output_reads(SheetHandle::from_raw(output), 0);

    store.set_number(report, 5, 3, 1.0, 0);
    store.recompute(report);

    assert_eq!(
        store.pivot_output_reads(SheetHandle::from_raw(output), 0),
        reads
    );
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
