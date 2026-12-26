//! What a restore refuses, because its undo or the version itself wouldn't be whole.

use sheetwrite_base::Axis;
use sheetwrite_document::{EditResult, EditStatus, KeptLines, SheetId, UndoOptions};

use super::{empty, make, write, INSERT_ROW_1};
use crate::store::pivot_tests::{fixture, install, SUM};
use crate::store::CellStore;
use crate::workbook::{KeptLinesOfSheets, Workbook};

const SALES: &str = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"NAME","area":"A1:B3",
    "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Qty"}]}}]"#;

fn change(workbook: &mut Workbook, change: &str) {
    let answer = workbook.store.change_objects(change);
    assert!(!answer.contains("\"code\""), "{answer}");
}

fn formula(workbook: &Workbook, (row, column): (usize, usize)) -> Option<String> {
    workbook.store().formula_source(0, row, column)
}

fn number(workbook: &Workbook, sheet: u32, (row, column): (usize, usize)) -> f64 {
    workbook.store().get_cell(sheet, row, column).num()
}

fn restore_with(
    workbook: &mut Workbook,
    version: &Workbook,
    kept: &KeptLinesOfSheets,
) -> EditResult {
    workbook.restore(version, kept, &UndoOptions::default())
}

fn restore(workbook: &mut Workbook, version: &Workbook) -> EditResult {
    restore_with(workbook, version, &KeptLinesOfSheets::default())
}

/// Either the restore is refused and changes nothing, or its undo gives this back.
fn comes_back(workbook: &mut Workbook, result: &EditResult) {
    if result.status == EditStatus::Changed {
        workbook.undo(&UndoOptions::default());
    } else {
        assert_eq!(result.status, EditStatus::Refused, "{result:?}");
    }
}

#[test]
fn a_formula_over_a_table_survives_a_restore_and_its_undo() {
    let version = empty();
    let mut workbook = empty();
    change(&mut workbook, &SALES.replace("NAME", "Sales"));
    write(
        &mut workbook,
        "Data!D1",
        r#"[[{"formula":"=SUM(Sales[Qty])"}]]"#,
    );
    let before = formula(&workbook, (0, 3));
    assert!(before.as_deref().unwrap().contains("Sales"), "{before:?}");

    let result = restore(&mut workbook, &version);

    comes_back(&mut workbook, &result);
    assert_eq!(formula(&workbook, (0, 3)), before);
}

fn names(workbook: &Workbook) -> Vec<String> {
    workbook.store().bindings.names.described()
}

#[test]
fn a_name_has_its_area_again_after_the_undo() {
    let version = || {
        let mut workbook = empty();
        assert!(workbook.store.set_named_range("Total", -1, 0, 0, 0, 1, 0));
        workbook
    };
    let older = version();
    let mut workbook = version();
    make(&mut workbook, INSERT_ROW_1);
    assert!(workbook.store.set_named_range("Total", -1, 0, 0, 0, 2, 0));
    let before = names(&workbook);

    let result = restore_with(&mut workbook, &older, &super::restore::below_row_1());

    comes_back(&mut workbook, &result);
    assert_eq!(names(&workbook), before);
}

fn with_pivot(row_count: usize) -> Workbook {
    let (mut store, source, output) = fixture(row_count);
    store.set_sheet_name(source, "s1", "Data");
    store.set_sheet_name(output, "s2", "Report");
    install(&mut store, source, output, row_count, &[SUM]);
    store.commit_sources();
    Workbook::new(store)
}

#[test]
fn a_pivot_reads_its_rows_again_after_the_undo() {
    let version = with_pivot(12);
    let mut workbook = with_pivot(13);
    let pivots = |workbook: &Workbook| workbook.store().pivots.as_deref().unwrap().described();
    let before = pivots(&workbook);
    let kept = KeptLines {
        first: 0,
        count: 13,
        earlier_first: Some(0),
    };
    let new = KeptLines {
        first: 14,
        count: 1,
        earlier_first: Some(13),
    };
    let rows = (SheetId::new("s1").unwrap(), Axis::Row);
    let hint = std::iter::once((rows, vec![kept, new])).collect();

    let result = restore_with(&mut workbook, &version, &hint);

    comes_back(&mut workbook, &result);
    assert_eq!(pivots(&workbook), before);
}

#[test]
fn sheets_in_another_order_are_no_unchanged_version() {
    let three = |order: [u32; 3]| {
        let mut store = CellStore::new();
        for (index, name) in ["First", "Middle", "Last"].into_iter().enumerate() {
            let sheet = store.add_sheet(3, 3);
            store.set_sheet_name(sheet, name, name);
            store.set_number(sheet, 0, 0, [1.0, 10.0, 100.0][index], 0);
        }
        assert!(store.set_sheet_order(&order));
        store.set_formula(0, 1, 0, "=SUM(First:Last!A1)", 0);
        store.commit_sources();
        store.recompute_changed();
        Workbook::new(store)
    };
    let version = three([0, 1, 2]);
    let mut workbook = three([0, 2, 1]);
    assert_ne!(number(&workbook, 0, (1, 0)), number(&version, 0, (1, 0)));

    assert_eq!(restore(&mut workbook, &version).status, EditStatus::Refused);
}

#[test]
fn other_hidden_rows_are_no_unchanged_version() {
    let filled = || {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
        write(
            &mut workbook,
            "Data!B1",
            r#"[[{"formula":"=SUBTOTAL(109,A1:A2)"}]]"#,
        );
        workbook
    };
    let version = filled();
    let mut workbook = filled();
    assert!(workbook.store.set_row_visibility(0, &[1, 1], None));
    assert_ne!(number(&workbook, 0, (0, 1)), number(&version, 0, (0, 1)));

    assert_eq!(restore(&mut workbook, &version).status, EditStatus::Refused);
}

#[test]
fn a_table_that_comes_back_changes_no_name() {
    let named = |table: &str| {
        let mut workbook = empty();
        if table == "Sales" {
            change(&mut workbook, &SALES.replace("NAME", "Sales"));
        }
        assert!(workbook
            .store
            .set_named_formula("Total", -1, "=SUM(Sales[Qty])"));
        if table != "Sales" {
            change(&mut workbook, &SALES.replace("NAME", table));
        }
        workbook
    };
    let version = named("Budget");
    let mut workbook = named("Sales");
    let before = names(&workbook);

    let result = restore(&mut workbook, &version);

    if result.status == EditStatus::Changed {
        assert_eq!(names(&workbook), names(&version));
    }
    comes_back(&mut workbook, &result);
    assert_eq!(names(&workbook), before);
}

#[test]
fn sheets_without_an_id_are_no_unchanged_version() {
    let unnamed = |value: f64| {
        let mut store = CellStore::new();
        let sheet = store.new_sheet(3, 3).unwrap();
        store.set_number(sheet, 0, 0, value, 0);
        store.commit_sources();
        Workbook::new(store)
    };
    let version = unnamed(1.0);
    let mut workbook = unnamed(2.0);

    assert_eq!(restore(&mut workbook, &version).status, EditStatus::Refused);
}
