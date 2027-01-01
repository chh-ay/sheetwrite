//! Circular references while iteration is off, step by step as recorded in
//! Excel 16.0.20625: a formula on a loop, and every formula that reads one,
//! shows 0. Where Excel keeps a value it calculated before the loop closed,
//! these steps show 0, the documented difference.

use super::*;

/// A1-style cell name as (row, column).
fn cell(name: &str) -> (usize, usize) {
    let column = usize::from(name.as_bytes()[0] - b'A');
    let row: usize = name[1..].parse().unwrap_or(1);
    (row - 1, column)
}

fn shown(store: &CellStore, sheet: u32, names: &[&str]) -> String {
    names
        .iter()
        .map(|name| {
            let (row, column) = cell(name);
            let value = store.get_cell(sheet, row, column);
            value.string().map_or_else(
                || format!("{name}={}", value.num()),
                |text| format!("{name}={text}"),
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A cell, the number or formula entered in it, and the cells shown after.
type Step<'a> = (&'a str, &'a str, &'a str);

/// Enters each step's number or formula and commits it, as the grid does,
/// then compares the cells read with the expected text of that step.
fn check_steps(sheet_cells: &[&str], steps: &[Step<'_>]) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 10);
    for &(target, source, expected) in steps {
        let (row, column) = cell(target);
        match source.parse::<f64>() {
            Ok(number) => store.set_number(sheet, row, column, number, 0),
            Err(_) => {
                store.set_formula(sheet, row, column, source, 0);
            }
        }
        store.commit_sources();
        assert_eq!(
            shown(&store, sheet, sheet_cells),
            expected,
            "after {target} {source}"
        );
    }
}

#[test]
fn a_loop_and_its_readers_show_0_until_an_edit_breaks_it() {
    // Excel keeps D1 at 10 and E1 at FALSE after the loop closes.
    check_steps(
        &["A1", "D1", "E1"],
        &[
            ("A1", "5", "A1=5 D1=0 E1=0"),
            ("D1", "=A1*2", "A1=5 D1=10 E1=0"),
            ("E1", "=ISERROR(A1)", "A1=5 D1=10 E1=0"),
            ("A1", "=A1+1", "A1=0 D1=0 E1=0"),
            ("A1", "=5", "A1=5 D1=10 E1=0"),
        ],
    );
    check_steps(
        &["A1", "A2", "A3"],
        &[
            ("A1", "2", "A1=2 A2=0 A3=0"),
            ("A2", "3", "A1=2 A2=3 A3=0"),
            ("A3", "=SUM(A1:A3)", "A1=2 A2=3 A3=0"),
        ],
    );
    // Formulas entered after the loop read it as circular, as in Excel:
    // LEN(A1) and ISNUMBER(A1) show 0, not 1 and TRUE.
    check_steps(
        &["A1", "B1", "C1", "D1", "E1", "F1"],
        &[
            ("A1", "=A1+1", "A1=0 B1=0 C1=0 D1=0 E1=0 F1=0"),
            ("B1", "=A1+100", "A1=0 B1=0 C1=0 D1=0 E1=0 F1=0"),
            ("C1", "=LEN(A1)", "A1=0 B1=0 C1=0 D1=0 E1=0 F1=0"),
            ("D1", "=ISNUMBER(A1)", "A1=0 B1=0 C1=0 D1=0 E1=0 F1=0"),
            ("E1", "=7", "A1=0 B1=0 C1=0 D1=0 E1=7 F1=0"),
            ("F1", "=E1*2", "A1=0 B1=0 C1=0 D1=0 E1=7 F1=14"),
            ("A1", "=5", "A1=5 B1=105 C1=1 D1=1 E1=7 F1=14"),
        ],
    );
    check_steps(
        &["A1", "B1"],
        &[
            ("A1", "=A1&\"x\"", "A1=0 B1=0"),
            ("B1", "=LEN(A1)", "A1=0 B1=0"),
        ],
    );
    // Excel keeps A1 at 1 when B1 closes the loop.
    check_steps(
        &["A1", "B1", "C1"],
        &[
            ("A1", "=B1+1", "A1=1 B1=0 C1=0"),
            ("B1", "=A1+1", "A1=0 B1=0 C1=0"),
            ("C1", "=B1", "A1=0 B1=0 C1=0"),
            ("B1", "=10", "A1=11 B1=10 C1=10"),
        ],
    );
}

#[test]
fn a_loop_that_offset_or_indirect_closes_is_listed() {
    let loops = |cells: &[(&str, &str)]| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(10, 10);
        for &(name, source) in cells {
            let (row, column) = cell(name);
            store.set_formula(sheet, row, column, source, 0);
        }
        store.commit_sources();
        let names: Vec<&str> = cells.iter().map(|&(name, _)| name).collect();
        (shown(&store, sheet, &names), store.circular_references())
    };

    assert_eq!(
        loops(&[("G6", "=SUM(OFFSET(G6,0,0,2,1))"), ("A3", "=G6+1")]),
        ("G6=0 A3=0".to_owned(), vec![1, 0, 5, 6])
    );
    assert_eq!(
        loops(&[
            ("A3", "=H6+1"),
            ("G6", "=INDIRECT(\"H6\")+1"),
            ("H6", "=G6+1")
        ]),
        ("A3=0 G6=0 H6=0".to_owned(), vec![2, 0, 5, 6, 0, 5, 7])
    );
    // ROWS doesn't read the cells, so B1 is only a reader of the loop in A1.
    assert_eq!(
        loops(&[("A1", "=A1+1"), ("B1", "=ROWS(OFFSET(B1,0,0,2))+A1")]),
        ("A1=0 B1=0".to_owned(), vec![1, 0, 0, 0])
    );
}

/// Excel 16's results. XLOOKUP reads only what it returns: the return array if it finds
/// the key, and the fourth argument if not. D1 is found in E1, D2 isn't.
#[test]
fn xlookup_is_in_a_loop_only_through_what_it_returns() {
    for (name, formula, expected, in_loop) in [
        ("B1", "=XLOOKUP(D2,E1:E1,B1,C6)/2+5", "B1=5", false),
        ("B1", "=XLOOKUP(D1,E1:E1,C6,B1)/2+5", "B1=5", false),
        ("A7", "=XLOOKUP(D2,E1:E1,C3,B8)/2+5", "A7=5", false),
        ("A7", "=XLOOKUP(D1,E1:E1,B8,C3)/2+5", "A7=5", false),
        ("A7", "=XLOOKUP(D1,E1:E1,C3,B8)/2+5", "A7=0", false),
        ("B1", "=XLOOKUP(D1,E1:E1,B1,C6)/2+5", "B1=0", true),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(10, 10);
        store.set_number(sheet, 0, 3, 1.0, 0);
        store.set_number(sheet, 1, 3, 0.0, 0);
        store.set_number(sheet, 0, 4, 1.0, 0);
        store.set_formula(sheet, 2, 2, "=C3+1", 0);
        let (row, column) = cell(name);
        store.set_formula(sheet, row, column, formula, 0);
        store.commit_sources();

        assert_eq!(shown(&store, sheet, &[name]), expected, "{formula}");
        let (of_b1, of_c3) = (vec![1, 0, 0, 1], vec![1, 0, 2, 2]);
        let loops = if in_loop {
            [of_b1, of_c3].concat()
        } else {
            of_c3
        };
        assert_eq!(store.circular_references(), loops, "{formula}");
    }
}

/// Excel 16's results. The first two ranges hold G4 itself.
#[test]
fn a_spill_over_its_own_cell_is_a_loop_before_it_is_blocked() {
    for (formula, expected) in [
        ("=OFFSET(G4,0,0,4)", "G4=0"),
        ("=OFFSET(G4,-1,0,4)", "G4=0"),
        ("=OFFSET(G4,1,0,4)", "G4=#SPILL!"),
        ("=OFFSET(G4,1,1,4)", "G4=#SPILL!"),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(10, 10);
        store.set_number(sheet, 5, 6, 9.0, 0);
        store.set_formula(sheet, 3, 6, formula, 0);
        store.commit_sources();
        assert_eq!(shown(&store, sheet, &["G4"]), expected, "{formula}");
    }
}

/// D1 never reads B1, which is in the loop, so it is no member of it.
#[test]
fn only_real_reads_put_a_formula_into_a_loop_through_a_spill() {
    for formula in [
        "=C1",
        "=INDEX(B1:C1,1,2)",
        "=IF(C1=7,C1,B1)",
        "=CHOOSE(2,B1,C1)",
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 5);
        store.set_formula(sheet, 0, 0, "=SEQUENCE(3)+B1*0+D1", 0);
        store.set_formula(sheet, 0, 1, "=A2", 0);
        store.set_number(sheet, 0, 2, 7.0, 0);
        store.set_formula(sheet, 0, 3, formula, 0);
        store.commit_sources();
        assert_eq!(
            shown(&store, sheet, &["B1", "D1"]),
            "B1=0 D1=7",
            "{formula}"
        );
    }
}

/// E12 counts itself. D23 reads that loop through C12 and F12, although C13 alone
/// already matches.
#[test]
fn a_range_with_a_reader_of_a_loop_shows_0_also_beside_a_match() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(24, 24);
    for (name, formula) in [
        ("A3", "=TRUE"),
        ("B3", "=A3"),
        ("C12", "=COUNTIF(INDIRECT(\"F1:F24\"),A12)"),
        ("E12", "=COUNTIFS(E2:E21,D12,D2:D21,\"<>\")"),
        ("F12", "=XLOOKUP(B1:B12,E1:E24,B1:B24,\"none\")"),
        ("C13", "=MATCH(A3,OFFSET(B1,0,0,24,1),0)"),
        ("D23", "=XMATCH(3,C1:C24)"),
    ] {
        let (row, column) = cell(name);
        store.set_formula(sheet, row, column, formula, 0);
    }
    store.commit_sources();
    assert_eq!(shown(&store, sheet, &["C13", "D23"]), "C13=3 D23=0");
}

/// INDEX reads only the cell that it picks, so another cell of its range may read
/// the formula.
#[test]
fn index_reads_only_the_cell_that_it_picks() {
    for formula in ["=INDEX(A1:A3,1)", "=INDEX(A1:A3,MATCH(1,C1:C3,0))"] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 5);
        store.set_number(sheet, 0, 0, 10.0, 0);
        store.set_formula(sheet, 1, 0, "=B1+1", 0);
        store.set_number(sheet, 2, 0, 30.0, 0);
        store.set_number(sheet, 0, 2, 1.0, 0);
        store.set_formula(sheet, 0, 1, formula, 0);
        store.commit_sources();
        let values = shown(&store, sheet, &["B1", "A2"]);
        assert_eq!(values, "B1=10 A2=11", "{formula}");
        assert!(store.circular_references().is_empty(), "{formula}");
    }
}

/// SUMIFS and SUMIF add the matching rows only, so a row that doesn't match may
/// read the result. Excel stored such results in a real workbook, where INDIRECT
/// gives the summed column.
#[test]
fn conditional_sums_read_only_the_rows_that_match() {
    for formula in [
        "=SUMIFS(INDIRECT(\"B1:B3\"),A1:A3,\"x\")",
        "=SUMIF(A1:A3,\"x\",INDIRECT(\"B1:B3\"))",
        "=MAXIFS(INDIRECT(\"B1:B3\"),A1:A3,\"x\")",
        "=AVERAGEIFS(INDIRECT(\"B1:B3\"),A1:A3,\"x\")",
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 5);
        for (row, text) in ["x", "y", "z"].into_iter().enumerate() {
            store.set_string(sheet, row, 0, text, 0);
        }

        store.set_number(sheet, 0, 1, 10.0, 0);
        store.set_formula(sheet, 1, 1, "=C1+1", 0);
        store.set_number(sheet, 2, 1, 30.0, 0);
        store.set_formula(sheet, 0, 2, formula, 0);
        store.commit_sources();
        let values = shown(&store, sheet, &["C1", "B2"]);
        assert_eq!(values, "C1=10 B2=11", "{formula}");
        assert!(store.circular_references().is_empty(), "{formula}");
    }
}

/// Each loop's cells, sheet-qualified, in row-major order; a formula that
/// only reads a loop is in none.
#[test]
fn circular_references_list_each_loop() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 10);
    assert!(store.circular_references().is_empty());
    store.set_formula(sheet, 2, 2, "=C3+1", 0);
    store.set_formula(sheet, 0, 0, "=B1", 0);
    store.set_formula(sheet, 0, 1, "=A1", 0);
    store.set_formula(sheet, 3, 3, "=A1+C3", 0);
    store.commit_sources();
    assert_eq!(
        store.circular_references(),
        vec![2, sheet, 0, 0, sheet, 0, 1, 1, sheet, 2, 2]
    );
    let revision = store.circular_revision();
    store.set_number(sheet, 0, 1, 4.0, 0);
    store.commit_sources();
    assert_eq!(store.circular_references(), vec![1, sheet, 2, 2]);
    assert_ne!(store.circular_revision(), revision);
}

/// A loaded file's loop keeps the values the file saved, as Excel shows
/// them on open, through a recalculation no edit started (here the clock's,
/// which the loop reads); an edit that reaches the loop shows 0.
#[test]
fn a_loaded_loop_keeps_its_saved_values_until_an_edit_reaches_it() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 10);
    store.begin_page_load();
    // A1 =B1 and B1 =C1+A1 saved as 3, C1 3, D1 =A1*2 saved as 6.
    assert_eq!(
        store.set_sparse_block(
            sheet,
            0,
            0,
            1,
            4,
            &[0, 1, 2, 3],
            &[KIND_NUMBER, KIND_NUMBER, KIND_NUMBER, KIND_NUMBER],
            &[3.0, 3.0, 3.0, 6.0],
            &[],
            &[0],
            &[0, 0, 0, 0],
            &[0, 1, 3],
            vec![
                "=B1".to_owned(),
                "=C1+A1+NOW()*0".to_owned(),
                "=A1*2".to_owned(),
            ]
        ),
        0
    );
    store.commit_sources();
    let row = |store: &CellStore| -> Vec<f64> {
        (0..4)
            .map(|column| number(store, sheet, 0, column))
            .collect()
    };
    assert_eq!(row(&store), [3.0, 3.0, 3.0, 6.0]);

    assert!(store.recompute_volatile(46_000.0));
    assert_eq!(row(&store), [3.0, 3.0, 3.0, 6.0]);

    store.set_number(sheet, 0, 2, 5.0, 0);
    store.commit_sources();
    assert_eq!(row(&store), [0.0, 0.0, 5.0, 0.0]);
}
