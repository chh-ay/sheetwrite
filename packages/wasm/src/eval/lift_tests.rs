//! Functions that take one value, called with an array or a range
//! (`eval/lift.rs`), checked against Excel on the workbook of
//! `excel_results_tests`.

use super::excel_results_tests::{assert_spills, data_workbook, SpillCase};
use crate::tests::support::shown;

/// A function that takes one value, given an array or a range, runs once
/// for each element and returns an array of that shape. Every argument
/// that takes one value broadcasts as in the branch functions: a single row
/// repeats down, a single column across, a 1×1 array is one value, and a
/// cell outside a smaller argument is #N/A. An error stays in its element.
/// Arguments that take a range (SUM's, COUNTIF's range, the lookup tables)
/// are never lifted.
///
/// Microsoft Support, "Guidelines and examples of array formulas", shows
/// `SUM(LEN(C9:C13))`, `SQRT({1,2,3,4;5,6,7,8;9,10,11,12}^2)`,
/// `SMALL(B9:B18,{1;2;3})`, `TEXT(DATE(YEAR(TODAY()),SEQUENCE(1,12),1),"mmm")`
/// and `SUM(IF(ISERROR(Data),"",Data))`; the rows marked "documented" follow
/// those examples. The TEXT row uses `yyyy-mm-dd`, as the engine has no
/// month names. Every other row applies the same rule to a function the
/// page doesn't show, and is not yet checked in Excel.
const LIFTED_FUNCTION_RESULTS: &[SpillCase<'static>] = &[
    // Documented.
    ("=SQRT({1,4;9,16})", 2, &["1", "2", "3", "4"]),
    ("=LEN(Data!D1:D3)", 1, &["1", "1", "0"]),
    ("=SMALL(Data!B1:B3,{1;2})", 1, &["10", "20"]),
    (
        "=TEXT(DATE(2024,SEQUENCE(1,3),1),\"yyyy-mm-dd\")",
        3,
        &["2024-01-01", "2024-02-01", "2024-03-01"],
    ),
    (
        "=ISERROR(Data!A1:A3/(Data!A1:A3-2))",
        1,
        &["FALSE", "TRUE", "FALSE"],
    ),
    ("=LEN(IF({TRUE,FALSE},\"ab\",\"c\"))", 2, &["2", "1"]),
    // Unverified: the rule above, for functions the page doesn't show.
    ("=ABS({-1,2})", 2, &["1", "2"]),
    ("=ABS(Data!A1:A3-2)", 1, &["1", "0", "1"]),
    ("=ROUND({1.25,2.25},1)", 2, &["1.3", "2.3"]),
    ("=ROUND(2.71828,{0,1,2})", 3, &["3", "2.7", "2.72"]),
    ("=ROUND({1.25,2.25},{1,0})", 2, &["1.3", "2"]),
    ("=UPPER(Data!D1:D2)", 1, &["5", "X"]),
    ("=LEFT({\"abc\",\"def\"},{1,2})", 2, &["a", "de"]),
    ("=LEFT({\"abc\";\"xyz\"},{1,2})", 2, &["a", "ab", "x", "xy"]),
    ("=DATE({2024,2025},{1,2},{15,28})", 2, &["45306", "45716"]),
    ("=TEXT({1.5,2},\"0.00\")", 2, &["1.50", "2.00"]),
    ("=TEXT(0.5,{\"0%\",\"0.0\"})", 2, &["50%", "0.5"]),
    ("=MOD({5,-5},3)", 2, &["2", "1"]),
    ("=MOD(Data!B1:B3,{3,7})", 2, &["1", "3", "2", "6", "0", "2"]),
    ("=POWER({2,3},{3;2})", 2, &["8", "27", "4", "9"]),
    ("=NOT({TRUE,FALSE,0})", 3, &["FALSE", "TRUE", "TRUE"]),
    ("=ISNUMBER(Data!D1:D3)", 1, &["TRUE", "FALSE", "FALSE"]),
    ("=ISBLANK(Data!D1:D3)", 1, &["FALSE", "FALSE", "TRUE"]),
    ("=MOD({5,6,7},{2,4})", 3, &["1", "2", "#N/A"]),
    ("=ABS({-1,#DIV/0!,3})", 3, &["1", "#DIV/0!", "3"]),
    ("=ISNA({1,#N/A})", 2, &["FALSE", "TRUE"]),
    ("=ABS({-4})", 1, &["4", ""]),
    ("=ROUND({1.25,2.25},{1})", 2, &["1.3", "2.3"]),
    ("=SUM(Data!A1:A3)", 1, &["6", ""]),
    ("=COUNTIF(Data!A1:A3,\">1\")", 1, &["2", ""]),
    ("=SUM(ABS({-1,2}))", 1, &["3", ""]),
    (
        "=ROUND(IF(Data!A1:A3>1,Data!A1:A3,0),0)",
        1,
        &["0", "2", "3"],
    ),
    ("=COUNTIF(Data!A1:A3,{1,3,4})", 3, &["1", "1", "0"]),
    ("=LARGE(Data!B1:B3,{1,2})", 2, &["30", "20"]),
    ("=MATCH({3,1},Data!A1:A3,0)", 2, &["3", "1"]),
    ("=VLOOKUP({2;3},Data!A1:B3,2,FALSE)", 1, &["20", "30"]),
    ("=LOOKUP({2,3},Data!A1:A3,Data!B1:B3)", 2, &["20", "30"]),
    ("=ADDRESS(Data!A1:A2,2)", 1, &["$B$1", "$B$2"]),
    (
        "=HYPERLINK({\"https://a.example\",\"https://b.example\"},\"Docs\")",
        2,
        &["Docs", "Docs"],
    ),
    // Each element keeps the top-left value of its own sequence.
    ("=SEQUENCE(Data!A1:A2,2)", 1, &["1", "1"]),
    ("=SEQUENCE(5,,{1})", 1, &["1", ""]),
    ("=RANDBETWEEN(Data!A1:A2+0,Data!A1:A2+0)", 1, &["1", "2"]),
    ("=LET(x,Data!A1:A3,ABS(x-2))", 1, &["1", "0", "1"]),
    // Verified in Excel 16.0.20625: these lift beside their ranges.
    ("=NPV(Data!A1:A2,1,2)", 1, &["1", "0.5555555555555556"]),
    ("=SUBTOTAL(Data!A1:A2,Data!B1:B3)", 1, &["20", "3"]),
    (
        "=XLOOKUP(Data!A1:A2,Data!A1:A3,Data!B1:B3)",
        1,
        &["10", "20"],
    ),
    ("=RANK.EQ(Data!B1:B2,Data!B1:B3)", 1, &["3", "2"]),
];

/// The full engine's functions under the same rule; each family declares
/// which of its arguments take one value. Microsoft Support, "TEXTBEFORE
/// function": an array of delimiters means any of them, so that argument is
/// not lifted (documented). Every other row applies the same rule and is not
/// yet checked in Excel.
#[cfg(feature = "analysis")]
const LIFTED_ANALYSIS_FUNCTION_RESULTS: &[SpillCase<'static>] = &[
    ("=TEXTBEFORE(\"a-b;c\",{\"-\",\";\"})", 1, &["a", ""]),
    // Unverified: the rule above, for functions Microsoft doesn't show.
    ("=FACT({3,4})", 2, &["6", "24"]),
    ("=FACT({3,-1})", 2, &["6", "#NUM!"]),
    ("=BITAND({12,10},{10;6})", 2, &["8", "10", "4", "2"]),
    ("=TEXTBEFORE({\"a-b\",\"cd-e\"},\"-\")", 2, &["a", "cd"]),
    ("=COMBIN(Data!A1:A3+2,2)", 1, &["3", "6", "10"]),
    ("=DEC2BIN({5,6})", 2, &["101", "110"]),
    (
        "=DATEDIF(DATE(2024,1,1),DATE(2024,{2,3},1),\"m\")",
        2,
        &["1", "2"],
    ),
    ("=PERCENTILE.EXC(Data!B1:B3,{0.25,0.5})", 2, &["10", "20"]),
    ("=CONVERT({1,2},\"m\",\"cm\")", 2, &["100", "200"]),
    ("=IMABS({\"3+4i\",\"6+8i\"})", 2, &["5", "10"]),
    ("=REGEXTEST({\"abc\",\"xyz\"},\"b\")", 2, &["TRUE", "FALSE"]),
    ("=LENB({\"ab\",\"c\"})", 2, &["2", "1"]),
    ("=IMSUM({\"1+i\",\"2\"})", 1, &["3+i", ""]),
    ("=SUMSQ({1,2})", 1, &["5", ""]),
    // Verified in Excel 16.0.20625. A function that returns an array of its
    // own (TEXTSPLIT, REGEXEXTRACT, MUNIT, MAKEARRAY, REDUCE) keeps the
    // top-left value of each element's result.
    ("=TEXTSPLIT({\"a,b\";\"c,d\"},\",\")", 1, &["a", "c"]),
    ("=TEXTSPLIT(Data!D1:D2,\",\")", 1, &["5", "x"]),
    ("=REGEXEXTRACT(Data!D1:D2,\"x\")", 1, &["#N/A", "x"]),
    ("=MUNIT(Data!A1:A2)", 1, &["1", "1"]),
    ("=MAKEARRAY(Data!A1:A2,2,LAMBDA(r,c,r+c))", 1, &["2", "2"]),
    ("=REDUCE(Data!A1:A2,{1,2},LAMBDA(a,b,a+b))", 1, &["4", "5"]),
    ("=AGGREGATE(Data!A1:A2,6,Data!B1:B3)", 1, &["20", "3"]),
    ("=VDB(Data!B1:B2,1,10,0,1)", 1, &["2", "4"]),
    ("=BITAND(Data!A1:A2,1)", 1, &["1", "0"]),
];

#[test]
fn functions_that_take_one_value_run_once_for_each_element() {
    assert_spills(LIFTED_FUNCTION_RESULTS);
    #[cfg(feature = "analysis")]
    assert_spills(LIFTED_ANALYSIS_FUNCTION_RESULTS);
}

/// The functions that came from the Analysis ToolPak lift an array but
/// refuse a reference to more than one cell in an argument that takes one
/// value: the whole call is one `#VALUE!`, inside SUM too, however the
/// reference is written. A single cell is read as its value. Verified in
/// Excel 16.0.20625.
const TOOLPAK_FUNCTION_RESULTS: &[SpillCase<'static>] = &[
    ("=RANDBETWEEN(Data!A1:A2,Data!A1:A2)", 1, &["#VALUE!", ""]),
    ("=EDATE(Data!A1:A2,1)", 1, &["#VALUE!", ""]),
    ("=EDATE(Data!A1:A2+0,1)", 1, &["32", "33"]),
    ("=EDATE({1;2},1)", 1, &["32", "33"]),
    ("=EDATE(Data!A1,1)", 1, &["32", ""]),
    ("=EDATE(Data!A1:A1,1)", 1, &["32", ""]),
    ("=SUM(EDATE(Data!A1:A2,1))", 1, &["#VALUE!", ""]),
    ("=EDATE(OFFSET(Data!A1,0,0,2),1)", 1, &["#VALUE!", ""]),
    ("=EDATE(INDEX(Data!A1:A2,0,1),1)", 1, &["#VALUE!", ""]),
    ("=EDATE(IF(TRUE,Data!A1:A2),1)", 1, &["#VALUE!", ""]),
    ("=EDATE(1,Data!A1:B1)", 1, &["#VALUE!", ""]),
    ("=MROUND(Data!A1:B1,2)", 1, &["#VALUE!", ""]),
    ("=QUOTIENT(Data!A1:A2,2)", 1, &["#VALUE!", ""]),
    ("=WEEKNUM(Data!A1:A2)", 1, &["#VALUE!", ""]),
    ("=WORKDAY(Data!A1:A2,1)", 1, &["#VALUE!", ""]),
    ("=NETWORKDAYS(Data!A1:A2,10)", 1, &["#VALUE!", ""]),
];

/// The full engine's Analysis ToolPak functions under the same rule.
#[cfg(feature = "analysis")]
const TOOLPAK_ANALYSIS_FUNCTION_RESULTS: &[SpillCase<'static>] = &[
    ("=IMABS(Data!A1:A2)", 1, &["#VALUE!", ""]),
    ("=IMABS({3;4})", 1, &["3", "4"]),
    ("=BIN2DEC(Data!A1:A2)", 1, &["#VALUE!", ""]),
    ("=CONVERT(Data!A1:A2,\"m\",\"cm\")", 1, &["#VALUE!", ""]),
    ("=BESSELJ(Data!A1:A2,1)", 1, &["#VALUE!", ""]),
    (
        "=COUPDAYS(Data!A1:A2,DATE(2011,11,15),2,1)",
        1,
        &["#VALUE!", ""],
    ),
    (
        "=XNPV(Data!A1:A2,{-100,110},{39448,39508})",
        1,
        &["#VALUE!", ""],
    ),
    ("=NETWORKDAYS.INTL(Data!A1:A2,10)", 1, &["#VALUE!", ""]),
    ("=FACTDOUBLE(Data!A1:A2)", 1, &["#VALUE!", ""]),
    ("=ERF.PRECISE(Data!A1:A2)", 1, &["#VALUE!", ""]),
    (
        "=CUMIPMT(Data!A1:A2,360,125000,13,24,0)",
        1,
        &["#VALUE!", ""],
    ),
    (
        "=AMORLINC(Data!A1:A2,DATE(2008,8,19),DATE(2008,12,31),300,1,0.15,1)",
        1,
        &["#VALUE!", ""],
    ),
    ("=SERIESSUM(Data!A1:A2,0,2,{1,2})", 1, &["#VALUE!", ""]),
];

#[test]
fn toolpak_functions_refuse_a_range_and_lift_an_array() {
    assert_spills(TOOLPAK_FUNCTION_RESULTS);
    #[cfg(feature = "analysis")]
    assert_spills(TOOLPAK_ANALYSIS_FUNCTION_RESULTS);
}

/// A call decides whether it can lift when the formula is entered. A name
/// that the formula reads before it is defined can still become a range.
#[test]
fn a_name_defined_after_the_formula_still_lifts_the_call() {
    let (mut store, report) = data_workbook(2, 4);
    store.set_formula(report, 0, 0, "=ABS(Vals-2)", 0);
    store.commit_sources();
    let data = report + 1;
    assert!(store.set_named_range("Vals", -1, data, 0, 0, 2, 0));
    store.commit_sources();
    let shown_cells: Vec<String> = (0..3).map(|row| shown(&store, report, row, 0)).collect();
    assert_eq!(shown_cells, ["1", "0", "1"]);
}

/// The SEQUENCE in the untaken branch builds no array. The second formula
/// takes that branch and shows that the count sees it.
#[test]
fn a_scalar_condition_evaluates_only_the_branch_it_takes() {
    let result_and_arrays_built = |formula: &str| {
        let (mut store, report) = data_workbook(1, 1);
        store.set_formula(report, 0, 0, formula, 0);
        super::matrix::reset_matrix_resource_stats();
        store.commit_sources();
        let [_, _, arrays_built] = super::matrix::matrix_resource_stats();
        (shown(&store, report, 0, 0), arrays_built)
    };

    assert_eq!(
        result_and_arrays_built("=IF(Data!A1>0,1,SUM(SEQUENCE(1000)))"),
        ("1".to_owned(), 0)
    );
    assert_eq!(
        result_and_arrays_built("=IF(Data!A1<0,1,SUM(SEQUENCE(1000)))"),
        ("500500".to_owned(), 1)
    );
}
