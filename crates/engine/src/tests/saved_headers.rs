//! A saved table whose header cells show other names than its columns have.

use sheetwrite_base::Axis;

use super::*;

/// `Sales` in A1:C3 with the columns Item, Units and Price, and formulas beside it.
fn saved_sales() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 8);
    store.begin_page_load();
    for (column, text) in ["Item", "Units", "Price"].into_iter().enumerate() {
        store.set_string(sheet, 0, column, text, 0);
    }
    for row in 1..3 {
        store.set_number(sheet, row, 1, 2.0, 0);
        store.set_number(sheet, row, 2, 5.0, 0);
    }
    let columns = [("a", "Item"), ("b", "Units"), ("c", "Price")];
    assert!(set_header_table(
        &mut store,
        ("sales", "Sales"),
        sheet,
        [0, 0, 2, 2],
        &columns
    ));
    store.set_formula(sheet, 4, 1, "=SUM(Sales[Units])", 0);

    (store, sheet)
}

#[test]
fn columns_take_the_names_of_their_header_cells() {
    // What is in B1 and C1, what B1 shows then, and how many headers were wrong.
    let cases = [
        ("Pieces", "Price", "Pieces", 1),
        ("", "Price", "Units", 1),
        ("2024", "Price", "2024", 1),
        ("Price", "Price", "Price2", 1),
        ("Price", "Units", "Price", 2),
    ];

    for (units, price, shown, count) in cases {
        let (mut store, sheet) = saved_sales();
        if let Ok(number) = units.parse() {
            store.set_number(sheet, 0, 1, number, 0);
        } else {
            store.set_string(sheet, 0, 1, units, 0);
        }
        store.set_string(sheet, 0, 2, price, 0);
        store.commit_sources();

        let problems = store.load_problems().iter();
        let counts: Vec<_> = problems.map(|problem| problem.count).collect();
        assert_eq!(counts, [Some(count)], "{shown}");
        assert_eq!(
            store.formula_source(sheet, 4, 1),
            Some(format!("=SUM(Sales[{shown}])"))
        );
        assert_close(number(&store, sheet, 4, 1), 4.0);
        assert_eq!(string(&store, sheet, 0, 1).as_deref(), Some(shown));
    }
}

#[test]
#[should_panic(expected = "nobody has read")]
fn a_load_does_not_replace_what_a_move_did_to_objects() {
    let (mut store, sheet) = saved_sales();
    store.commit_sources();
    let handle = SheetHandle::from_raw(sheet);
    assert!(store.insert_lines(handle, Axis::Row, 0, 1).is_some());

    store.begin_page_load();
    let columns = [("d", "Other")];
    let area = [6, 5, 7, 5];
    assert!(set_header_table(
        &mut store,
        ("other", "Other"),
        sheet,
        area,
        &columns
    ));
    store.commit_sources();
}

#[test]
fn a_table_that_a_load_writes_twice_is_repaired_once() {
    let (mut store, sheet) = saved_sales();
    let columns = [("a", "Item"), ("b", "Units"), ("c", "Price")];
    let area = [0, 0, 2, 2];
    assert!(set_header_table(
        &mut store,
        ("sales", "Sales"),
        sheet,
        area,
        &columns
    ));
    store.set_string(sheet, 0, 1, "Pieces", 0);
    store.commit_sources();

    assert_eq!(store.load_problems().len(), 1);
    assert_eq!(
        store.formula_source(sheet, 4, 1).as_deref(),
        Some("=SUM(Sales[Pieces])")
    );
}

/// Excel opens such a file without a question.
#[test]
fn another_letter_case_in_a_header_cell_is_no_damage() {
    let (mut store, sheet) = saved_sales();
    store.set_string(sheet, 0, 1, "units", 0);
    store.commit_sources();

    assert_eq!(store.load_problems(), []);
    assert_eq!(string(&store, sheet, 0, 1).as_deref(), Some("units"));
    assert_close(number(&store, sheet, 4, 1), 4.0);
}

/// The table waits, and is checked when its header row comes.
#[test]
fn a_header_that_is_not_loaded_is_no_empty_one() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(10, 8, 4, 1 << 20, 100);
    let columns = [("a", "Item"), ("b", "Units")];
    assert!(set_header_table(
        &mut store,
        ("sales", "Sales"),
        sheet,
        [0, 0, 2, 1],
        &columns
    ));

    store.begin_page_load();
    store.set_number(sheet, 8, 0, 1.0, 0);
    store.commit_sources();
    assert_eq!(store.load_problems(), []);

    store.begin_page_load();
    store.set_string(sheet, 0, 0, "Item", 0);
    store.set_string(sheet, 0, 1, "Pieces", 0);
    store.commit_sources();
    let counts: Vec<_> = store.load_problems().iter().map(|own| own.count).collect();
    assert_eq!(counts, [Some(1)]);
}
