//! Formula results checked against Excel: the examples Microsoft publishes
//! for each function, the remarks that give its error codes, and closed-form
//! values that pin an approximation. One table per function family, in a
//! child module per area; each case is evaluated in its own cell. Rows that
//! only restate the conformance corpus
//! (`scripts/conformance/formula-evidence.ts`) are left to it.

use crate::store::CellStore;
use crate::tests::support::{
    assert_formulas, assert_results_on, formula_mismatches, shown, write_cells,
};

mod array_size_tests;
mod array_tests;
mod database_tests;
mod empty_argument_tests;
mod engineering_tests;
mod everyday_tests;
mod finance_tests;
mod lifting_tests;
mod math_tests;
mod near_zero_tests;
mod reference_list_tests;
mod row_column_tests;
mod statistics_tests;
mod text_date_tests;
mod workbook_cases;

/// The distribution examples, which `distributions.rs` checks cover every
/// function of the family.
pub(super) use statistics_tests::DISTRIBUTION_EXAMPLES;

/// `Data!A1:A3` = 1, 2, 3; `B1:B3` = 10, 20, 30; `C1:C3` = 4, 5, 6;
/// `D1:D2` = 5 and "x"; `E3` = `=D1*2`. Every other cell is blank.
const DATA: &[&[&str]] = &[
    &["1", "10", "4", "5"],
    &["2", "20", "5", "x"],
    &["3", "30", "6", "", "=D1*2"],
];

/// A workbook whose sheet `Data` holds [`DATA`], with an empty sheet
/// `Report` of `report_cols` × `report_rows` cells for the cases. Returns
/// the store and the report sheet.
fn data_workbook(report_cols: usize, report_rows: usize) -> (CellStore, u32) {
    const DATA_COLS: usize = 6;
    const DATA_ROWS: usize = 12;
    let mut store = CellStore::new();
    let report = store.add_sheet(report_cols, report_rows);
    let data = store.add_sheet(DATA_COLS, DATA_ROWS);
    store.set_sheet_name(report, "report", "Report");
    store.set_sheet_name(data, "data", "Data");
    write_cells(&mut store, data, DATA);
    (store, report)
}

/// Evaluates the cases in sheet `Report` of a workbook whose sheet `Data`
/// holds [`DATA`].
fn assert_results(cases: &[(&str, &str)]) {
    assert_results_table(&[("", cases)]);
}

type ResultsRow<'a> = (&'a str, &'a [(&'a str, &'a str)]);

/// [`assert_results`] for each named row; reports every row's mismatches at once.
fn assert_results_table(rows: &[ResultsRow<'_>]) {
    let mismatches: Vec<String> = rows
        .iter()
        .flat_map(|&(name, cases)| {
            let (mut store, report) = data_workbook(2, cases.len());
            formula_mismatches(&mut store, report, 0, cases)
                .into_iter()
                .map(move |mismatch| format!("{name}: {mismatch}"))
        })
        .collect();
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

/// A formula, the width of the array it spills, and the cells it shows,
/// row by row.
type SpillCase<'a> = (&'a str, usize, &'a [&'a str]);

/// Evaluates each formula alone at `Report!A1` of its own workbook and
/// compares the array it spills, read row by row, with the expected cells.
/// Reports all mismatches at once.
fn assert_spills(cases: &[SpillCase<'_>]) {
    const REPORT_SIZE: usize = 8;
    let mismatches: Vec<String> = cases
        .iter()
        .filter_map(|&(formula, columns, expected)| {
            let (mut store, report) = data_workbook(REPORT_SIZE, REPORT_SIZE);
            store.set_formula(report, 0, 0, formula, 0);
            store.commit_sources();
            let actual: Vec<String> = (0..expected.len())
                .map(|index| shown(&store, report, index.div_euclid(columns), index % columns))
                .collect();
            (actual != expected)
                .then(|| format!("{formula}: expected {expected:?}, got {actual:?}"))
        })
        .collect();
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

/// Excel's specifications and limits give 255 arguments per function: a
/// call with 255 is evaluated. The parser refuses a 256-argument call, as
/// Excel does when the formula is entered, so the cell shows `#VALUE!`.
#[test]
fn functions_take_at_most_255_arguments() {
    let call = |name: &str, count: usize, argument: &str| {
        format!("{name}({})", vec![argument; count].join(","))
    };
    let cases = [
        vec![
            (format!("={}", call("SUM", 255, "1")), "255"),
            (format!("={}", call("SUM", 256, "1")), "#VALUE!"),
            (format!("=NPV(0,{})", vec!["1"; 254].join(",")), "254"),
            (format!("={}", call("AVERAGEA", 255, "1")), "1"),
        ],
        vec![
            (format!("={}", call("IMSUM", 255, "\"1+i\"")), "255+255i"),
            (format!("={}", call("IMSUM", 256, "\"1+i\"")), "#VALUE!"),
            (format!("=ROWS({})", call("VSTACK", 255, "1")), "255"),
            (format!("=ROWS({})", call("VSTACK", 256, "1")), "#VALUE!"),
        ],
    ]
    .concat();
    let (mut store, report) = data_workbook(2, cases.len());
    assert_formulas(&mut store, report, 0, &cases);
}

#[test]
fn lambda_arguments_can_be_errors_that_the_body_handles() {
    assert_results(&[
        ("=LAMBDA(x,IFERROR(x,0))(1/0)", "0"),
        ("=LAMBDA(x,ISERROR(x))(NA())", "TRUE"),
        ("=LAMBDA(x,x+1)(1/0)", "#DIV/0!"),
    ]);
}

const RESULTS: &[ResultsRow<'static>] = &[
    // PV, FV, PMT, NPV, IRR, RATE, IPMT and PPMT, at zero and near-zero rates and payments
    // at the beginning of a period, and roots that do not converge.
    (
        "financial_functions",
        &[
            ("=PV(0.1,5,100)", "~-379.07867694"),
            ("=FV(0.1,5,100)", "~-610.51000000"),
            ("=PMT(0.1,5,1000)", "~-263.797480795"),
            ("=NPV(0.1,100,200)", "~256.198347107"),
            (
                "=IRR({-70000,12000,15000,18000,21000,26000})",
                "~0.0866309480",
            ),
            ("=RATE(10,-150,1000)", "~0.0814416565"),
            ("=IPMT(0.1,1,10,1000)", "~-100.00000000"),
            ("=PPMT(0.1,1,10,1000)", "~-62.745394883"),
            ("=IPMT(0.1,1.5,10,1000)", "~-96.937469548"),
            ("=PPMT(0.1,1.5,10,1000)", "~-65.807925335"),
            ("=PV(0,10,100,500)", "~-1500.0000000"),
            ("=FV(0,10,100,500)", "~-1500.0000000"),
            ("=PMT(1E-14,360,250000)", "~-694.44444444"),
            ("=IPMT(0.1,1,10,1000,0,7)", "~0.0000000000"),
            ("=NPV(-1,100)", "#DIV/0!"),
            ("=PMT(0,0,1000)", "#NUM!"),
            ("=PMT(0.05,0,1000)", "#NUM!"),
            ("=IRR({-100,50,-10})", "#NUM!"),
            ("=RATE(10,100,1000)", "#NUM!"),
            ("=IRR({-100,110},-1)", "#VALUE!"),
            ("=RATE(10,-100,1000,0,0,-1)", "#VALUE!"),
        ],
    ),
    // The vector example of the LOOKUP page on Microsoft Support, the array form in both
    // orientations, and TRIMRANGE on a column with blank rows. The array functions read
    // one cell or one value as a 1 × 1 array.
    (
        "lookup_and_array_functions_follow_the_microsoft_rules",
        &[
            (
                "=LOOKUP(4.19,{4.14;4.19;5.17;5.77;6.39},{\"red\";\"orange\";\"yellow\";\"green\";\"blue\"})",
                "orange",
            ),
            (
                "=LOOKUP(5.75,{4.14;4.19;5.17;5.77;6.39},{\"red\";\"orange\";\"yellow\";\"green\";\"blue\"})",
                "yellow",
            ),
            (
                "=LOOKUP(7.66,{4.14;4.19;5.17;5.77;6.39},{\"red\";\"orange\";\"yellow\";\"green\";\"blue\"})",
                "blue",
            ),
            (
                "=LOOKUP(0,{4.14;4.19;5.17;5.77;6.39},{\"red\";\"orange\";\"yellow\";\"green\";\"blue\"})",
                "#N/A",
            ),
            ("=LOOKUP(2.5,Data!A1:A3,Data!B1:B3)", "20"),
            ("=LOOKUP(3,Data!A1:A3)", "3"),
            ("=LOOKUP(2,Data!A1:B3)", "20"),
            ("=LOOKUP(15,{10,20,30;1,2,3})", "1"),
            ("=ROWS(TRIMRANGE(Data!A1:A10))", "3"),
            ("=ROWS(TRIMRANGE(Data!A1:A10,1))", "10"),
            ("=SUM(TRIMRANGE(Data!A1:B10))", "66"),
            ("=TRIMRANGE(Data!F1:F3)", "#REF!"),
            ("=TRIMRANGE(Data!A1:A3,4)", "#VALUE!"),
            ("=TRIMRANGE(Data!A2)", "2"),
            ("=TRIMRANGE(Data!F1)", "#REF!"),
            ("=TRANSPOSE(Data!D2)", "x"),
            ("=SORT(5)", "5"),
            ("=UNIQUE(Data!A2)", "2"),
            ("=TAKE(Data!A2,1)", "2"),
            ("=CHOOSECOLS(Data!D2,1)", "x"),
            ("=CHOOSEROWS(7,1)", "7"),
            ("=TRANSPOSE(1/0)", "#DIV/0!"),
            // The approximate search of MATCH, VLOOKUP and LOOKUP compares the key
            // with values of its own type only and skips errors, so the text "2"
            // finds no number, and `LOOKUP(2,1/(…),…)` finds the last 1. Among
            // equal values it answers the last one.
            ("=LOOKUP(\"2\",{-100;60;60},{1;2;3})", "#N/A"),
            ("=LOOKUP(2,1/({1;0;1}=1),{\"a\";\"b\";\"c\"})", "c"),
            ("=LOOKUP(9.99E+307,{1;\"x\";5;\"y\"})", "5"),
            ("=MATCH(\"b\",{1,\"a\",2,\"c\"},1)", "2"),
            ("=VLOOKUP(\"z\",{1,\"one\";2,\"two\"},2)", "#N/A"),
            ("=MATCH(1,{1,1,1},1)", "3"),
            // Exact MATCH, VLOOKUP and HLOOKUP read text with `*`, `?` or `~` as
            // a pattern against text only, without case; `~` makes any character
            // literal and a final `~` is dropped.
            ("=MATCH(\"c*\",{\"ab\",\"cd\"},0)", "2"),
            ("=MATCH(\"1*\",{12,\"12\"},0)", "2"),
            ("=MATCH(\"*\",{\"\",1},0)", "1"),
            ("=MATCH(\"ab*\",{\"AB\",\"ab\"},0)", "1"),
            ("=MATCH(\"??\",{\"😀\"},0)", "1"),
            ("=MATCH(\"~a\",{\"~a\",\"a\"},0)", "2"),
            ("=MATCH(\"*~\",{\"x~\"},0)", "1"),
            ("=MATCH(\"x~\",{\"x\"},0)", "1"),
            ("=MATCH(\"~\",{\"~\"},0)", "#N/A"),
            ("=MATCH(\"~*\",{\"*\",\"a\"},0)", "1"),
            ("=MATCH(\"~?\",{\"a\",\"?\"},0)", "2"),
            ("=VLOOKUP(\"*\",{\"x\";\"ab\"},1,FALSE)", "x"),
            ("=HLOOKUP(\"c*\",{\"ab\",\"cd\";1,2},2,FALSE)", "2"),
        ],
    ),
    // RANDBETWEEN rounds its bounds inward and refuses an empty interval.
    (
        "random_bounds",
        &[
            ("=RANDBETWEEN(2.2,2.8)", "#NUM!"),
            ("=RANDBETWEEN(-2.5,-2.5)", "#NUM!"),
            ("=RANDBETWEEN(7,7)", "7"),
            ("=OR(RANDBETWEEN(1.2,3.8)={2,3})", "TRUE"),
        ],
    ),
    (
        "whole_columns_and_rows_read_the_used_part_of_the_sheet",
        &[
            ("=SUM(Data!C:C)", "15"),
            ("=SUM(Data!$C:$C)", "15"),
            ("=SUM(Data!A:B)", "66"),
            ("=SUM(Data!1:1)", "20"),
            ("=SUM(Data!$1:$2)", "47"),
            ("=COUNT(Data!A:A)", "3"),
            ("=SUMIF(Data!A:A,\">1\",Data!B:B)", "50"),
            ("=ROWS(Data!A:A)", "1048576"),
            ("=COLUMNS(Data!1:1)", "16384"),
            ("=SUM(2.5e+2,1E1)", "260"),
        ],
    ),
    (
        "numbers_convert_to_text_with_fifteen_significant_digits",
        &[
            ("=(0.1+0.2)&\"\"", "0.3"),
            ("=1/3&\"\"", "0.333333333333333"),
            ("=2/3&\"\"", "0.666666666666667"),
            ("=LEN(0.1+0.2)", "3"),
            ("=CONCAT(0.1+0.2,\"!\")", "0.3!"),
            ("=-1.5&\"\"", "-1.5"),
            ("=123456789012345&\"\"", "123456789012345"),
            ("=1E+15&\"\"", "1000000000000000"),
            ("=100000000000000000000&\"\"", "1E+20"),
            ("=0.000001&\"\"", "0.000001"),
            ("=0.00000000015&\"\"", "0.00000000015"),
        ],
    ),
    (
        "rounding_uses_the_decimal_value_that_excel_shows",
        &[
            ("=ROUND(1.005,2)", "1.01"),
            ("=ROUND(2.675,2)", "2.68"),
            ("=ROUND(-1.005,2)", "-1.01"),
            ("=ROUND(0.285,2)", "0.29"),
            ("=ROUND(1234.5,-2)", "1200"),
            ("=ROUND(2.5,0)", "3"),
            ("=ROUNDUP(1.001,2)", "1.01"),
            ("=ROUNDDOWN(1.009,2)", "1"),
            ("=ROUNDUP(-1.001,2)", "-1.01"),
        ],
    ),
    (
        "text_applies_the_number_format_codes",
        &[
            ("=TEXT(0.5,\"0%\")", "50%"),
            ("=TEXT(0.125,\"0.0%\")", "12.5%"),
            ("=TEXT(2.5,\"0\")", "3"),
            ("=TEXT(1234.5,\"#,##0.00\")", "1,234.50"),
            ("=TEXT(-1234.5,\"#,##0\")", "-1,235"),
            ("=TEXT(1234567,\"#,##0\")", "1,234,567"),
            ("=TEXT(3,\"000\")", "003"),
            ("=TEXT(0.25,\"0.0#\")", "0.25"),
            ("=TEXT(0.2,\"0.0#\")", "0.2"),
            ("=TEXT(12345,\"0.00E+00\")", "1.23E+04"),
            ("=TEXT(5,\"$0.00\")", "$5.00"),
            ("=TEXT(-5,\"0;(0)\")", "(5)"),
            ("=TEXT(0,\"0;-0;\"\"zero\"\"\")", "zero"),
            ("=TEXT(1234,\"0,\")", "1"),
            ("=TEXT(7,\"0 \"\"units\"\"\")", "7 units"),
            ("=TEXT(1234.5,\"General\")", "1234.5"),
            ("=TEXT(45000,\"yyyy-mm-dd\")", "2023-03-15"),
            ("=TEXT(40944,\"m/dd/yyyy\")", "2/05/2012"),
            ("=TEXT(40944,\"yyyy\")", "2012"),
            ("=TEXT(40944,\"yy\")", "12"),
            ("=TEXT(40944,\"d mmm yyyy\")", "5 Feb 2012"),
            ("=TEXT(40944,\"mmmm\")", "February"),
            ("=TEXT(40944,\"mmmmm\")", "F"),
            ("=TEXT(40944,\"DDDD\")", "Sunday"),
            ("=TEXT(40944,\"ddd, dd\")", "Sun, 05"),
            ("=TEXT(0.5,\"h:mm AM/PM\")", "12:00 PM"),
            ("=TEXT(0.75,\"h:mm:ss A/P\")", "6:00:00 P"),
            // Verified in Excel 16.0.20625: AM/PM shows in capitals however it is
            // written, while A/P keeps each letter's case.
            ("=TEXT(0.75,\"h:mm am/pm\")", "6:00 PM"),
            ("=TEXT(0.25,\"h:mm Am/Pm\")", "6:00 AM"),
            ("=TEXT(0.75,\"h am/pm mm\")", "6 PM 00"),
            ("=TEXT(0.25,\"h:mm a/P\")", "6:00 a"),
            ("=TEXT(0.75,\"h:mm a/P\")", "6:00 P"),
            ("=TEXT(TIME(13,5,9),\"h:m:s\")", "13:5:9"),
            (
                "=TEXT(TIME(1,2,3)+0.5/86400,\"hh:mm:ss.00\")",
                "01:02:03.50",
            ),
            ("=TEXT(1.25,\"[h]:mm\")", "30:00"),
            ("=TEXT(40944.5,\"yyyy-mm-dd hh:mm\")", "2012-02-05 12:00"),
        ],
    ),
    (
        "index_arguments_truncate_fractions",
        &[
            ("=CHOOSE(1.5,\"a\",\"b\")", "a"),
            ("=CHOOSE(2.9,\"a\",\"b\")", "b"),
            ("=CHOOSE(0.5,\"a\",\"b\")", "#VALUE!"),
            ("=INDEX(Data!A1:A3,2.9)", "2"),
            ("=INDEX(Data!A1:B3,2.5,1.5)", "2"),
            ("=ADDRESS(2.5,1)", "$A$2"),
        ],
    ),
    (
        "address_quotes_only_the_sheet_names_that_need_it",
        &[
            ("=ADDRESS(1,1,,,\"Sheet2\")", "Sheet2!$A$1"),
            ("=ADDRESS(1,1,1,FALSE,\"Sheet2\")", "Sheet2!R1C1"),
            ("=ADDRESS(1,1,,,\"My Sheet\")", "'My Sheet'!$A$1"),
            ("=ADDRESS(1,1,,,\"A1\")", "'A1'!$A$1"),
            ("=ADDRESS(1,1,,,\"R1C1\")", "'R1C1'!$A$1"),
            ("=ADDRESS(1,1,,,\"é\")", "é!$A$1"),
            ("=ADDRESS(1,1,,,\"TRUE\")", "'TRUE'!$A$1"),
            ("=ADDRESS(1,1,,,\"XFE1\")", "XFE1!$A$1"),
            ("=ADDRESS(1,1,,,\"[Book]Sheet\")", "[Book]Sheet!$A$1"),
            ("=ADDRESS(1,1,,,\"2024\")", "'2024'!$A$1"),
            ("=ADDRESS(1,1,,,\"Rate\")", "Rate!$A$1"),
            ("=ADDRESS(1,1,,,\"R2D2\")", "'R2D2'!$A$1"),
            ("=ADDRESS(1,1,,,\"C16385x\")", "C16385x!$A$1"),
            ("=ADDRESS(1,1,,,\"R1.5\")", "R1.5!$A$1"),
        ],
    ),
    (
        "index_zero_selects_a_whole_row_or_column",
        &[
            ("=SUM(INDEX(Data!A1:B3,0,1))", "6"),
            ("=SUM(INDEX(Data!A1:B3,1,0))", "11"),
            ("=SUM(INDEX(Data!A1:B3,0,0))", "66"),
            ("=INDEX(Data!A1:B1,0,2)", "10"),
        ],
    ),
    // Microsoft Support, "IF function": a false test with no `value_if_false` (no comma
    // after `value_if_true`) returns FALSE; an empty argument after the comma returns 0,
    // and so does an empty `value_if_true`. "IFS function": no TRUE condition returns
    // #N/A.
    (
        "if_and_ifs_follow_the_microsoft_rules_for_missing_branches",
        &[
            ("=IF(FALSE,1)", "FALSE"),
            ("=IF(1>2,\"yes\")", "FALSE"),
            ("=IF(Data!A1>2,\"big\")", "FALSE"),
            ("=IF(TRUE,1)", "1"),
            ("=IF(FALSE,1,)", "0"),
            ("=IF(TRUE,)", "0"),
            ("=IF(TRUE,,1)", "0"),
            ("=IFS(FALSE,1)", "#N/A"),
            ("=IFS(1>2,1,Data!A1>5,2)", "#N/A"),
        ],
    ),
    (
        "argument_errors_are_returned_unchanged",
        &[
            ("=ADDRESS(1,1,NA())", "#N/A"),
            ("=ADDRESS(1,1,1/0)", "#DIV/0!"),
            ("=MATCH(1,Data!A1:A3,NA())", "#N/A"),
            ("=XMATCH(1,Data!A1:A3,NA())", "#N/A"),
            ("=XMATCH(1,Data!A1:A3,0,NA())", "#N/A"),
            ("=XLOOKUP(1,Data!A1:A3,Data!B1:B3,,NA())", "#N/A"),
            ("=ADDRESS(1,1,5)", "#VALUE!"),
        ],
    ),
    (
        "not_equal_criteria_match_values_of_another_type",
        &[
            ("=COUNTIF(Data!D1:D3,\"<>\")", "2"),
            ("=COUNTIF(Data!D1:D3,\"<>5\")", "2"),
            ("=COUNTIF(Data!D1:D3,\"<>x\")", "2"),
            ("=COUNTIFS(Data!D1:D3,\"<>\")", "2"),
            ("=COUNTIF(Data!D1:D3,\"=\")", "1"),
        ],
    ),
    (
        "sum_if_ranges_take_their_extent_from_the_criteria_range",
        &[
            ("=SUMIF(Data!A1:A3,\">1\",Data!B1)", "50"),
            ("=SUMIF(Data!A1:A3,\">1\",Data!B1:B2)", "50"),
            ("=AVERAGEIF(Data!A1:A3,\">1\",Data!B1)", "25"),
        ],
    ),
    (
        "date_parts_follow_the_excel_serial_domain",
        &[
            ("=YEAR(0)", "1900"),
            ("=MONTH(0)", "1"),
            ("=DAY(0)", "0"),
            ("=YEAR(Data!F1)", "1900"),
            ("=DAY(0.75)", "0"),
            ("=DATE(1900,1,0)", "0"),
            ("=DATE(1900,1,-1)", "#NUM!"),
            ("=YEAR(-1)", "#NUM!"),
            ("=DAY(-0.5)", "#NUM!"),
            ("=TEXT(0,\"yyyy-mm-dd\")", "1900-01-00"),
        ],
    ),
    (
        "floor_and_ceiling_follow_the_significance_rules",
        &[
            ("=FLOOR(0.3,0.1)", "0.3"),
            ("=CEILING(0.3,0.1)", "0.3"),
            ("=CEILING(0.234,0.01)", "0.24"),
            ("=FLOOR(2.5,-2)", "#NUM!"),
            ("=CEILING(2.5,-2)", "#NUM!"),
            ("=FLOOR(-2.5,-2)", "-2"),
            ("=CEILING(-2.5,-2)", "-4"),
            ("=FLOOR(-2.5,2)", "-4"),
            ("=CEILING(-2.5,2)", "-2"),
            ("=FLOOR(3.7,2)", "2"),
            ("=CEILING(2.5,1)", "3"),
            ("=FLOOR(5,0)", "#DIV/0!"),
            ("=CEILING(5,0)", "0"),
            ("=FLOOR(2.5)", "#VALUE!"),
            ("=CEILING(2.5)", "#VALUE!"),
        ],
    ),
    (
        "text_functions_follow_excel_edge_rules",
        &[
            ("=REPLACE(\"abc\",5,1,\"X\")", "abcX"),
            ("=REPLACE(\"abc\",4,0,\"X\")", "abcX"),
            ("=REPLACE(\"abc\",2,1,\"X\")", "aXc"),
            ("=TRIM(\"  a   b  \")", "a b"),
            ("=LEN(TRIM(\"a\"&CHAR(10)&\"b\"))", "3"),
            ("=CODE(MID(TRIM(\"a\"&CHAR(10)&\"b\"),2,1))", "10"),
            ("=LEN(TRIM(\"a\"&CHAR(9)&\"  b\"))", "4"),
        ],
    ),
];

#[test]
fn formula_results_match_excel() {
    assert_results_table(RESULTS);
}

/// AVERAGEA to VARPA count text as 0 and logical values in ranges; their
/// examples, order statistics and conditional extremes. LARGE, SMALL,
/// PERCENTILE.INC and QUARTILE.INC skip the number text in `H1`, as in any
/// range, so their array is empty.
#[test]
fn statistics_functions() {
    assert_results_on(
        &[
            &["10", "1345", "0", "=FALSE()", "5", "-4", "west", "'2"],
            &["7", "1301", "0.2", "0.2", "3", "8", "east"],
            &["9", "1368", "0.5", "0.5", "1", "3", "west"],
            &["2", "1322", "0.4", "0.4", "", "", ""],
            &["Not available", "1310", "=TRUE()", "0.8"],
            &["", "1370"],
            &["", "1318"],
            &["", "1350"],
            &["", "1303"],
            &["", "1299"],
        ],
        &[
            ("=AVERAGEA(A1:A5)", "~5.600000000000"),
            // The page shows 5.6 for AVERAGEA(A2:A5,A7) with A7 empty, but
            // its remarks say empty cells are skipped, which gives 28 / 4.
            ("=AVERAGEA(A1:A4,A7)", "~7.000000000000"),
            ("=MAXA(C1:C5)", "1"),
            ("=MINA(D1:D5)", "0"),
            ("=STDEVA(B1:B10)", "27.46391572±5E-9"),
            ("=STDEVPA(B1:B10)", "26.05456±5E-6"),
            ("=VARA(B1:B10)", "754.26667±5E-6"),
            ("=VARPA(B1:B10)", "678.84±5E-3"),
            // An array counts no logical value, and only AVERAGEA counts its
            // text. An empty cell's value isn't counted in it, except by
            // COUNTA, but is 0 where IF picks it for an array.
            ("=AVERAGEA(3,4,4,5,{\"2\",TRUE,3})", "~3.166666666667"),
            ("=MINA(3,4,4,5,{\"2\",TRUE,3})", "3"),
            ("=MINA(5,+E5:E6)", "5"),
            ("=COUNTA(+E5:E6)", "2"),
            ("=MIN(5,IF({TRUE},E5))", "0"),
            ("=MINA(5,7,IF({TRUE},G1))", "5"),
            // A returned reference is read as its cells, and so is a range of
            // one cell.
            ("=MINA(5,7,IF(TRUE,G1:G2))", "0"),
            ("=MINA(5,7,IF(D1:D1=FALSE,G1))", "0"),
            ("=MINA(5,7,CHOOSE(2,A1,E5:E6))", "5"),
            ("=LAMBDA(a,AVERAGEA(5,a))(E5)", "5"),
            ("=COUNT(E1:E1=5)", "1"),
            // A value is read as typed, also where a range could be returned.
            ("=SUM(5,IF(1,\"2\",A1:A3))", "7"),
            ("=MEDIAN(5,IF(1,\"2\",A1:A3))", "3.5"),
            ("=PRODUCT(5,IF(1,+E5))", "0"),
            ("=MAXA(2,\"\")", "#VALUE!"),
            ("=MAXA(IFERROR(TRUE,E5:E6))", "1"),
            ("=MAXA(+SWITCH(1,1,TRUE,E5:E6))", "1"),
            ("=LAMBDA(a,MAXA(a))(IFERROR(TRUE,E5:E6))", "1"),
            ("=MIN(5,IFERROR(CHOOSE(3,E5:E6,1),+E5:E6))", "5"),
            // One value has one row, but an empty value has none.
            ("=ROWS(5)", "1"),
            ("=ROWS(+E5)", "#VALUE!"),
            ("=ROWS(IF(TRUE,E5))", "1"),
            ("=MEDIAN({5,1,3,3})", "3"),
            ("=MODE.SNGL({5,1,3,3})", "3"),
            ("=LARGE({5,1,3,3},2)", "3"),
            ("=LARGE({5,1,3,3},0)", "#NUM!"),
            ("=SMALL({5,1,3,3},9223372036854775807)", "#NUM!"),
            ("=PERCENTILE.INC({5,1,3,3},0.25)", "2.5"),
            ("=QUARTILE.INC({5,1,3,3},3)", "3.5"),
            // Text in a reference is ignored, which leaves no numbers.
            ("=MEDIAN(H1)", "#NUM!"),
            ("=LARGE(H1,1)", "#NUM!"),
            ("=SMALL(H1,1)", "#NUM!"),
            ("=PERCENTILE.INC(H1,0.5)", "#NUM!"),
            ("=QUARTILE.INC(H1,1)", "#NUM!"),
            ("=RANK.EQ(3,E1:E3,1)", "2"),
            ("=RANK.EQ(4,E1:E3)", "#N/A"),
            ("=RANK.EQ(4,E1:E3,1)", "#N/A"),
            ("=LARGE(H1,1)", "#NUM!"),
            ("=SMALL(H1,1)", "#NUM!"),
            ("=PERCENTILE.INC(H1,0.5)", "#NUM!"),
            ("=QUARTILE.INC(H1,2)", "#NUM!"),
            ("=MAXIFS(F1:F3,G1:G3,\"w*\")", "3"),
            ("=MINIFS(F1:F3,G1:G3,\"w*\")", "-4"),
            ("=MAXIFS(F1,F1:F2,1)", "#VALUE!"),
            ("=MAXIFS(E1:F2,A1:D1,\"x\")", "#VALUE!"),
        ],
    );
    assert_results(&[
        ("=AVERAGEA(Data!D1:D3)", "2.5"),
        ("=MAXA(Data!D2,-1)", "0"),
        ("=VARPA(Data!A1:A3,TRUE)", "0.6875"),
        ("=ROUND(STDEVA(\"2\",4),6)", "1.414214"),
    ]);
}

/// SUBTOTAL applies each function's own error and coercion rules to the
/// cells it reads.
#[test]
fn subtotal_function_rules() {
    assert_results_on(
        &[
            &["2", "2", "1E308", "1", "1"],
            &["4", "4", "1E308", "2", "=1/0"],
            &["'6", "4"],
            &["=TRUE()", "4"],
            &["", "5"],
            &["", "5"],
            &["", "7"],
            &["", "9"],
        ],
        &[
            ("=SUBTOTAL(2,A1:A5)", "2"),
            ("=SUBTOTAL(3,A1:A5)", "4"),
            ("=SUBTOTAL(9,E1:E2)", "#DIV/0!"),
            ("=SUBTOTAL(11,B1:B8)", "4"),
            ("=SUBTOTAL(1,C1:C2)", "#NUM!"),
            ("=SUBTOTAL(12,D1)", "#VALUE!"),
            ("=SUBTOTAL(109,D1:D2)", "3"),
            ("=SUBTOTAL(112,D1)", "#VALUE!"),
        ],
    );
}
/// The AGGREGATE example (errors in A1 and A4), each function number
/// against its named function, and options for errors and nested
/// subtotals.
#[test]
fn aggregate_function() {
    assert_results_on(
        &[
            &["=1/0", "82", "10"],
            &["72", "65", "20"],
            &["30", "95", "=SUBTOTAL(9,C1:C2)*2"],
            &["=SQRT(-1)", "63", "=AGGREGATE(9,4,C1:C2)"],
            &["31", "53", "=1/0"],
            &["96", "71"],
            &["32", "55"],
            &["81", "83"],
            &["33", "100"],
            &["53", "91"],
            &["34", "89"],
        ],
        &[
            ("=AGGREGATE(4,6,A1:A11)", "96"),
            ("=AGGREGATE(14,6,A1:A11,3)", "72"),
            ("=AGGREGATE(15,6,A1:A11)", "#VALUE!"),
            ("=AGGREGATE(12,6,A1:A11,B1:B11)", "68"),
            ("=MAX(A1:A2)", "#DIV/0!"),
            ("=AGGREGATE(1,6,B1:B11)=AVERAGE(B1:B11)", "TRUE"),
            ("=AGGREGATE(2,6,B1:B11)=COUNT(B1:B11)", "TRUE"),
            ("=AGGREGATE(3,6,B1:B11)=COUNTA(B1:B11)", "TRUE"),
            ("=AGGREGATE(4,6,B1:B11)=MAX(B1:B11)", "TRUE"),
            ("=AGGREGATE(5,6,B1:B11)=MIN(B1:B11)", "TRUE"),
            ("=AGGREGATE(6,6,B1:B11)=PRODUCT(B1:B11)", "TRUE"),
            ("=AGGREGATE(7,6,B1:B11)=STDEV.S(B1:B11)", "TRUE"),
            ("=AGGREGATE(8,6,B1:B11)=STDEV.P(B1:B11)", "TRUE"),
            ("=AGGREGATE(9,6,B1:B11)=SUM(B1:B11)", "TRUE"),
            ("=AGGREGATE(10,6,B1:B11)=VAR.S(B1:B11)", "TRUE"),
            ("=AGGREGATE(11,6,B1:B11)=VAR.P(B1:B11)", "TRUE"),
            ("=AGGREGATE(12,6,B1:B11)=MEDIAN(B1:B11)", "TRUE"),
            ("=AGGREGATE(13,6,B1:B11)", "#N/A"),
            ("=AGGREGATE(14,6,B1:B11,2)=LARGE(B1:B11,2)", "TRUE"),
            ("=AGGREGATE(15,6,B1:B11,3)=SMALL(B1:B11,3)", "TRUE"),
            (
                "=AGGREGATE(16,6,B1:B11,0.3)=PERCENTILE.INC(B1:B11,0.3)",
                "TRUE",
            ),
            ("=AGGREGATE(17,6,B1:B11,1)=QUARTILE.INC(B1:B11,1)", "TRUE"),
            (
                "=AGGREGATE(18,6,B1:B11,0.7)=PERCENTILE.EXC(B1:B11,0.7)",
                "TRUE",
            ),
            ("=AGGREGATE(19,6,B1:B11,3)=QUARTILE.EXC(B1:B11,3)", "TRUE"),
            ("=AGGREGATE(9,2,C1:C5)", "30"),
            ("=AGGREGATE(9,,C1:C4)", "30"),
            ("=AGGREGATE(9,6,C1:C5)", "120"),
            ("=AGGREGATE(9,4,C1:C5)", "#DIV/0!"),
            ("=AGGREGATE(3,2,C1:C5)", "2"),
            ("=AGGREGATE(9,6,C1:C2,C5)", "30"),
            ("=AGGREGATE(20,6,C1:C2)", "#VALUE!"),
            ("=AGGREGATE(9,8,C1:C2)", "#VALUE!"),
            ("=AGGREGATE(9,6,5)", "#VALUE!"),
            ("=AGGREGATE(9,6)", "#VALUE!"),
            // Verified in Excel 16.0.20625: the reference form (1 to 13)
            // refuses an array or a computed value; the array form takes it.
            ("=AGGREGATE(9,0,{1,2})", "#VALUE!"),
            ("=AGGREGATE(13,6,{1,2})", "#VALUE!"),
            ("=AGGREGATE(4,6,C1:C2*1)", "#VALUE!"),
            ("=AGGREGATE(14,6,B1:B2*1,1)", "82"),
            ("=AGGREGATE(9,0,OFFSET(B1,0,0,2))", "147"),
        ],
    );
}

/// Sales by product and year, as in the GROUPBY and PIVOTBY examples.
const SALES: &[&[&str]] = &[
    &["Pear", "2024", "10", "1"],
    &["Apple", "2023", "20", "1"],
    &["pear", "2023", "30", "0"],
    &["Apple", "2024", "40", "0"],
];

/// GROUPBY and PIVOTBY: subtotals, sort orders, filters, headers, several
/// value columns, relative totals with PERCENTOF or a two-parameter LAMBDA,
/// and their errors.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn group_and_pivot_functions() {
    assert_results_on(
        SALES,
        &[
            (
                "=ARRAYTOTEXT(CHOOSECOLS(GROUPBY(A1:B4,C1:C4,SUM,0,2),3),1)",
                "{20;40;60;30;10;40;100}",
            ),
            (
                "=ARRAYTOTEXT(CHOOSECOLS(GROUPBY(A1:B4,C1:C4,SUM,0,-2),3),1)",
                "{100;60;20;40;40;30;10}",
            ),
            (
                "=ARRAYTOTEXT(CHOOSECOLS(GROUPBY(A1:B4,C1:C4,SUM,0,0,HSTACK(-1,-2)),3),1)",
                "{10;30;40;20}",
            ),
            (
                "=ARRAYTOTEXT(CHOOSECOLS(GROUPBY(A1:B4,C1:C4,SUM,0,2,-3),3),1)",
                "{40;20;60;30;10;40;100}",
            ),
            (
                "=ARRAYTOTEXT(CHOOSECOLS(GROUPBY(A1:B4,C1:C4,SUM,0,,-2,,1),3),1)",
                "{10;40;20;30;100}",
            ),
            ("=ISTEXT(INDEX(GROUPBY(A1:A4,C1:D4,SUM,2,0),1,1))", "TRUE"),
            ("=INDEX(GROUPBY(A1:A4,C1:D4,SUM,2,0),2,2)", "60"),
            ("=INDEX(GROUPBY(A1:A4,C1:D4,SUM,2,0),2,3)", "1"),
            ("=PERCENTOF(C1:C2,C1:C4)", "0.3"),
            (
                "=GROUPBY(A1:A4,C1:C4,LAMBDA(subset,subset,SUM(subset)))",
                "#VALUE!",
            ),
            (
                "=PIVOTBY(SEQUENCE(1025),SEQUENCE(1025),SEQUENCE(1025),SUM,0,0,,0)",
                "#NUM!",
            ),
            ("=GROUPBY(A1:A3,C1:C4,SUM)", "#VALUE!"),
            ("=GROUPBY(A1:A4,C1:C4,ABS)", "#VALUE!"),
            ("=GROUPBY(A1:A4,C1:C4,HSTACK(SUM,AVERAGE))", "#VALUE!"),
            ("=PIVOTBY(A1:A4,B1:B4,C1:C4,HSTACK(SUM,AVERAGE))", "#VALUE!"),
            // An array is the error of its group, not of the whole result.
            (
                "=INDEX(GROUPBY(A1:A4,C1:C4,LAMBDA(subset,subset),0,0),1,2)",
                "#VALUE!",
            ),
            ("=GROUPBY(A1:A4,C1:C4,SUM,0,0,,D1:D3)", "#VALUE!"),
            ("=GROUPBY(A1:A4,C1:C4,SUM,0,0,,D3:D6)", "#CALC!"),
            ("=GROUPBY(A1:A4,C1:C4,SUM,4)", "#VALUE!"),
            ("=GROUPBY(A1:A4,C1:C4,SUM,0,2)", "#VALUE!"),
            ("=GROUPBY(A1:B4,C1:C4,SUM,0,2,,,1)", "#VALUE!"),
            ("=GROUPBY(A1:A4,C1:C4,SUM,0,0,3)", "#VALUE!"),
            ("=PIVOTBY(A1:A4,B1:B3,C1:C4,SUM)", "#VALUE!"),
            ("=PIVOTBY(A1:A4,B1:B4,C1:C4,SUM,0,0,,0,,,5)", "#VALUE!"),
            ("=PERCENTOF(C1:C4,D3:D4)", "#DIV/0!"),
        ],
    );
    let shares = [
        (0, "~0.4000000000"),
        (1, "~0.3333333333"),
        (2, "~0.2000000000"),
        (3, "~0.3333333333"),
        (4, "~0.4000000000"),
    ];
    let relative_totals: Vec<(String, &str)> = shares
        .into_iter()
        .flat_map(|(relative, share)| {
            [
                "PERCENTOF",
                "LAMBDA(subset,totalset,SUM(subset)/SUM(totalset))",
            ]
            .map(move |function| {
                let formula = format!(
                    "=INDEX(PIVOTBY(A1:A4,B1:B4,C1:C4,{function},0,0,,0,,,{relative}),2,2)"
                );
                (formula, share)
            })
        })
        .collect();
    assert_results_on(SALES, &relative_totals);
    // A header row of "Product" and "Sales" replaces the first sale.
    let mut headed: Vec<&[&str]> = SALES.to_vec();
    headed[0] = &["Product", "2024", "Sales", "1"];
    assert_results_on(
        &headed,
        &[
            ("=INDEX(GROUPBY(A1:A4,C1:C4,SUM,1,0),1,2)", "60"),
            ("=INDEX(GROUPBY(A1:A4,C1:C4,SUM,1,0),2,2)", "30"),
            ("=INDEX(GROUPBY(A1:A4,C1:C4,SUM,3,0),1,1)", "Product"),
            ("=INDEX(GROUPBY(A1:A4,C1:C4,SUM,3,0),1,2)", "Sales"),
            ("=INDEX(GROUPBY(A1:A4,C1:C4,SUM,3,0),2,2)", "60"),
            ("=INDEX(GROUPBY(A1:A4,C1:C4,SUM,3,0),3,2)", "30"),
        ],
    );
}

/// The byte functions count one byte per character, and ASC and DBCS return
/// their text unchanged, as Excel does when the editing language is not a
/// double-byte one (verified in Excel 16.0.20625); BAHTTEXT shows the
/// example of its Microsoft page.
#[test]
fn byte_width_and_baht_functions() {
    assert_results(&[
        ("=LENB(Data!D2)", "1"),
        ("=LEFTB(Data!A3&\"ab\",2)", "3a"),
        ("=FINDB(\"x\",Data!D2)", "1"),
        ("=DBCS(Data!D2)", "x"),
        ("=ASC(DBCS(Data!D2&Data!A1))", "x1"),
        ("=ASC(\"ガパヴァン\")", "ガパヴァン"),
        ("=DBCS(\"ｶﾞﾊﾟｳﾞｧﾝ\")", "ｶﾞﾊﾟｳﾞｧﾝ"),
        ("=ASC(\"ＡＢＣ１２３\")", "ＡＢＣ１２３"),
        ("=DBCS(\"日本\")", "日本"),
        ("=BAHTTEXT(1234)", "หนึ่งพันสองร้อยสามสิบสี่บาทถ้วน"),
    ]);
}

#[test]
fn offset_sizes() {
    assert_results(&[
        ("=SUM(OFFSET(Data!A3,0,0,-2))", "5"),
        ("=SUM(OFFSET(Data!B3,0,0,-2,-2))", "55"),
        ("=ROW(OFFSET(Data!A3,0,0,-1.9))", "3"),
        ("=ROWS(OFFSET(Data!A3,0,0,-0.5))", "2"),
        ("=OFFSET(Data!A3,0,0,-4)", "#REF!"),
    ]);
}

/// The examples of the IS, SHEET, SHEETS, INFO, FORMULATEXT, ISFORMULA,
/// HYPERLINK and CELL pages.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn information_functions() {
    assert_results(&[
        // Each case sits in Report!A{n}, its row: these read their own cell.
        ("=FORMULATEXT(A1)", "=FORMULATEXT(A1)"),
        ("=ISFORMULA(A2)", "TRUE"),
        ("=CELL(\"address\",A3)", "$A$3"),
        ("=ROW(A4)+COLUMN(A4)", "5"),
        ("=CELL(\"contents\",A5)", "0"),
        ("=FORMULATEXT((A6,A7))", "=FORMULATEXT((A6,A7))"),
        ("=ISFORMULA(OFFSET(A7,1,0))", "TRUE"),
        ("=ROWS(A:A)", "1048576"),
        ("=CELL(\"row\",A1:A20)", "1"),
        ("=ROWS((A10,A11))", "#REF!"),
        (
            "=FORMULATEXT(OFFSET(A11,0,0))",
            "=FORMULATEXT(OFFSET(A11,0,0))",
        ),
        ("=OFFSET(A12,0,0)+1", "0"),
        ("=ISREF(A13)", "TRUE"),
        ("=COLUMNS(A$1:A14)", "1"),
        ("=SUM(A15)+ROW(A15)", "0"),
        ("=CELL(\"type\",A16)", "0"),
        ("=ISFORMULA((A17,A18))", "TRUE"),
        ("=ROW(A18)&FORMULATEXT(A18)", "18=ROW(A18)&FORMULATEXT(A18)"),
        ("=ISEVEN(-1)", "FALSE"),
        ("=ISEVEN(0)", "TRUE"),
        ("=ISEVEN(DATE(2011,12,23))", "TRUE"),
        ("=ISODD(-1)", "TRUE"),
        ("=ISEVEN(TRUE)", "#VALUE!"),
        ("=ISNONTEXT(Data!F1)", "TRUE"),
        // N and T read the top-left cell of a range.
        ("=N(Data!A1:A3)", "1"),
        ("=SUMPRODUCT(N(+Data!A1:A3))", "6"),
        ("=T(Data!D2:D3)", "x"),
        ("=ISNONTEXT(Data!D2)", "FALSE"),
        ("=ISREF(Data!A1:B2)", "TRUE"),
        ("=ISREF(INDIRECT(\"Data!A1\"))", "TRUE"),
        ("=ISREF(\"A1\")", "FALSE"),
        // A call that returns one of its reference arguments is a reference.
        ("=ISREF(INDEX(Data!A1:B2,1,1))", "TRUE"),
        ("=ISREF(INDEX(Data!A1:B2,0,1))", "TRUE"),
        ("=ISREF(XLOOKUP(1,Data!A1:A3,Data!A1:A3))", "TRUE"),
        ("=ISREF(IF(TRUE,Data!A1))", "TRUE"),
        ("=ISREF(CHOOSE(1,Data!A1))", "TRUE"),
        ("=ISREF(SWITCH(1,1,Data!A1))", "TRUE"),
        ("=ISREF(IFS(TRUE,Data!A1))", "TRUE"),
        ("=ISREF(LET(x,Data!A1,x))", "TRUE"),
        ("=ISREF(TAKE(Data!A1:B2,1))", "TRUE"),
        ("=ISREF(DROP(Data!A1:B2,1))", "TRUE"),
        ("=ISREF(SORT(Data!A1:A3))", "FALSE"),
        ("=ISREF(IFERROR(Data!A1,1))", "FALSE"),
        ("=ISREF(VLOOKUP(1,Data!A1:B3,2))", "FALSE"),
        ("=ISREF(Report:Data!A1)", "FALSE"),
        ("=CELL(\"address\",INDEX(A1:B3,2,2))", "$B$2"),
        ("=CELL(\"row\",XLOOKUP(2,Data!A1:A3,Data!B1:B3))", "2"),
        ("=CELL(\"contents\",INDEX(Data!B1:B3,3))", "30"),
        ("=CELL(\"col\",LET(r,Data!C1,r))", "3"),
        ("=CELL(\"address\",IF(TRUE,B2))", "$B$2"),
        ("=CELL(\"address\",CHOOSE(2,A1,B3))", "$B$3"),
        ("=FORMULATEXT(INDEX(Data!E1:E3,3))", "=D1*2"),
        ("=SUM(Data!A1:LET(r,Data!B3,r))", "66"),
        ("=ISREF(Data!A1:LET(r,Data!B3,r))", "TRUE"),
        ("=SHEET(Data!A1)", "2"),
        ("=SHEET(\"data\")", "2"),
        ("=SHEET(\"Missing\")", "#N/A"),
        ("=SHEETS()", "2"),
        ("=SHEETS(Report:Data!B1)", "2"),
        ("=INFO(\"numfile\")", "2"),
        ("=INFO(\"RECALC\")", "Automatic"),
        ("=INFO(\"osversion\")", "#N/A"),
        ("=INFO(\"memavail\")", "#N/A"),
        ("=INFO(\"colour\")", "#VALUE!"),
        ("=FORMULATEXT(Data!E3)", "=D1*2"),
        ("=FORMULATEXT(Data!D1)", "#N/A"),
        ("=FORMULATEXT(Data!F1)", "#N/A"),
        ("=FORMULATEXT(1)", "#VALUE!"),
        ("=FORMULATEXT(1/0)", "#VALUE!"),
        // A range gives one result for each cell.
        ("=INDEX(FORMULATEXT(Data!E3:E4),1)", "=D1*2"),
        ("=ROWS(FORMULATEXT(Data!E3:E4))", "2"),
        ("=ISFORMULA(\"A1\")", "#VALUE!"),
        ("=ISFORMULA(Data!E3)", "TRUE"),
        ("=ISFORMULA(Data!D1)", "FALSE"),
        ("=ISFORMULA(Data!F1)", "FALSE"),
        ("=INDEX(ISFORMULA(Data!E3:E4),1)", "TRUE"),
        ("=COLUMNS(ISFORMULA(Data!E3:F3))", "2"),
        // `A1#` of a formula that spills nothing is its cell; of a value,
        // `#REF!`.
        ("=FORMULATEXT(Data!E3#)", "=D1*2"),
        ("=ROWS(Data!E3#)", "1"),
        ("=ISREF(Data!E3#)", "TRUE"),
        ("=ROWS(Data!D1#)", "#REF!"),
        ("=HYPERLINK(1/0,\"Docs\")", "#DIV/0!"),
        ("=HYPERLINK()", "#VALUE!"),
        ("=HYPERLINK(\"https://example.com\",Data!D1)", "5"),
        ("=CELL(\"address\",Data!B3)", "Data!$B$3"),
        ("=CELL(\"Address\",B3)", "$B$3"),
        ("=CELL(\"type\",Data!D2)", "l"),
        ("=CELL(\"type\",Data!D1)", "v"),
        ("=CELL(\"format\",Data!D1)", "#VALUE!"),
        ("=CELL(1,B1)", "#VALUE!"),
        ("=CELL(\"bogus\",B1)", "#VALUE!"),
        ("=CELL(\" row\",B1)", "#VALUE!"),
        ("=CELL(\"row\",Data!B3)", "3"),
        ("=CELL(\"col\",Data!B3)", "2"),
        ("=CELL(\"contents\",Data!E3)", "10"),
    ]);
    // Without a reference CELL describes its own cell, here in column D.
    assert_results_on(&[&["", "", ""]], &[("=CELL(\"col\")", "4")]);
}

/// A formula cell is never blank in Excel. A result that ends in an empty
/// cell is the number 0, in the cell and in each spilled element; only `""`
/// shows nothing. The IS functions page: ISBLANK is TRUE only for a
/// reference to an empty cell, and a cell holding a formula is not empty.
/// The COUNT page counts numbers in a reference, and the COUNTBLANK page
/// does not count zero values. Functions that take the empty cell itself as
/// an argument still see it as blank. `Report!A1` holds `=Data!F1`.
#[test]
fn a_formula_that_reads_an_empty_cell_holds_0() {
    assert_results(&[
        ("=Data!F1", "0"),
        ("=ISBLANK(A1)", "FALSE"),
        ("=COUNT(A1)", "1"),
        ("=COUNTBLANK(A1)", "0"),
        ("=IF(TRUE,Data!F1)", "0"),
        ("=INDEX(Data!F1:F3,2)", "0"),
        ("=VLOOKUP(2,Data!A1:F3,6,FALSE)", "0"),
        ("=LET(cell,Data!F1,cell)", "0"),
        ("=\"\"", ""),
        ("=SUM(Data!F1)", "0"),
        ("=ISBLANK(Data!F1)", "TRUE"),
        ("=COUNTA(Data!F1)", "0"),
        ("=COUNTBLANK(Data!F1:F2)", "2"),
        ("=TRANSPOSE(Data!F1)", "0"),
        ("=SORT(Data!F1)", "0"),
        // Verified in Excel 16.0.20625: an empty cell given alone where an
        // array goes is #VALUE! to these functions.
        ("=SUMPRODUCT(Data!F1)", "#VALUE!"),
        ("=SUMPRODUCT(Data!A1,Data!F1)", "#VALUE!"),
        ("=SUMPRODUCT(Data!F1:F2)", "0"),
        ("=MODE.SNGL(Data!F1,2,2)", "#VALUE!"),
        ("=MODE.SNGL(Data!F1:F2,2,2)", "2"),
        ("=EOMONTH(Data!F1,0)", "31"),
        ("=MODE(Data!F1,2,2)", "#VALUE!"),
        ("=MODE.MULT(Data!F1,2,2)", "#VALUE!"),
        ("=WRAPCOLS(Data!F1,3)", "#VALUE!"),
        ("=WRAPROWS(Data!F1,3)", "#VALUE!"),
        ("=ARRAYTOTEXT(Data!F1)", "#VALUE!"),
        ("=VALUETOTEXT(Data!F1,1)", ""),
        ("=TEXTSPLIT(Data!F1,\",\")", "#VALUE!"),
        ("=TEXTAFTER(Data!F1,\"x\")", "#N/A"),
        ("=SERIESSUM(Data!F1,0,1,{1,2})", "#NUM!"),
        ("=XNPV(Data!F1,{-100,110},{39448,39508})", "#NUM!"),
        ("=VDB(Data!F1,300,10,0,1)", "-300"),
        ("=LAMBDA(cell,cell)(Data!F1)", "0"),
    ]);
    // `Data!D3` is empty, so the third spilled element is 0.
    assert_spills(&[("=Data!D1:D3", 1, &["5", "x", "0"])]);
}
