//! Counting over ranges longer or wider than their sheet, as in a file that ends
//! at its last filled cell: each formula gives what it gives on a sheet with room.

use crate::store::CellStore;
use crate::tests::support::shown;

const ROWS: usize = 8;

/// Two sheets with the same cells in A1:C8, some of them empty, and `formulas`
/// on a third. The first sheet has `rows` and `columns`, the second is longer by
/// `more_rows`.
fn results(formulas: &[&str], (rows, columns): (usize, usize), more_rows: usize) -> Vec<String> {
    let mut store = CellStore::new();
    let data = store.add_sheet(columns, rows);
    let other = store.add_sheet(columns, rows + more_rows);
    let report = store.add_sheet(1, formulas.len());
    for (sheet, name) in [(data, "Data"), (other, "Other"), (report, "Report")] {
        store.set_sheet_name(sheet, name, name);
    }

    for sheet in [data, other] {
        for (row, text) in ["x", "", "y", "x"].into_iter().enumerate() {
            store.set_string(sheet, row, 0, text, 0);
        }
        store.set_number(sheet, 5, 0, 5.0, 0);
        store.set_formula(sheet, 6, 0, "=\"\"", 0);
        store.set_formula(sheet, 7, 0, "=1/0", 0);
        for row in 0..ROWS {
            store.set_number(sheet, row, 1, if row % 2 == 0 { 3.0 } else { -4.0 }, 0);
        }
        store.set_bool(sheet, 7, 2, true, 0);
    }

    for (row, formula) in formulas.iter().enumerate() {
        store.set_formula(report, row, 0, formula, 0);
    }
    for sheet in [data, other, report] {
        store.recompute(sheet);
    }

    (0..formulas.len())
        .map(|row| shown(&store, report, row, 0))
        .collect()
}

#[test]
fn counts_past_the_sheet_are_those_of_a_sheet_with_room() {
    const FORMULAS: &[(&str, &str)] = &[
        ("=COUNTBLANK(Data!A1:A20)", "15"),
        ("=COUNTBLANK(Data!A:A)", "1048571"),
        ("=COUNTBLANK(Data!C10:C20)", "11"),
        ("=COUNTBLANK(Data!A1:E8)", "26"),
        ("=COUNTBLANK(OFFSET(Data!A1,0,0,20,1))", "15"),
        ("=COUNTIF(Data!A1:A20,\"\")", "15"),
        ("=COUNTIF(Data!A1:A20,\"=\")", "13"),
        ("=COUNTIF(Data!A1:A20,\"<>x\")", "18"),
        ("=COUNTIF(Data!A1:A20,\"<>\")", "7"),
        ("=COUNTIF(Data!B1:B20,\"<>3\")", "16"),
        ("=COUNTIF(Data!B1:B20,\">0\")", "4"),
        ("=COUNTIF(Data!A1:A20,5)", "1"),
        ("=COUNTIF(Data!A1:XFD1048576,\"<>x\")", "17179869182"),
        ("=COUNTIF(OFFSET(Data!A1,0,0,20,1),\"<>x\")", "18"),
        ("=COUNTIFS(Data!A1:A20,\"<>x\",Data!B1:B20,\"<>3\")", "15"),
        ("=COUNTIFS(Data!A1:A20,\"<>x\",Data!Z1:Z20,\"\")", "18"),
        ("=COUNTIFS(Data!A1:A20,\"<>x\",Other!A1:A20,\"<>x\")", "18"),
        ("=COUNTIFS(Data!A1:A20,\"\",Data!B1:B19,\"\")", "#VALUE!"),
        ("=SUMIFS(Other!B1:B20,Data!A1:A20,\"\")", "2"),
        ("=SUMIFS(Data!B1:B20,Other!A1:A20,\"\")", "2"),
        ("=SUMIF(Data!C1:C20,\"\",Data!B1:B20)", "0"),
        ("=SUMIF(Data!Z1:Z20,\"\",Data!B1:B20)", "-4"),
        ("=AVERAGEIFS(Data!B1:B20,Data!Z1:Z20,\"\")", "-0.5"),
        ("=MAXIFS(Data!B1:B20,Data!Z1:Z20,\"\")", "3"),
        ("=MINIFS(Data!B10:B20,Data!A10:A20,\"\")", "0"),
    ];
    let formulas: Vec<&str> = FORMULAS.iter().map(|&(formula, _)| formula).collect();
    let shapes = [
        ("tight", (ROWS, 3), 0),
        ("with a longer second sheet", (ROWS, 3), 7),
        ("with room", (40, 30), 0),
    ];

    let mut wrong = Vec::new();
    for (name, shape, more_rows) in shapes {
        let shows = results(&formulas, shape, more_rows);
        for ((formula, expected), shown) in FORMULAS.iter().zip(shows) {
            if shown != *expected {
                wrong.push(format!(
                    "{formula} on sheets {name}: {shown}, not {expected}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Enough searches for the pass to keep the list. On a sheet of eight rows, A10
/// would stand where the storage holds B2, and column Z beyond its end.
#[test]
fn repeated_searches_past_the_sheet_find_nothing() {
    let formulas = [
        "=IFNA(MATCH(-4,Data!A10:A20,0),\"none\")",
        "=IFNA(MATCH(-4,Data!Z1:Z20,0),\"none\")",
        "=COUNTIF(Data!A10:A20,-4)",
        "=COUNTIF(Data!Z1:Z20,-4)",
    ]
    .repeat(20);

    let shows = results(&formulas, (ROWS, 3), 0);

    for (formula, shown) in formulas.iter().zip(shows) {
        let expected = if formula.contains("MATCH") {
            "none"
        } else {
            "0"
        };
        assert_eq!(shown, expected, "{formula}");
    }
}

/// Whether a range is one row or column, and where halving starts, comes from the
/// range as written. The sheet with room shows the same.
#[test]
fn lookups_read_the_range_as_written() {
    const FORMULAS: &[(&str, &str)] = &[
        ("=MATCH(3,Data!C1:F8,0)", "#N/A"),
        ("=MATCH(3,Data!B1:B20,0)", "1"),
        ("=XMATCH(3,Data!B8:C20)", "#VALUE!"),
        ("=XMATCH(3,Data!B1:B20,0,2)", "3"),
        ("=XMATCH(5,Data!A6:A7,0,2)", "1"),
        ("=XMATCH(9,Data!A6:A6,1,2)", "#N/A"),
        ("=XMATCH(9,Data!B7:B12,1,2)", "3"),
        ("=XMATCH(FALSE,Data!B1:B20,1)", "9"),
        ("=XMATCH(FALSE,Data!B1:B20,1,-1)", "20"),
        ("=XMATCH(Data!Z1,Data!B1:B20)", "9"),
        ("=XMATCH(Data!Z1,Data!A1:A20)", "5"),
        ("=XMATCH(Data!Z1,Data!A1:A20,0,-1)", "20"),
        ("=XMATCH(9,Data!B1:B20,-1)", "1"),
        ("=LOOKUP(3,Data!B1:E1)", "3"),
        ("=LOOKUP(3,Data!B1:E3)", "3"),
        ("=LOOKUP(3,Data!B1:B1,Data!A15:A15)", "0"),
    ];
    let formulas: Vec<&str> = FORMULAS.iter().map(|&(formula, _)| formula).collect();

    let tight = results(&formulas, (ROWS, 3), 0);
    let with_room = results(&formulas, (40, 30), 0);

    let expected: Vec<_> = FORMULAS.iter().map(|&(_, expected)| expected).collect();
    assert_eq!(with_room, expected);
    assert_eq!(tight, expected);
}

/// A long and a wide sheet have 116,383 cells between them, but span
/// 1.6 billion. Walking that rectangle would keep this test busy for minutes.
#[test]
fn a_long_and_a_wide_sheet_meet_in_few_cells() {
    let mut store = CellStore::new();
    let long = store.add_sheet(1, 100_000);
    let wide = store.add_sheet(16_384, 1);
    let report = store.add_sheet(1, 3);
    for (sheet, name) in [(long, "Long"), (wide, "Wide"), (report, "Report")] {
        store.set_sheet_name(sheet, name, name);
    }
    store.set_number(long, 0, 0, 1.0, 0);
    store.set_number(long, 5, 0, 1.0, 0);
    store.set_number(wide, 0, 0, 1.0, 0);
    store.set_number(wide, 0, 7, 1.0, 0);

    let formulas = [
        "=COUNTIFS(Long!A:XFD,1,Wide!A:XFD,1)",
        "=COUNTIFS(Long!A:XFD,\"\",Wide!A:XFD,\"\")",
        "=SUMIFS(Wide!A:XFD,Long!A:XFD,\"\")",
    ];
    for (row, formula) in formulas.into_iter().enumerate() {
        store.set_formula(report, row, 0, formula, 0);
    }
    store.recompute(report);

    let shows = [0, 1, 2].map(|row| shown(&store, report, row, 0));
    assert_eq!(shows, ["1", "17179869181", "1"]);
}

/// Three rows were saved with the link, and nobody knows what follows them.
#[test]
fn the_unsaved_cells_of_a_linked_workbook_are_not_empty() {
    let mut store = CellStore::new();
    let own = store.add_sheet(1, 5);
    store.set_sheet_name(own, "Own", "Own");
    let linked = store.add_external_sheet("Budget.xlsx", "Annual", 2, 3);
    store.set_number(linked, 0, 0, 7.0, 0);
    store.set_number(linked, 2, 0, 9.0, 0);
    let formulas = [
        ("=COUNTBLANK([Budget.xlsx]Annual!A1:A9)", "1"),
        ("=COUNTBLANK([Budget.xlsx]Annual!A1:C9)", "4"),
        ("=COUNTIF([Budget.xlsx]Annual!A1:A9,\"<>7\")", "2"),
        (
            "=COUNTIFS([Budget.xlsx]Annual!A1:A9,\"\",Own!A1:A9,\"\")",
            "1",
        ),
        (
            "=COUNTIFS(Own!A1:A9,\"\",[Budget.xlsx]Annual!A1:A9,\"<>7\")",
            "2",
        ),
        ("=XMATCH(TRUE,[Budget.xlsx]Annual!A3:A9,1)", "#N/A"),
        ("=XMATCH(TRUE,Own!A5:A9,1)", "1"),
    ];
    let report = store.add_sheet(1, formulas.len());

    for (row, (formula, _)) in formulas.iter().enumerate() {
        store.set_formula(report, row, 0, formula, 0);
    }
    store.recompute(report);

    for (row, (formula, expected)) in formulas.into_iter().enumerate() {
        assert_eq!(shown(&store, report, row, 0), expected, "{formula}");
    }
}
