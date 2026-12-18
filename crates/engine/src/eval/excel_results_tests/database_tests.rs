//! Database function results checked against Excel.

use super::*;

/// The orchard table of the database function pages: criteria `A1:F3`
/// ask for apple trees from 10 to 16 high, or pear trees.
const ORCHARD: &[&[&str]] = &[
    &["Tree", "Height", "Age", "Yield", "Profit", "Height"],
    &["'=Apple", ">10", "<16", "", "", "<16"],
    &["'=Pear"],
    &["Tree", "Height", "Age", "Yield", "Profit"],
    &["Apple", "18", "20", "14", "105"],
    &["Pear", "12", "12", "10", "96"],
    &["Cherry", "13", "14", "9", "105"],
    &["Apple", "14", "15", "10", "75"],
    &["Pear", "9", "8", "8", "77"],
    &["Apple", "8", "9", "6", "45"],
];

/// One input written over [`ORCHARD`], at a row and column from 0.
struct CellEdit {
    row: usize,
    column: usize,
    input: &'static str,
}

impl CellEdit {
    const fn new(row: usize, column: usize, input: &'static str) -> Self {
        Self { row, column, input }
    }
}

/// [`ORCHARD`] with `edits` applied.
fn orchard_with(edits: &[CellEdit]) -> Vec<Vec<&'static str>> {
    const ROWS: usize = 16;
    const COLS: usize = 6;
    let mut grid = vec![vec![""; COLS]; ROWS];
    for (row, cells) in ORCHARD.iter().enumerate() {
        grid[row][..cells.len()].copy_from_slice(cells);
    }
    for edit in edits {
        grid[edit.row][edit.column] = edit.input;
    }
    grid
}

fn rows<'a>(grid: &'a [Vec<&'a str>]) -> Vec<&'a [&'a str]> {
    grid.iter().map(Vec::as_slice).collect()
}

/// The D-function examples, numeric and non-empty counts, DGET, field and
/// criteria errors, and error, empty and text fields.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn database_functions() {
    let examples = orchard_with(&[
        CellEdit::new(2, 1, ">12"),
        CellEdit::new(12, 0, "Tree"),
        CellEdit::new(13, 0, "'=Absent"),
    ]);
    assert_results_on(
        &rows(&orchard_with(&[])),
        &[
            ("=DAVERAGE(A4:E10,\"Yield\",A1:B2)", "~12.000000000000"),
            ("=DAVERAGE(A4:E10,3,A4:E10)", "~13.000000000000"),
            ("=DSUM(A4:E10,\"Profit\",A1:A2)", "~225.000000000000"),
            ("=DSUM(A4:E10,\"Profit\",A1:F3)", "~248.000000000000"),
            ("=DPRODUCT(A4:E10,\"Yield\",A1:F3)", "~800.000000000000"),
            ("=DMAX(A4:E10,\"Profit\",A1:F3)", "~96.000000000000"),
            ("=DMIN(A4:E10,\"Profit\",A1:F3)", "~75.000000000000"),
            ("=DVAR(A4:E10,\"Yield\",A1:A3)", "~8.800000000000"),
            ("=DVARP(A4:E10,\"Yield\",A1:A3)", "~7.040000000000"),
            ("=DSTDEV(A4:E10,\"Yield\",A1:A3)", "~2.96648"),
            ("=DSTDEVP(A4:E10,\"Yield\",A1:A3)", "~2.6533"),
            ("=DCOUNTA(A4:E10,\"Profit\",A1:F2)", "1"),
        ],
    );
    // Filter height, not age, so the counts can tell text ages apart.
    assert_results_on(
        &rows(&orchard_with(&[
            CellEdit::new(1, 2, ""),
            CellEdit::new(7, 2, "N/A"),
            CellEdit::new(9, 1, "12"),
            CellEdit::new(9, 2, "11"),
        ])),
        &[
            ("=DCOUNT(A4:E10,\"Age\",A1:F2)", "1"),
            ("=DCOUNTA(A4:E10,\"Age\",A1:F2)", "2"),
            ("=DCOUNT(A4:E10,,A1:F2)", "2"),
            ("=DCOUNTA(A4:E10,\"\",A1:F2)", "2"),
        ],
    );
    // https://support.microsoft.com/en-us/excel/functions/dget-function
    assert_results_on(
        &rows(&examples),
        &[
            ("=DGET(A4:E10,\"Yield\",A1:F3)", "10"),
            ("=DGET(A4:E10,\"Yield\",A1:A3)", "#NUM!"),
            ("=DGET(A4:E10,\"Yield\",A13:A14)", "#VALUE!"),
            ("=DSUM(A4:E10,0,A1:A2)", "#VALUE!"),
            ("=DSUM(A4:E10,6,A1:A2)", "#VALUE!"),
            ("=DSUM(A4:E10,1.5,A1:A2)", "#VALUE!"),
            ("=DSUM(A4:E10,\"Unknown\",A1:A2)", "#VALUE!"),
            ("=DSUM(A4:E10,1,A1:A1)", "#VALUE!"),
            ("=DAVERAGE(A4:E10,4,A13:A14)", "#DIV/0!"),
            ("=DVAR(A4:E10,4,A1:F3)", "#DIV/0!"),
            ("=DSTDEV(A4:E10,4,A1:F3)", "#DIV/0!"),
            ("=DVARP(A4:E10,4,A13:A14)", "#DIV/0!"),
            ("=DSTDEVP(A4:E10,4,A13:A14)", "#DIV/0!"),
            ("=DSUM(A4:E10,4)", "#VALUE!"),
        ],
    );
    let fields = orchard_with(&[
        CellEdit::new(12, 0, "Tree"),
        CellEdit::new(13, 0, "'=Cherry"),
        CellEdit::new(6, 3, "=1/0"),
        CellEdit::new(14, 0, "Tree"),
        CellEdit::new(15, 0, "'=Absent"),
        CellEdit::new(3, 5, "Optional"),
    ]);
    assert_results_on(
        &rows(&fields),
        &[
            ("=DSUM(A4:E10,4,A1:A2)", "30"),
            ("=DSUM(A4:E10,4,A13:A14)", "#DIV/0!"),
            ("=DGET(A4:E10,4,A13:A14)", "#DIV/0!"),
            ("=DCOUNT(A4:E10,4,A13:A14)", "0"),
            ("=DCOUNTA(A4:E10,4,A13:A14)", "1"),
            ("=DGET(A4:E10,1,A13:A14)", "Cherry"),
            ("=DSUM(A4:E10,4,A15:A16)", "0"),
            ("=DMAX(A4:E10,4,A15:A16)", "0"),
            ("=DMIN(A4:E10,4,A15:A16)", "0"),
            ("=DPRODUCT(A4:E10,4,A15:A16)", "0"),
            ("=DGET(A4:F10,6,A13:A14)", "0"),
            ("=DCOUNTA(A4:F10,6,A13:A14)", "0"),
            ("=DSUM(A4:E10,1,A13:A14)", "0"),
            ("=DVAR(A4:E10,1,A13:A14)", "#DIV/0!"),
        ],
    );
    assert_results_on(
        &[
            &[
                "Name", "Age", "Score", "", "", "Calc", "Age", "", "Age", "", "", "", "", "", "",
                "", "Calc", "", "", "", "", "", "", "", "", "", "age", "", "",
            ],
            &[
                "a",
                "5",
                "7",
                "",
                "=B2>6",
                "=B2>6",
                "=B2>6",
                "=AND(B2>4,C2>5)",
                ">4",
                "=C2>5",
                "=B2>6",
                "=$B$2>6",
                "=B3>6",
                "=1/(B2-7)",
                "=IF(B2>6,\"x\",\"\")",
                "5",
                ">4",
                "",
                "=B1>0",
                "=ROW(B2)=3",
                "=ROW(B$2)=3",
                "=COLUMN(D2)=4",
                "=ISBLANK(B6)",
                "=COUNT(B2:B3)=1",
                "=SUM(B$2:B2)>12",
                "=B2:B3>6",
                "=B2>6",
                "=IF(B2>6,TRUE,\"x\")",
                "=B2-5",
            ],
            &["b", "7", "9", "", "", "", "", "", "", "", "=C2<5"],
            &["c", "9", "4"],
            &["d", "3", "8"],
        ],
        &[
            ("=DSUM(A1:C5,\"Score\",E1:E2)", "13"),
            ("=DSUM(A1:C5,\"Score\",F1:F2)", "13"),
            ("=DSUM(A1:C5,\"Score\",G1:G2)", "0"),
            ("=DCOUNT(A1:C5,\"Score\",H1:H2)", "2"),
            ("=DSUM(A1:C5,\"Score\",I1:J2)", "16"),
            ("=DSUM(A1:C5,\"Score\",K1:K3)", "13"),
            ("=DSUM(A1:C5,\"Score\",L1:L2)", "0"),
            ("=DSUM(A1:C5,\"Score\",M1:M2)", "16"),
            ("=DSUM(A1:C5,\"Score\",N1:N2)", "19"),
            ("=DCOUNT(A1:C5,\"Score\",N1:N2)", "3"),
            ("=DGET(A1:C5,\"Name\",N1:N2)", "#NUM!"),
            ("=DSUM(A1:C5,\"Score\",O1:O2)", "0"),
            ("=DSUM(A1:C5,\"Score\",P1:P2)", "28"),
            ("=DSUM(A1:C5,\"Score\",Q1:Q2)", "0"),
            ("=DSUM(A1:C5,\"Score\",S1:S2)", "21"),
            ("=DSUM(A1:C5,\"Score\",T1:T2)", "9"),
            ("=DSUM(A1:C5,\"Score\",U1:U2)", "0"),
            ("=DSUM(A1:C5,\"Score\",V1:V2)", "0"),
            ("=DSUM(A1:C5,\"Score\",W1:W2)", "0"),
            ("=DSUM(A1:C5,\"Score\",X1:X2)", "8"),
            ("=DSUM(A1:C5,\"Score\",Y1:Y2)", "12"),
            ("=DSUM(A1:C5,\"Score\",Z1:Z2)", "13"),
            ("=DSUM(A1:C5,\"Score\",AA1:AA2)", "0"),
            ("=DSUM(A1:C5,\"Score\",AB1:AB2)", "13"),
            ("=DSUM(A1:C5,\"Score\",AC1:AC2)", "21"),
            ("=DSUM(A2:C5,3,E1:E2)", "12"),
            ("=DSUM(A1:C5,\"Score\",E2:E3)", "28"),
            ("=DSUM(A1:C5,\"Score\",E1:F2)", "13"),
            ("=DMIN(A1:C5,\"Score\",F1:F2)", "4"),
            ("=DAVERAGE(A1:C5,\"Score\",E1:E2)", "6.5"),
            ("=DCOUNTA(A1:C5,,F1:F2)", "2"),
            ("=DSUM(A1:C5,\"Name\",F1:F2)", "0"),
            ("=DSUM(A1:C5,\"Score\",(E1:E2,F1:F2))", "#VALUE!"),
            ("=DSUM(A1:C5,\"Score\",E1:E1)", "#VALUE!"),
            ("=DSUM((A1:C5),\"Score\",T1:T2)", "9"),
        ],
    );
}
