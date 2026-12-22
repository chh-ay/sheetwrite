//! The order of formulas that spill and formulas that read spilled cells: each
//! case gives the same values on a load and after edits, on a dense and on a
//! paged sheet.

use super::*;

const COLUMNS: usize = 10;
const ROWS: usize = 24;

/// `"B12"` as (row, column).
fn position(name: &str) -> (usize, usize) {
    let column = usize::from(name.as_bytes()[0] - b'A');
    let row: usize = name[1..].parse().expect("row number");
    (row - 1, column)
}

fn enter(store: &mut CellStore, sheet: u32, inputs: &[(&str, &str)]) {
    for &(name, input) in inputs {
        let (row, column) = position(name);
        if input.starts_with('=') {
            store.set_formula(sheet, row, column, input, 0);
        } else if let Ok(number) = input.parse() {
            store.set_number(sheet, row, column, number, 0);
        } else {
            store.clear_cell(sheet, row, column, 0);
        }
    }
    store.commit_sources();
}

fn dense_sheet(store: &mut CellStore) -> u32 {
    store.add_sheet(COLUMNS, ROWS)
}

fn paged_sheet(store: &mut CellStore) -> u32 {
    let sheet = store.add_paged_sheet(COLUMNS, ROWS, 4, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    store.begin_page_load();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            store.clear_cell(sheet, row, column, 0);
        }
    }
    store.commit_sources();
    sheet
}

/// The cells from `first` down, up to the first blank one.
fn column_from(store: &CellStore, sheet: u32, first: &str) -> String {
    let (row, column) = position(first);
    (row..ROWS)
        .map(|below| shown(store, sheet, below, column))
        .take_while(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

struct Case {
    name: &'static str,
    inputs: &'static [(&'static str, &'static str)],
    /// Each edit is one commit.
    edits: &'static [(&'static str, &'static str)],
    /// Columns after the last edit, each from its named cell down.
    expected: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        name: "a total of a spill, read by a spill above it",
        inputs: &[
            ("A1", "3"),
            ("C5", "=SEQUENCE(A1)*10"),
            ("F1", "=SUM(C5#)"),
            ("H1", "=SEQUENCE(A1)*12/F1"),
        ],
        edits: &[],
        expected: &[("F1", "60"), ("H1", "0.2 0.4 0.6")],
    },
    Case {
        name: "a total of the cells a spill fills, read by a spill",
        inputs: &[
            ("A1", "3"),
            ("C5", "=SEQUENCE(A1)*10"),
            ("F1", "=SUM(C6:C20)"),
            ("H1", "=SEQUENCE(A1)*10/F1"),
        ],
        edits: &[("A1", "4")],
        expected: &[
            ("F1", "90"),
            (
                "H1",
                "0.1111111111111111 0.2222222222222222 0.3333333333333333 0.4444444444444444",
            ),
        ],
    },
    Case {
        name: "a spill that grows over a total read by another",
        inputs: &[
            ("A1", "3"),
            ("C1", "=SEQUENCE(A1+1,1,0)*10"),
            ("F1", "=SUM(C2:C20)"),
            ("H1", "=SEQUENCE(A1)*10/F1"),
        ],
        edits: &[("A1", "4")],
        expected: &[("F1", "100"), ("H1", "0.1 0.2 0.3 0.4")],
    },
    Case {
        name: "a spill that starts to cover a cell already read",
        inputs: &[
            ("A1", "2"),
            ("C1", "=SEQUENCE(A1)"),
            ("F1", "=C8+1"),
            ("B1", "=SEQUENCE(2)*F1"),
        ],
        edits: &[("A1", "9")],
        expected: &[("F1", "9"), ("B1", "9 18")],
    },
    Case {
        name: "a spill of a spill entered below it",
        inputs: &[
            ("E3", "3"),
            ("E4", "4"),
            ("A14", "=E3:E4*2"),
            ("B3", "=A14:A15*2"),
        ],
        edits: &[("E3", "5")],
        expected: &[("B3", "20 16")],
    },
    Case {
        name: "a size read from another spill's cell",
        inputs: &[
            ("H1", "=SEQUENCE(C6)"),
            ("C5", "=SEQUENCE(A1)+1"),
            ("A1", "3"),
        ],
        edits: &[("A1", "1"), ("A1", "2")],
        expected: &[("H1", "1 2 3")],
    },
    Case {
        name: "a formula that no longer gives an array releases its cells",
        inputs: &[("A1", "=SEQUENCE(3)"), ("C1", "=SUM(A2:A3)")],
        edits: &[("A1", "=7")],
        expected: &[("A1", "7"), ("C1", "0")],
    },
    Case {
        name: "INDIRECT to a cell of a later spill, through another formula",
        inputs: &[
            ("A1", "3"),
            ("B1", "=SEQUENCE(D1)"),
            ("D1", "=INDIRECT(\"F6\")"),
            ("F5", "=SEQUENCE(A1)"),
        ],
        edits: &[],
        expected: &[("D1", "2"), ("B1", "1 2")],
    },
    Case {
        name: "a reader between two spills that wait for each other's area",
        inputs: &[
            ("A1", "=SEQUENCE(COUNT(E1:E9)+2)"),
            ("C1", "=SEQUENCE(COUNT(A1:A9))"),
            ("E12", "=SUM(C2:C9)"),
        ],
        edits: &[("E1", "5")],
        expected: &[("A1", "1 2 3"), ("C1", "1 2 3"), ("E12", "5")],
    },
];

fn shown_columns(store: &CellStore, sheet: u32, case: &Case) -> Vec<String> {
    case.expected
        .iter()
        .map(|&(first, _)| column_from(store, sheet, first))
        .collect()
}

fn check(add_sheet: fn(&mut CellStore) -> u32) {
    let mut failures = Vec::new();
    for case in CASES {
        let expected: Vec<&str> = case.expected.iter().map(|&(_, values)| values).collect();

        let mut edited = CellStore::new();
        let sheet = add_sheet(&mut edited);
        enter(&mut edited, sheet, case.inputs);
        for edit in case.edits {
            enter(&mut edited, sheet, std::slice::from_ref(edit));
        }
        let after_edits = shown_columns(&edited, sheet, case);

        // The last input of a cell wins.
        let mut loaded = CellStore::new();
        let loaded_sheet = add_sheet(&mut loaded);
        enter(
            &mut loaded,
            loaded_sheet,
            &[case.inputs, case.edits].concat(),
        );
        let after_load = shown_columns(&loaded, loaded_sheet, case);
        for (way, actual) in [("edits", after_edits), ("load", after_load)] {
            if actual != expected {
                failures.push(format!(
                    "{} ({way}): {actual:?}, expected {expected:?}",
                    case.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn spills_and_their_readers_settle_on_a_dense_sheet() {
    check(dense_sheet);
}

#[test]
fn spills_and_their_readers_settle_on_a_paged_sheet() {
    check(paged_sheet);
}

/// Enters each formula in a commit of its own, or all in one.
fn enter_loop(inputs: &[(&str, &str)], iterates: bool, stepwise: bool) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = dense_sheet(&mut store);
    assert!(store.set_iterative_calculation(iterates, 100, 0.001));
    if stepwise {
        for input in inputs {
            enter(&mut store, sheet, std::slice::from_ref(input));
        }
    } else {
        enter(&mut store, sheet, inputs);
    }
    (store, sheet)
}

/// Loops through a spill as Excel 16.0 shows them, without iterative
/// calculation and with it (100 iterations, 0.001).
#[test]
fn a_loop_through_a_spill_shows_what_excel_shows() {
    let cases: &[(&[(&str, &str)], [&str; 2])] = &[
        (
            &[("A1", "=SEQUENCE(3)+B1*0"), ("B1", "=A2")],
            ["1 2 3 | 0 |  | ", "1 2 3 | 2 |  | "],
        ),
        (
            &[("A1", "=SEQUENCE(2)+B1"), ("B1", "=A2/2")],
            [
                "1 2 | 0 |  | ",
                "2.9990234375 3.9990234375 | 1.99951171875 |  | ",
            ],
        ),
        (
            &[
                ("A1", "=SEQUENCE(2)+D1*0"),
                ("B1", "=A2"),
                ("C1", "=SEQUENCE(2)+B1*0"),
                ("D1", "=C2"),
            ],
            ["1 2 | 2 | 1 2 | 0", "1 2 | 2 | 1 2 | 2"],
        ),
        (
            &[
                ("A1", "=SEQUENCE(3)+C1*0"),
                ("B1", "=A2+1"),
                ("C1", "=B1*2"),
            ],
            ["1 2 3 | 3 | 0 | ", "1 2 3 | 3 | 6 | "],
        ),
    ];
    for &(inputs, expected) in cases {
        for (iterates, expected) in [false, true].into_iter().zip(expected) {
            for stepwise in [false, true] {
                let (store, sheet) = enter_loop(inputs, iterates, stepwise);
                let columns = ["A1", "B1", "C1", "D1"].map(|top| column_from(&store, sheet, top));
                assert_eq!(
                    columns.join(" | "),
                    expected,
                    "{inputs:?}, iterates {iterates}, stepwise {stepwise}"
                );
            }
        }
    }
}

/// Loops of nothing but spills. With iterative calculation they grow by the
/// same step 100 times, as in Excel when the formulas are entered one by one.
#[test]
fn a_loop_of_spills_shows_what_excel_shows() {
    let two: &[(&str, &str)] = &[("A1", "=SEQUENCE(2)+C2"), ("C1", "=SEQUENCE(2)+A2")];
    let itself: &[(&str, &str)] = &[("A1", "=SEQUENCE(3)+A2")];
    let cases = [
        (two, false, false, ["1 2", "3 4"]),
        (two, false, true, ["1 2", "3 4"]),
        (two, true, true, ["401 402", "403 404"]),
        (itself, false, true, ["1 2 3", ""]),
        (itself, true, true, ["201 202 203", ""]),
    ];
    for (inputs, iterates, stepwise, expected) in cases {
        let (store, sheet) = enter_loop(inputs, iterates, stepwise);
        let columns = ["A1", "C1"].map(|top| column_from(&store, sheet, top));
        assert_eq!(columns, expected, "{inputs:?}, iterates {iterates}");
    }
}

#[test]
fn a_loop_through_a_spill_is_listed_until_an_edit_breaks_it() {
    let inputs = [("A1", "=SEQUENCE(3)+B1*0"), ("B1", "=A2"), ("E1", "=B1+5")];
    let (mut store, sheet) = enter_loop(&inputs, false, true);
    assert_eq!(shown(&store, sheet, 0, 4), "5");
    assert_eq!(
        store.circular_references(),
        vec![2, sheet, 0, 0, sheet, 0, 1]
    );
    enter(&mut store, sheet, &[("B1", "5")]);
    assert_eq!(column_from(&store, sheet, "A1"), "1 2 3");
    assert_eq!(shown(&store, sheet, 0, 4), "10");
    assert!(store.circular_references().is_empty());
}

/// Excel leaves contested cells to the spill that holds them, in whichever
/// order the two were entered, until it gives them up.
#[test]
fn a_spill_keeps_the_cells_it_holds() {
    let wide = ("A2", "=SEQUENCE(1,E1)");
    let tall = ("B1", "=SEQUENCE(3)");
    for (holder, other) in [(wide, tall), (tall, wide)] {
        let mut store = CellStore::new();
        let sheet = dense_sheet(&mut store);
        enter(&mut store, sheet, &[("E1", "3")]);
        enter(&mut store, sheet, &[holder]);
        enter(&mut store, sheet, &[other]);
        let shows = |store: &CellStore, (cell, _): (&str, &str)| {
            let (row, column) = position(cell);
            shown(store, sheet, row, column)
        };
        assert_eq!(shows(&store, holder), "1");
        assert_eq!(shows(&store, other), "#SPILL!");
        store.recompute_all_sheets();
        assert_eq!(shows(&store, other), "#SPILL!");

        // The wide spill shrinks to one cell and grows back.
        enter(&mut store, sheet, &[("E1", "1")]);
        assert_eq!(column_from(&store, sheet, "B1"), "1 2 3");
        enter(&mut store, sheet, &[("E1", "3")]);
        assert_eq!(shows(&store, wide), "#SPILL!");
        assert_eq!(column_from(&store, sheet, "B1"), "1 2 3");
    }
}

#[test]
fn a_spill_whose_source_is_deleted_releases_its_cells() {
    for removes_sheet in [false, true] {
        let mut store = CellStore::new();
        let calc = store.add_sheet(COLUMNS, ROWS);
        let source = store.add_sheet(COLUMNS, ROWS);
        store.set_sheet_name(calc, "calc", "Calc");
        store.set_sheet_name(source, "data", "Data");
        enter(
            &mut store,
            source,
            &[("B1", "10"), ("B2", "11"), ("B3", "12")],
        );
        enter(
            &mut store,
            calc,
            &[("A1", "=Data!B1:B3*2"), ("C1", "=SUM(A2:A3)")],
        );
        assert_eq!(shown(&store, calc, 0, 2), "46");

        if removes_sheet {
            assert!(store.remove_sheet(source));
        } else {
            assert!(store.remove_cols(source, 1, 1));
        }
        store.commit_sources();
        assert_eq!(column_from(&store, calc, "A1"), "#REF!");
        assert_eq!(shown(&store, calc, 0, 2), "0");
    }
}
