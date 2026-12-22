//! Cases recorded in Excel with their cells set up as Excel had them: a
//! first sheet holding `cells`, a sheet `Data` holding `data`, and each
//! formula in column D.

use super::SpillCase;
use crate::store::CellStore;
use crate::tests::support::{assert_formulas, shown, write_cells};

/// Cells by A1 address, each written as [`write_cells`] reads it.
type Cells<'a> = &'a [(&'a str, &'a str)];

/// Room for the longest recorded spill, 2,000 rows.
const SHEET_ROWS: usize = 2_100;
const SHEET_COLUMNS: usize = 16;
/// Column D, where Excel calculated each formula.
const CASE_COLUMN: usize = 3;
/// Row 4, where Excel calculated each spilling formula.
const SPILL_ROW: usize = 3;

/// The row and column of an A1 address.
fn address(a1: &str) -> (usize, usize) {
    let digits_at = a1
        .find(|character: char| character.is_ascii_digit())
        .unwrap_or(a1.len());
    let (letters, digits) = a1.split_at(digits_at);
    let column = letters.bytes().fold(0, |total, letter| {
        total * 26 + usize::from(letter - b'A' + 1)
    });
    let row: usize = digits.parse().unwrap_or(1);
    (row - 1, column - 1)
}

fn write_addressed(store: &mut CellStore, sheet: u32, cells: Cells<'_>) {
    let mut grid: Vec<Vec<&str>> = Vec::new();
    for &(a1, input) in cells {
        let (row, column) = address(a1);
        if grid.len() <= row {
            grid.resize(row + 1, Vec::new());
        }
        if grid[row].len() <= column {
            grid[row].resize(column + 1, "");
        }
        grid[row][column] = input;
    }
    let rows: Vec<&[&str]> = grid.iter().map(Vec::as_slice).collect();
    write_cells(store, sheet, &rows);
}

fn workbook(cells: Cells<'_>, data: Cells<'_>) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(SHEET_COLUMNS, SHEET_ROWS);
    let data_sheet = store.add_sheet(SHEET_COLUMNS, SHEET_ROWS);
    store.set_sheet_name(sheet, "sheet1", "Sheet1");
    store.set_sheet_name(data_sheet, "data", "Data");
    write_addressed(&mut store, sheet, cells);
    write_addressed(&mut store, data_sheet, data);
    (store, sheet)
}

/// Evaluates each case, one per row of column D, and compares the value
/// each cell shows.
fn assert_results_with(cells: Cells<'_>, data: Cells<'_>, cases: &[(&str, &str)]) {
    let (mut store, sheet) = workbook(cells, data);
    assert_formulas(&mut store, sheet, CASE_COLUMN, cases);
}

/// Evaluates each formula alone at D4 and compares the array it spills,
/// read row by row.
fn assert_spills_with(cells: Cells<'_>, data: Cells<'_>, cases: &[SpillCase<'_>]) {
    let mismatches: Vec<String> = cases
        .iter()
        .filter_map(|&(formula, columns, expected)| {
            let (mut store, sheet) = workbook(cells, data);
            store.set_formula(sheet, SPILL_ROW, CASE_COLUMN, formula, 0);
            store.commit_sources();
            let actual: Vec<String> = (0..expected.len())
                .map(|index| {
                    shown(
                        &store,
                        sheet,
                        SPILL_ROW + index.div_euclid(columns),
                        CASE_COLUMN + index % columns,
                    )
                })
                .collect();
            (actual != expected)
                .then(|| format!("{formula}: expected {expected:?}, got {actual:?}"))
        })
        .collect();
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

#[test]
fn randarray_passes_an_error_cell_on() {
    assert_results_with(
        &[("B2", "=1/0"), ("B3", "'x")],
        &[],
        &[("=RANDARRAY(B2)", "#DIV/0!")],
    );
}

#[test]
fn euroconvert_reads_error_cells_and_other_sheets() {
    assert_results_with(
        &[
            ("A1", "4"),
            ("B1", "4"),
            ("B2", "=TRUE"),
            ("B3", "=1/0"),
            ("B4", "'dem"),
            ("B5", "'yes"),
            ("B6", "=FALSE"),
            ("B7", "45000"),
        ],
        &[("A1", "7")],
        &[
            ("=EUROCONVERT(B3,\"DEM\",\"EUR\")", "#VALUE!"),
            ("=EUROCONVERT(Data!A1,\"DEM\",\"EUR\")", "3.58"),
        ],
    );
}

#[test]
fn euroconvert_rounds_marks_to_euro_cents() {
    assert_results_with(&[], &[], &[("=EUROCONVERT(1,\"DEM\",\"EUR\")", "0.51")]);
}

#[test]
fn encodeurl_refuses_long_results_and_reads_other_sheets() {
    assert_results_with(
        &[
            ("A1", "=REPT(\"a\",32767)"),
            ("B1", "'a b"),
            ("A2", "=REPT(\"\u{e9}\",11000)"),
            ("B2", "'x/y"),
            ("A3", "=REPT(\"\u{e9}\",10922)"),
            ("B3", "=1/0"),
            ("B4", "'01"),
            ("B5", "=TRUE"),
            ("B6", "45000"),
        ],
        &[("A1", "'q r")],
        &[
            ("=LEN(ENCODEURL(A1))", "#VALUE!"),
            ("=LEN(ENCODEURL(A2))", "#VALUE!"),
            ("=LEN(ENCODEURL(A3))", "#VALUE!"),
            ("=ENCODEURL(B3)", "#DIV/0!"),
            ("=ENCODEURL(Data!A1)", "q%20r"),
        ],
    );
}

#[test]
fn phonetic_of_any_reference_is_not_available() {
    assert_results_with(
        &[
            ("A1", "'\u{6771}\u{4eac}"),
            ("B1", "'x"),
            ("C1", "1"),
            ("A2", "'abc"),
            ("B2", "'y"),
            ("C2", "2"),
            ("A3", "12.5"),
            ("C3", "3"),
            ("A4", "=TRUE"),
            ("A5", "=1/0"),
            ("A6", "'"),
            ("A7", "=\"x\"&\"y\""),
            ("A8", "'123"),
            ("A9", "=NA()"),
            ("A10", "'e\u{301}"),
            ("A11", "=REPT(\"a\",20000)"),
            ("A12", "=REPT(\"b\",20000)"),
            ("A13", "45000"),
        ],
        &[("A1", "'d1")],
        &[
            ("=PHONETIC(A5)", "#N/A"),
            ("=PHONETIC(A7)", "#N/A"),
            ("=PHONETIC(Data!A1)", "#N/A"),
            ("=PHONETIC(Data:Data2!A1)", "#VALUE!"),
            ("=PHONETIC(A9)", "#N/A"),
            ("=LEN(PHONETIC(A11:A12))", "#N/A"),
        ],
    );
}

#[test]
fn filterxml_lists_every_node_value() {
    assert_spills_with(
        &[("A1", "'<r><a id=\"1\">x</a><a id=\"2\">2.5</a><b>TRUE</b><c/><d> 7 </d><e>1E3</e><f>-0</f><g>&amp;&lt;&#65;</g><h><![CDATA[c<d]]></h><i><j>p</j><j>q</j></i></r>")],
        &[],
        &[
            ("=FILTERXML(A1,\"//node()\")", 1, &["#VALUE!", "x", "#VALUE!", "2.5", "#VALUE!", "TRUE", "#VALUE!", "#VALUE!", "7", "#VALUE!", "1000", "#VALUE!", "0", "#VALUE!", "&<A", "#VALUE!", "c<d", "#VALUE!", "#VALUE!", "p"]),
        ],
    );
}

#[test]
fn filterxml_reads_other_sheets_and_error_cells() {
    assert_results_with(
        &[("B1", "'<a>1</a>"), ("B2", "'<a>2</a>"), ("B3", "=1/0")],
        &[("A1", "'<r><v>9</v></r>")],
        &[
            ("=FILTERXML(Data!A1,\"//v\")", "9"),
            ("=FILTERXML(B3,\"/a\")", "#DIV/0!"),
        ],
    );
}

#[test]
fn filterxml_spills_two_thousand_rows() {
    assert_spills_with(
        &[("B1", "'<a>1</a>"), ("B2", "'<a>2</a>"), ("B3", "=1/0")],
        &[("A1", "'<r><v>9</v></r>")],
        &[(
            "=FILTERXML(\"<r>\"&REPT(\"<v>1</v>\",2000)&\"</r>\",\"//v\")",
            1,
            &[
                "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1",
                "1", "1", "1", "1",
            ],
        )],
    );
}

#[test]
fn filterxml_reads_an_operator_chain_of_any_length() {
    assert_results_with(
        &[("B1", "'<r><v>9</v></r>")],
        &[],
        &[
            ("=FILTERXML(B1,\"//v[\"&REPT(\"0+\",12000)&\"1]\")", "9"),
            ("=FILTERXML(B1,\"//v[\"&REPT(\"0=\",12000)&\"1]\")", "9"),
            ("=FILTERXML(B1,\"//v[\"&REPT(\"0 or \",6000)&\"1]\")", "9"),
            ("=FILTERXML(B1,REPT(\"//v|\",6000)&\"//v\")", "9"),
        ],
    );
}

#[test]
fn usdollar_passes_an_error_cell_on() {
    assert_results_with(&[("A1", "=1/0")], &[], &[("=USDOLLAR(A1)", "#DIV/0!")]);
}
