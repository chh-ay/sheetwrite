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
pub(super) fn assert_spills_with(cells: Cells<'_>, data: Cells<'_>, cases: &[SpillCase<'_>]) {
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

/// Recorded in Excel 16.0.20625.
#[test]
fn xlookup_returns_the_whole_row_or_column() {
    const CELLS: Cells<'_> = &[
        ("A1", "4"),
        ("B1", "7"),
        ("C1", "'a"),
        ("A2", "6"),
        ("B2", "9"),
        ("C2", "'b"),
        ("A3", "4"),
        ("B3", "11"),
        ("C3", "'c"),
        ("A4", "8"),
        ("B4", "13"),
        ("C4", "'d"),
        ("A5", "5"),
        ("B5", "10"),
        ("C5", "'e"),
        ("A6", "7"),
        ("B6", "12"),
        ("C6", "'f"),
        ("A8", "1"),
        ("B8", "2"),
        ("C8", "3"),
        ("A9", "10"),
        ("B9", "20"),
        ("C9", "30"),
        ("A10", "11"),
        ("B10", "21"),
        ("C10", "31"),
    ];
    assert_spills_with(
        CELLS,
        &[],
        &[
            ("=XLOOKUP(6,A1:A6,B1:C6)", 3, &["9", "b", ""]),
            ("=XLOOKUP(2,A8:C8,A9:C10)", 2, &["20", "", "21", ""]),
            ("=XLOOKUP(99,A1:A6,B1:C6,A9:C9)", 3, &["10", "20", "30"]),
            ("=XLOOKUP({6;8},A1:A6,B1:C6)", 2, &["9", "", "13", ""]),
            ("=XLOOKUP(6,A2,B2:C2)", 3, &["9", "b", ""]),
            ("=XLOOKUP(6,{4,6,8},{1,2,3;4,5,6})", 2, &["2", "", "5", ""]),
            (
                "=XLOOKUP(6,A1:A6,B1:C6):XLOOKUP(8,A1:A6,B1:C6)",
                3,
                &["9", "b", "", "11", "c", "", "13", "d", ""],
            ),
            (
                "=SORT(XLOOKUP(6,A1:A6,B1:C6),1,-1,TRUE)",
                3,
                &["b", "9", ""],
            ),
            (
                "=MAP({6;8},LAMBDA(k,INDEX(XLOOKUP(k,A1:A6,B1:C6),2)))",
                2,
                &["b", "", "d", ""],
            ),
        ],
    );
    assert_results_with(
        CELLS,
        &[],
        &[
            ("=INDEX(XLOOKUP(6,A1:A6,B1:C6),2)", "b"),
            ("=LET(s,A1:A6,XLOOKUP(6,s,s))", "6"),
            ("=SUM(XLOOKUP(6,A1:A6,B1:C6):XLOOKUP(8,A1:A6,B1:C6))", "33"),
            ("=LET(s,A1:A6,XLOOKUP(6,s,s))", "6"),
            ("=COUNTA(FILTER(A1:A6,A1:A6>99))", "1"),
            ("=COLUMNS(XLOOKUP(6,A1:A6,B1:C6))", "2"),
            ("=XLOOKUP(99,A1:A6,B1:C6)", "#N/A"),
            ("=XLOOKUP(99,A1:A6,B1:C6,\"none\")", "none"),
            ("=XLOOKUP(99,A1:A6,B1:C5,\"none\")", "#VALUE!"),
            ("=XLOOKUP(6,A1:A6,A9:C10)", "#VALUE!"),
            ("=XLOOKUP(2,A8:C8,B1:C3)", "#VALUE!"),
            ("=XLOOKUP({6},A1:A6,B1:C6)", "9"),
            ("=XLOOKUP(6,A2,B1:C6)", "#VALUE!"),
        ],
    );
}

/// Recorded in Excel 16.0.20625. Several keys ask for one value each.
#[test]
fn xlookup_gives_no_area_or_lambda_where_one_value_is_asked_for() {
    const CELLS: Cells<'_> = &[
        ("A1", "4"),
        ("B1", "7"),
        ("A2", "6"),
        ("B2", "9"),
        ("A9", "10"),
        ("B9", "20"),
        ("C9", "30"),
    ];
    let several = "=XLOOKUP({6;99},A1:A6,B1:C6,A9:C9)";
    assert_spills_with(CELLS, &[], &[(several, 2, &["9", "", "#VALUE!", ""])]);
    assert_results_with(
        CELLS,
        &[],
        &[
            ("=XLOOKUP(4,A1:A6,LAMBDA(x,x))", "#VALUE!"),
            ("=XLOOKUP(4,A1:A6,LAMBDA(x,x),\"none\",0,1)", "#VALUE!"),
        ],
    );
}

/// Recorded in Excel 16.0.20625.
#[test]
fn table_lookups_read_several_columns_after_one_search() {
    const CELLS: Cells<'_> = &[
        ("A1", "4"),
        ("A2", "6"),
        ("A3", "4"),
        ("A4", "8"),
        ("A5", "5"),
        ("A6", "7"),
        ("B1", "7"),
        ("B2", "9"),
        ("B3", "11"),
        ("B4", "13"),
        ("B5", "10"),
        ("B6", "12"),
    ];
    assert_spills_with(
        CELLS,
        &[],
        &[
            ("=VLOOKUP(4,A1:B6,{1;2},FALSE)", 2, &["4", "", "7", ""]),
            ("=VLOOKUP(4,A1:B6,{1,2},FALSE)", 2, &["4", "7", "", ""]),
            ("=VLOOKUP(99,A1:B6,{1;2},FALSE)", 2, &["#N/A", "", "", ""]),
            ("=VLOOKUP(4,A1:B6,{1;3},FALSE)", 2, &["#REF!", "", "", ""]),
            ("=VLOOKUP(4,A1:B6,{1;0},FALSE)", 2, &["#VALUE!", "", "", ""]),
            (
                "=VLOOKUP(4,A1:B6,{1;#N/A},FALSE)",
                2,
                &["#REF!", "", "", ""],
            ),
            (
                "=VLOOKUP({4;99},A1:B6,{1,2},FALSE)",
                2,
                &["4", "", "#N/A", ""],
            ),
            ("=VLOOKUP({4;6},A1:B6,{1;2},FALSE)", 2, &["4", "", "6", ""]),
            ("=VLOOKUP({4},A1:B6,{1;2},FALSE)", 2, &["4", "", "", ""]),
            ("=VLOOKUP(99,A1:B6,0,FALSE)", 2, &["#N/A", "", "", ""]),
            ("=HLOOKUP(4,A1:B6,{1;7},FALSE)", 2, &["#REF!", "", "", ""]),
        ],
    );
    assert_results_with(
        CELLS,
        &[],
        &[
            ("=SUM(VLOOKUP({4;8},A1:B6,{1,2},FALSE))", "12"),
            ("=COUNT(VLOOKUP(4,A1:B6,{1;3},FALSE))", "0"),
        ],
    );
}

/// Recorded in Excel 16.0.20625.
#[test]
fn a_computed_value_as_the_lookup_list() {
    const CELLS: Cells<'_> = &[
        ("A1", "4"),
        ("A2", "6"),
        ("A3", "4"),
        ("A4", "8"),
        ("A5", "5"),
        ("A6", "7"),
        ("B1", "7"),
        ("B2", "9"),
        ("B3", "11"),
        ("B4", "13"),
        ("B5", "10"),
        ("B6", "12"),
    ];
    assert_spills_with(
        CELLS,
        &[],
        &[("=HLOOKUP(7,5,{1;2},TRUE)", 2, &["#N/A", "", "", ""])],
    );
    assert_results_with(
        CELLS,
        &[],
        &[
            ("=VLOOKUP(5,A5,1,FALSE)", "5"),
            ("=VLOOKUP(5,SUM(A5),1,FALSE)", "#N/A"),
            ("=VLOOKUP(5,\"x\",1,FALSE)", "#VALUE!"),
            ("=VLOOKUP(5,1/0,1,FALSE)", "#DIV/0!"),
            ("=MATCH(5,SUM(A5),0)", "#N/A"),
            ("=XMATCH(5,SUM(A5))", "1"),
            ("=LOOKUP(5,SUM(A5))", "5"),
            ("=XLOOKUP(5,SUM(A5),5)", "5"),
            ("=XLOOKUP(5,\"x\",5)", "#N/A"),
            ("=LOOKUP(4,)", "#VALUE!"),
            ("=MATCH(4,)", "#N/A"),
        ],
    );
}

/// Recorded in Excel 16.0.20625.
#[test]
fn holidays_are_dates_or_blank() {
    const CELLS: Cells<'_> = &[
        ("A1", "45001"),
        ("A2", "=TRUE"),
        ("A3", "45003"),
        ("B1", "45001"),
        ("B2", "=FALSE"),
        ("E1", "45001"),
        ("F1", "45001"),
        ("F2", "=\"\""),
    ];
    assert_results_with(
        CELLS,
        &[],
        &[
            ("=NETWORKDAYS(45000,45010,A1:A3)", "#VALUE!"),
            ("=NETWORKDAYS(45000,45010,B1:B2)", "#VALUE!"),
            ("=NETWORKDAYS(45000,45010,E1:E3)", "7"),
            ("=NETWORKDAYS(45000,45010,F1:F2)", "#VALUE!"),
            ("=NETWORKDAYS(45000,45010,\"\")", "#VALUE!"),
            ("=NETWORKDAYS(45000,45010,{45001;\"45002\"})", "6"),
            ("=NETWORKDAYS(45000,45010,A1:A3+0)", "7"),
            ("=NETWORKDAYS.INTL(45000,45010,1,A1:A3)", "#VALUE!"),
            ("=NETWORKDAYS.INTL(45000,45010,1,B1:B2)", "#VALUE!"),
            ("=NETWORKDAYS.INTL(45000,45010,1,E1:E3)", "7"),
            ("=NETWORKDAYS.INTL(45000,45010,1,F1:F2)", "#VALUE!"),
            ("=NETWORKDAYS.INTL(45000,45010,1,\"\")", "#VALUE!"),
            ("=NETWORKDAYS.INTL(45000,45010,1,{45001;\"45002\"})", "6"),
            ("=NETWORKDAYS.INTL(45000,45010,1,A1:A3+0)", "7"),
            ("=WORKDAY(45000,5,A1:A3)", "#VALUE!"),
            ("=WORKDAY(45000,5,B1:B2)", "#VALUE!"),
            ("=WORKDAY(45000,5,E1:E3)", "45008"),
            ("=WORKDAY(45000,5,F1:F2)", "#VALUE!"),
            ("=WORKDAY(45000,5,\"\")", "#VALUE!"),
            ("=WORKDAY(45000,5,{45001;\"45002\"})", "45009"),
            ("=WORKDAY(45000,5,A1:A3+0)", "45008"),
            ("=WORKDAY.INTL(45000,5,1,A1:A3)", "#VALUE!"),
            ("=WORKDAY.INTL(45000,5,1,B1:B2)", "#VALUE!"),
            ("=WORKDAY.INTL(45000,5,1,E1:E3)", "45008"),
            ("=WORKDAY.INTL(45000,5,1,F1:F2)", "#VALUE!"),
            ("=WORKDAY.INTL(45000,5,1,\"\")", "#VALUE!"),
            ("=WORKDAY.INTL(45000,5,1,{45001;\"45002\"})", "45009"),
            ("=WORKDAY.INTL(45000,5,1,A1:A3+0)", "45008"),
            ("=WORKDAY(45000,0,A1:A3)", "45000"),
            ("=WORKDAY.INTL(45000,0,99,A1:A3)", "45000"),
            ("=WORKDAY(45000,-0.5)", "44999"),
            ("=WORKDAY(45000,2.999)", "45002"),
            ("=WORKDAY.INTL(45000,-1.5,11)", "44998"),
        ],
    );
}

#[test]
fn criteria_compare_text_that_reads_as_a_number() {
    assert_results_with(
        &[
            ("A1", "10"),
            ("A2", "'10"),
            ("A3", "'10.0"),
            ("A4", "'1e1"),
            ("A5", "' 10 "),
            ("A6", "'1000%"),
            ("A7", "'$10"),
            ("A8", "=TRUE"),
            ("A9", "'TRUE"),
            ("A11", "=\"\""),
            ("A12", "=NA()"),
            ("A13", "'#N/A"),
            ("A14", "'abc"),
            ("A15", "45292"),
            ("A16", "'1/1/2024"),
            ("A17", "'2024-01-01"),
            ("A18", "0"),
            ("A19", "'0"),
            ("A20", "=FALSE"),
            ("A21", "'FALSE"),
            ("A22", "0.5"),
            ("A23", "'50%"),
            ("A24", "'1/2"),
            ("A25", "=1/0"),
            ("A26", "'1,000"),
            ("A27", "1000"),
            ("A28", "'"),
            ("A29", "'-10"),
            ("A30", "-10"),
            ("A31", "'(10)"),
            ("A32", "'12:00"),
            ("A33", "'ABC"),
            ("A34", "'<5"),
            ("A35", "'*"),
            ("A36", "'10a"),
            ("A37", "'=10"),
            ("C1", "10"),
            ("C2", "'10"),
            ("C3", "'>9"),
            ("C4", "=TRUE"),
            ("C6", "=\"\""),
            ("C7", "'"),
        ],
        &[],
        &[
            ("=COUNTIF(A1:A37,10)", "7"),
            ("=COUNTIF(A1:A37,\">9\")", "3"),
            ("=COUNTIF(A1:A37,\"<>10\")", "36"),
            ("=COUNTIF(A1:A37,\"10.0\")", "7"),
            ("=COUNTIF(A1:A37,\"$10\")", "7"),
            ("=COUNTIF(A1:A37,\"1000%\")", "7"),
            ("=COUNTIF(A1:A37,\"1/1/2024\")", "3"),
            ("=COUNTIF(A1:A37,\"TRUE\")", "1"),
            ("=COUNTIF(A1:A37,\"#N/A\")", "1"),
            ("=COUNTIF(A1:A37,\"=\")", "1"),
            ("=COUNTIF(A1:A37,\"\")", "3"),
            ("=COUNTIF(A1:A37,\"<>\")", "36"),
            ("=COUNTIF(A1:A37,\"abc\")", "2"),
            ("=COUNTIF(A1:A37,\">=TRUE\")", "1"),
            ("=COUNTIF(A1:A37,\"<1\")", "3"),
            ("=COUNTIF(A1:A37,0)", "2"),
            ("=COUNTIF(A1:A37,C2)", "7"),
            ("=COUNTIF(A1:A37,C3)", "3"),
            ("=COUNTIF(A1:A37,C4)", "1"),
        ],
    );
}

#[test]
fn criteria_keep_spaces_and_order_errors() {
    assert_results_with(
        &[
            ("A3", "'abc "),
            ("A4", "'abc"),
            ("A5", "' abc"),
            ("A6", "=#VALUE!"),
            ("A7", "=#REF!"),
            ("A8", "=#NAME?"),
            ("A9", "=#NUM!"),
            ("A10", "=#NULL!"),
            ("A12", "=TRUE"),
        ],
        &[],
        &[
            ("=COUNTIF(A3,\"abc \")", "1"),
            ("=COUNTIF(A4,\"abc \")", "0"),
            ("=COUNTIF(A5,\" abc\")", "1"),
            ("=COUNTIF(A7,\">#VALUE!\")", "1"),
            ("=COUNTIF(A6,\"<#REF!\")", "1"),
            ("=COUNTIF(A10,\"<#REF!\")", "1"),
            ("=COUNTIF(A12,\" TRUE \")", "0"),
        ],
    );
}

#[test]
fn nearly_equal_numbers_compare_equal() {
    assert_results_with(
        &[("A1", "=0.1+0.2"), ("A2", "0.3")],
        &[],
        &[
            ("=0.1+0.2=0.3", "TRUE"),
            ("=0.1+0.2>0.3", "FALSE"),
            ("=1.1-1=0.1", "TRUE"),
            ("=43.1-43.2+1=0.9", "FALSE"),
            ("=A1=A2", "TRUE"),
            ("=A1<>A2", "FALSE"),
            ("=A1<=A2", "TRUE"),
            ("=A2<A1", "FALSE"),
            ("=COUNTIF(A1,A2)", "1"),
            ("=MATCH(A2,A1:A1,0)", "#N/A"),
            ("=MATCH(0.1+0.2,{0.3},0)", "#N/A"),
            ("=ROWS(UNIQUE(A1:A2))", "2"),
        ],
    );
}

#[test]
fn sorts_put_errors_after_values_and_empty_cells_last() {
    assert_spills_with(
        &[
            ("A12", "-1"),
            ("A14", "0"),
            ("B12", "12"),
            ("B13", "13"),
            ("B14", "14"),
        ],
        &[],
        &[
            ("=SORT({3;#N/A;1})", 1, &["1", "3", "#N/A"]),
            ("=SORT({3;#N/A;1},1,-1)", 1, &["#N/A", "3", "1"]),
            ("=SORT(A12:A14)", 1, &["-1", "0", "0"]),
            ("=SORT(A12:A14,1,-1)", 1, &["0", "-1", "0"]),
            ("=SORTBY(B12:B14,A12:A14)", 1, &["12", "14", "13"]),
            (
                "=SORTBY({1;2;3;4;5;6},{#N/A;#DIV/0!;#VALUE!;#REF!;#NAME?;#NUM!},-1)",
                1,
                &["1", "6", "5", "4", "3", "2"],
            ),
        ],
    );

    assert_spills_with(
        &[
            ("A1", "1"),
            ("A3", "2"),
            ("A4", "=NA()"),
            ("B1", "3"),
            ("B2", "1"),
            ("B3", "3"),
            ("B4", "2"),
            ("C1", "'x"),
            ("C2", "5"),
            ("C3", "9"),
            ("C4", "7"),
            ("E1", "=1/0"),
        ],
        &[],
        &[
            (
                "=SORT(B1:C4,{1;2},{1;-1})",
                2,
                &["1", "5", "2", "7", "3", "x", "3", "9"],
            ),
            ("=SORT(B1:C4,{1,#N/A})", 1, &["#VALUE!"]),
            (
                "=GROUPBY(A1:A4,B1:B4,SUM,,0,-1)",
                2,
                &["#N/A", "2", "2", "3", "1", "3", "0", "1"],
            ),
            ("=VSTACK(0,E1,1)", 1, &["0", "#DIV/0!", "1"]),
            ("=VSTACK(0,1/0,1)", 1, &["#DIV/0!"]),
        ],
    );
}

#[test]
fn lambda_helpers_keep_an_error_in_its_element() {
    assert_spills_with(
        &[("E1", "=1/0")],
        &[],
        &[
            ("=MAP({1,0,2},LAMBDA(x,1/x))", 3, &["1", "#DIV/0!", "0.5"]),
            (
                "=BYROW({1,1;#N/A,0;2,1},LAMBDA(r,SUM(r)))",
                1,
                &["2", "#N/A", "3"],
            ),
            (
                "=MAKEARRAY(2,2,LAMBDA(r,c,1/(r-c)))",
                2,
                &["#DIV/0!", "-1", "1", "#DIV/0!"],
            ),
            (
                "=SCAN(0,{1,0,2},LAMBDA(a,x,1/x))",
                3,
                &["1", "#DIV/0!", "0.5"],
            ),
            (
                "=SCAN(0,{1,0,2},LAMBDA(a,x,a+1/x))",
                3,
                &["1", "#DIV/0!", "#DIV/0!"],
            ),
            (
                "=REDUCE(0,{1,0,2},LAMBDA(a,x,IFERROR(a+1/x,100)))",
                1,
                &["100.5"],
            ),
            ("=MAP(1/0,LAMBDA(x,x))", 1, &["#DIV/0!"]),
            ("=MAP(E1:E2,LAMBDA(x,1))", 1, &["1", "1"]),
            (
                "=MAP({1,2;3,4},{1;2},LAMBDA(x,y,x+y))",
                2,
                &["2", "#N/A", "5", "#N/A"],
            ),
            ("=MAP({1,2,3},5,LAMBDA(x,y,x+y))", 1, &["#VALUE!"]),
            ("=MAP({1,2,3},{1,2},LAMBDA(x,y,9))", 3, &["9", "9", "#N/A"]),
        ],
    );
}
