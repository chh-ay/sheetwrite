//! Tables: structured references, stable identities and the table registry.

use super::*;

#[test]
fn structured_references_cover_body_headers_totals_current_row_and_dependencies() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 6);
    store.set_sheet_name(sheet, "data", "Data");
    store.set_string(sheet, 0, 0, "Amount", 0);
    store.set_string(sheet, 0, 1, "Calc", 0);
    for (row, value) in [10.0, 20.0, 30.0].into_iter().enumerate() {
        store.set_number(sheet, row + 1, 0, value, 0);
    }
    store.set_number(sheet, 4, 0, 60.0, 0);
    assert!(store.set_table(
        "table-id",
        "Sales",
        sheet,
        0,
        0,
        4,
        1,
        true,
        true,
        vec!["amount-id".into(), "calc-id".into()],
        vec!["Amount".into(), "Calc".into()],
        MadeBy::ThisPerson,
    ));

    store.set_formula(sheet, 0, 2, "=SUM(Sales[Amount])", 0);
    store.set_formula(sheet, 1, 2, "=Sales[[#Headers],[Amount]]", 0);
    store.set_formula(sheet, 2, 2, "=Sales[[#Totals],[Amount]]", 0);
    store.set_formula(sheet, 1, 1, "=[@Amount]*2", 0);
    store.set_formula(sheet, 2, 1, "=[@Amount]*2", 0);
    store.recompute(sheet);

    assert_close(number(&store, sheet, 0, 2), 60.0);
    assert_eq!(string(&store, sheet, 1, 2).as_deref(), Some("Amount"));
    assert_close(number(&store, sheet, 2, 2), 60.0);
    assert_close(number(&store, sheet, 1, 1), 20.0);
    assert_close(number(&store, sheet, 2, 1), 40.0);
    for (row, column) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        assert_eq!(store.spill_anchor_row(sheet, row, column), u32::MAX);
    }

    assert!(store.set_named_range("Scale", -1, sheet, 1, 0, 1, 0));
    store.set_formula(sheet, 3, 2, "=Scale*2", 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 3, 2), 20.0);
    assert_eq!(store.spill_anchor_row(sheet, 3, 2), u32::MAX);

    store.set_number(sheet, 1, 0, 15.0, 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 2), 65.0);
    assert_close(number(&store, sheet, 1, 1), 30.0);
}

#[test]
fn stable_table_and_column_identities_rewrite_formula_source_on_rename_and_removal() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 5);
    store.set_number(sheet, 1, 0, 7.0, 0);
    let sales = [0, 0, 2, 1];
    let columns = |amount| [("amount-id", amount), ("calc-id", "Calc")];
    assert!(set_header_table(
        &mut store,
        ("table-id", "Sales"),
        sheet,
        sales,
        &columns("Amount")
    ));
    store.set_formula(sheet, 0, 2, "=SUM(Sales[Amount])", 0);
    store.set_formula(sheet, 1, 1, "=[@Amount]*2", 0);
    store.set_formula(sheet, 0, 3, "=SUM(Sales)", 0);
    store.recompute(sheet);

    assert!(set_header_table(
        &mut store,
        ("other-id", "Archive"),
        sheet,
        [3, 0, 4, 0],
        &[("archive-id", "Archived")]
    ));
    assert!(!set_header_table(
        &mut store,
        ("table-id", "archive"),
        sheet,
        sales,
        &columns("Value")
    ));
    assert_eq!(
        store.formula_source(sheet, 0, 2).as_deref(),
        Some("=SUM(Sales[Amount])")
    );
    assert_close(number(&store, sheet, 0, 2), 7.0);

    assert!(set_header_table(
        &mut store,
        ("table-id", "Revenue"),
        sheet,
        sales,
        &columns("Value")
    ));
    assert_eq!(
        store.formula_source(sheet, 0, 2).as_deref(),
        Some("=SUM(Revenue[Value])")
    );
    assert_eq!(
        store.formula_source(sheet, 1, 1).as_deref(),
        Some("=[@Value]*2")
    );
    assert_close(number(&store, sheet, 0, 2), 7.0);
    assert_close(number(&store, sheet, 1, 1), 14.0);

    // Its cells stay, so the formulas go on reading them.
    assert!(store.remove_table("table-id"));
    assert_eq!(
        store.formula_source(sheet, 0, 3).as_deref(),
        Some("=SUM(Unnamed0!$A$2:$B$3)")
    );
    assert_eq!(
        store.formula_source(sheet, 0, 2).as_deref(),
        Some("=SUM(Unnamed0!$A$2:$A$3)")
    );
    assert_close(number(&store, sheet, 0, 2), 7.0);
}

#[test]
fn defined_names_follow_a_renamed_table_and_its_columns() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    store.set_number(sheet, 1, 0, 7.0, 0);
    store.set_number(sheet, 1, 1, 14.0, 0);
    let sales = [0, 0, 2, 1];
    let columns = |amount| [("amount-id", amount), ("calc-id", "Calc")];
    assert!(set_header_table(
        &mut store,
        ("table-id", "Sales"),
        sheet,
        sales,
        &columns("Amount")
    ));
    assert!(store.set_named_formula("Total", -1, "=SUM(Sales)+LET(sales,1,sales)"));
    assert!(store.set_named_formula("Amounts", -1, "=Sales[[#All],[amount]]"));
    store.set_formula(sheet, 1, 3, "=Total+SUM(Amounts)", 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 1, 3), 29.0);

    assert!(set_header_table(
        &mut store,
        ("table-id", "Revenue"),
        sheet,
        sales,
        &columns("Value")
    ));
    for (name, source) in [
        ("Total", "=SUM(Revenue)+LET(sales,1,sales)"),
        ("Amounts", "=Revenue[[#All],[Value]]"),
    ] {
        assert_eq!(
            store.named_formula_source(name, -1).as_deref(),
            Some(source)
        );
    }
    assert_close(number(&store, sheet, 1, 3), 29.0);
}

#[test]
fn table_registry_rejects_ambiguous_names_columns_and_resource_overflow() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 4);
    assert!(set_header_table(
        &mut store,
        ("first", "Café"),
        sheet,
        [0, 0, 1, 0],
        &[("value", "Wert")]
    ));
    store.set_number(sheet, 1, 0, 9.0, 0);
    store.set_formula(sheet, 0, 1, "=SUM(café[wert])", 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 1), 9.0);
    assert!(!store.set_named_range("CAFÉ", -1, sheet, 0, 1, 1, 1));
    let oversized_id = "x".repeat(256);
    for (table, cells, columns) in [
        (
            ("second", "café"),
            [2, 0, 3, 0],
            &[("value-2", "Other")][..],
        ),
        (("unnamed-column", "Other"), [2, 1, 3, 1], &[("bad", "")]),
        (
            ("duplicate-column-id", "Other"),
            [2, 0, 3, 1],
            &[("same-id", "Left"), ("same-id", "Right")],
        ),
        (
            ("oversized", "Third"),
            [2, 1, 3, 1],
            &[(oversized_id.as_str(), "Value")],
        ),
    ] {
        assert!(
            !set_header_table(&mut store, table, sheet, cells, columns),
            "{table:?}"
        );
    }
    let mut named_first = CellStore::new();
    let named_sheet = named_first.add_sheet(1, 2);
    assert!(named_first.set_named_range("Sales", -1, named_sheet, 0, 0, 1, 0));
    assert!(!set_header_table(
        &mut named_first,
        ("table-after-name", "sales"),
        named_sheet,
        [0, 0, 1, 0],
        &[("value", "Value")]
    ));
}

/// Two sheets, with a table over `A1:B3` of the first one that formulas on the second
/// one read.
fn sales_read_from_the_other_sheet() -> (CellStore, [u32; 2]) {
    let mut store = CellStore::new();
    let sheets = [("data", "Data"), ("report", "Report")].map(|(id, name)| {
        let sheet = store.add_sheet(6, 12);
        store.set_sheet_name(sheet, id, name);
        sheet
    });
    for (row, amount) in [(1, 7.0), (2, 5.0)] {
        store.set_number(sheets[0], row, 0, amount, 0);
    }

    let columns = [("amount-id", "Amount"), ("calc-id", "Calc")];
    let table = ("table-id", "Sales");
    assert!(set_header_table(
        &mut store,
        table,
        sheets[0],
        [0, 0, 2, 1],
        &columns
    ));
    store.set_formula(sheets[0], 1, 1, "=[@Amount]*2", 0);
    store.set_formula(sheets[1], 0, 5, "=SUM(Sales[Amount])", 0);
    store.recompute_changed();

    (store, sheets)
}

#[test]
fn formulas_follow_a_table_that_is_cut_to_another_sheet() {
    let (mut store, [data, report]) = sales_read_from_the_other_sheet();

    let status = store.move_cells(data, 0, 0, 3, 2, report, 4, 1, false);
    assert_eq!(status, 0);
    store.recompute_changed();

    let sum = store.formula_source(report, 0, 5);
    assert_eq!(sum.as_deref(), Some("=SUM(Sales[Amount])"));
    assert_close(number(&store, report, 0, 5), 12.0);
    let own_row = store.formula_source(report, 5, 2);
    assert_eq!(own_row.as_deref(), Some("=[@Amount]*2"));

    store.set_number(report, 5, 1, 10.0, 0);
    store.recompute_changed();
    assert_close(number(&store, report, 0, 5), 15.0);
    assert_close(number(&store, report, 5, 2), 20.0);
}

#[test]
fn formulas_read_the_whole_table_after_its_rows_traded_places() {
    let (mut store, [data, report]) = sales_read_from_the_other_sheet();

    // The last row of data goes before the first one.
    let status = store.move_rows(data, 2, 1, 1, MadeBy::ThisPerson);
    assert_eq!(status, 0);
    store.recompute_changed();

    assert_close(number(&store, data, 1, 0), 5.0);
    assert_close(number(&store, report, 0, 5), 12.0);
}

/// A table's references follow its totals row off and on, as recorded in Excel.
#[test]
fn references_follow_a_totals_row_that_is_turned_off_and_on() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(14, 8);
    let rows = [
        [1.0, 10.0, 100.0],
        [2.0, 20.0, 200.0],
        [3.0, 30.0, 300.0],
        [4.0, 40.0, 400.0],
    ];
    for (column, name) in ["h", "q", "r"].into_iter().enumerate() {
        store.set_string(sheet, 0, column, name, 0);
        for (row, values) in rows.iter().enumerate() {
            store.set_number(sheet, row + 1, column, values[column], 0);
        }
    }
    store.set_number(sheet, 5, 1, 7.0, 0);
    let set_totals = |store: &mut CellStore, on: bool| {
        let columns = || vec!["h".into(), "q".into(), "r".into()];
        let row_end = if on { 5 } else { 4 };
        store.give_ids();
        store.set_table(
            "t",
            "Sales",
            sheet,
            0,
            0,
            row_end,
            2,
            true,
            on,
            columns(),
            columns(),
            MadeBy::ThisPerson,
        )
    };
    assert!(set_totals(&mut store, true));
    let sources = [
        "=SUM(Sales)",
        "=SUM(Sales[[h]:[r]])",
        "=SUM(Sales[[#All],[q]:[r]])",
        "=SUM(Sales[[#Totals],[q]])",
        "=SUM(Sales[[#Data],[#Totals],[q]])",
        "=ROWS(Sales[#Totals])",
        "=ROWS(Sales[#All])",
    ];
    for (row, source) in sources.into_iter().enumerate() {
        store.set_formula(sheet, row, 6, source, 0);
    }
    let shown = |store: &mut CellStore| {
        store.recompute(sheet);
        (0..sources.len())
            .map(|row| {
                string(store, sheet, row, 6)
                    .unwrap_or_else(|| number(store, sheet, row, 6).to_string())
            })
            .collect::<Vec<_>>()
    };
    let with_totals = ["1110", "1110", "1107", "7", "107", "1", "6"];
    assert_eq!(shown(&mut store), with_totals);

    assert!(set_totals(&mut store, false));
    let without_totals = ["1110", "1110", "1100", "#REF!", "100", "#REF!", "5"];
    assert_eq!(shown(&mut store), without_totals);

    assert!(set_totals(&mut store, true));
    assert_eq!(shown(&mut store), with_totals);
    for (row, source) in sources.into_iter().enumerate() {
        assert_eq!(store.formula_source(sheet, row, 6).as_deref(), Some(source));
    }
}

/// A reference is lost with a column it names and narrows with one between,
/// as recorded in Excel.
#[test]
fn references_follow_deleted_table_columns() {
    let sources = [
        "=SUM(Sales)",
        "=SUM(Sales[h])",
        "=SUM(Sales[[h]:[r]])",
        "=SUM(Sales[[#All],[q]:[r]])",
        "=SUM(Sales[[h]:[q]])",
        "=SUM(Sales[[r]:[h]])",
    ];
    let lost = "=SUM(#REF!)";
    for (deleted, expected) in [
        (0, [sources[0], lost, lost, sources[3], lost, lost]),
        (
            1,
            [sources[0], sources[1], sources[2], lost, lost, sources[5]],
        ),
        (2, [sources[0], sources[1], lost, lost, sources[4], lost]),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 6);
        let mut columns = vec![("h-id", "h"), ("q-id", "q"), ("r-id", "r")];
        let table = ("t", "Sales");
        assert!(set_header_table(
            &mut store,
            table,
            sheet,
            [0, 0, 2, 2],
            &columns
        ));
        for (row, source) in sources.into_iter().enumerate() {
            store.set_formula(sheet, row, 4, source, 0);
        }

        assert!(store.remove_cols(sheet, deleted, 1).is_some());
        columns.remove(deleted);
        assert!(set_header_table(
            &mut store,
            table,
            sheet,
            [0, 0, 2, 1],
            &columns
        ));
        let read: Vec<_> = (0..sources.len())
            .map(|row| store.formula_source(sheet, row, 3).unwrap())
            .collect();
        assert_eq!(read, expected, "column {deleted}");
    }
}

#[test]
fn a_table_and_a_name_can_end_past_the_stored_cells() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 3);
    store.set_sheet_name(sheet, "data", "Data");
    store.set_number(sheet, 1, 0, 10.0, 0);
    let columns = [("a", "Amount"), ("b", "Note")];
    let past_excel = [0, 0, 1_048_576, 1];
    assert!(!set_header_table(
        &mut store,
        ("t", "Sales"),
        sheet,
        past_excel,
        &columns
    ));
    assert!(set_header_table(
        &mut store,
        ("t", "Sales"),
        sheet,
        [0, 0, 299, 1],
        &columns
    ));
    assert!(store.set_named_range("Amounts", -1, sheet, 0, 0, 299, 0));
    store.set_formula(sheet, 0, 2, "=SUM(Sales[Amount])", 0);
    store.set_formula(sheet, 0, 3, "=SUM(Amounts)+ROWS(Amounts)", 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 2), 10.0);
    assert_close(number(&store, sheet, 0, 3), 310.0);

    assert!(store.resize_rows(sheet, 300));
    store.set_number(sheet, 299, 0, 7.0, 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 2), 17.0);
    assert_close(number(&store, sheet, 0, 3), 317.0);
}
