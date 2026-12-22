//! Branch and one-value functions given arrays, checked against Excel: each element gets its own result.

use super::*;

/// Microsoft Support, "IF function" and "Guidelines and examples of array
/// formulas": an array condition evaluates IF once for each element and
/// returns an array. Every argument broadcasts to the largest row and column
/// count; an argument with fewer rows or columns than that, and more than
/// one, gives #N/A in the cells outside it. A missing `value_if_false` gives
/// FALSE and an empty branch gives 0 in each element, and an error in the
/// condition stays in its element. IFERROR, IFNA, IFS, SWITCH and CHOOSE
/// take array arguments the same way; `IF({1,0},…)` and `CHOOSE({1,2},…)`
/// build the two-column table of the VLOOKUP examples. A scalar condition
/// returns the branch it takes, so the untaken branch's oversized SEQUENCE
/// never runs.
const BRANCH_FUNCTION_RESULTS: &[SpillCase<'static>] = &[
    ("=IF({TRUE,FALSE},1)", 2, &["1", "FALSE"]),
    ("=IF({TRUE,FALSE},,2)", 2, &["0", "2"]),
    ("=IF({TRUE,FALSE},1,)", 2, &["1", "0"]),
    (
        "=IF(Data!A1:A3>1,\"big\",\"small\")",
        1,
        &["small", "big", "big"],
    ),
    ("=IF(Data!A1:A3>1,Data!B1:B3)", 1, &["FALSE", "20", "30"]),
    (
        "=IF({TRUE;FALSE},{1,2,3},0)",
        3,
        &["1", "2", "3", "0", "0", "0"],
    ),
    ("=IF({TRUE,FALSE,TRUE},{1,2})", 3, &["1", "FALSE", "#N/A"]),
    ("=IF({TRUE,FALSE},{1,2,3},{4,5,6})", 3, &["1", "5", "#N/A"]),
    (
        "=IF({1,0,#DIV/0!,\"x\"},\"y\",\"n\")",
        4,
        &["y", "n", "#DIV/0!", "#VALUE!"],
    ),
    ("=IF(Data!D1:D3,\"y\",\"n\")", 1, &["y", "#VALUE!", "n"]),
    ("=IF(TRUE,Data!A1:A3)", 1, &["1", "2", "3"]),
    (
        "=FILTER(IF(Data!A1>0,Data!A1:A3,Data!B1:B3),{TRUE;FALSE;TRUE})",
        1,
        &["1", "3"],
    ),
    (
        "=SORT(IF(Data!A1>0,Data!A1:A3,Data!B1:B3),1,-1)",
        1,
        &["3", "2", "1"],
    ),
    ("=IF(Data!A2>1,{1,2},SEQUENCE(2000000))", 2, &["1", "2"]),
    ("=SUM(IF(Data!A1:A3>1,Data!B1:B3))", 1, &["50"]),
    ("=INDEX(IF({TRUE,FALSE},1),1,1)", 1, &["1"]),
    ("=INDEX(IF({TRUE,FALSE},1),1,2)", 1, &["FALSE"]),
    ("=INDEX(IF(Data!A1:A3>1,\"big\"),1)", 1, &["FALSE"]),
    ("=INDEX(IF(Data!A1:A3>1,\"big\"),2)", 1, &["big"]),
    (
        "=VLOOKUP(20,IF({1,0},Data!B1:B3,Data!A1:A3),2,FALSE)",
        1,
        &["2"],
    ),
    ("=IFERROR({1,#DIV/0!,3},\"x\")", 3, &["1", "x", "3"]),
    (
        "=IFERROR(Data!A1:A3/(Data!A1:A3-2),\"none\")",
        1,
        &["-1", "none", "3"],
    ),
    ("=IFERROR(1/{1,0},{\"a\",\"b\"})", 2, &["1", "b"]),
    ("=IFERROR(SEQUENCE(0),\"none\")", 1, &["none"]),
    ("=IFNA({1,#N/A,#DIV/0!},\"na\")", 3, &["1", "na", "#DIV/0!"]),
    ("=IFERROR(1/0,)", 1, &["0"]),
    ("=IFNA(NA(),)", 1, &["0"]),
    ("=IFERROR({1,#N/A},)", 2, &["1", "0"]),
    (
        "=IFS(Data!A1:A3>2,\"big\",Data!A1:A3>1,\"mid\")",
        1,
        &["#N/A", "mid", "big"],
    ),
    ("=IFS({TRUE,FALSE},1,TRUE,2)", 2, &["1", "2"]),
    (
        "=SWITCH(Data!A1:A3,1,\"one\",2,\"two\",\"many\")",
        1,
        &["one", "two", "many"],
    ),
    ("=SWITCH({1,2},2,\"two\")", 2, &["#N/A", "two"]),
    ("=SWITCH(2,1,\"a\",2,{10,20})", 2, &["10", "20"]),
    ("=CHOOSE({1,2},\"a\",\"b\")", 2, &["a", "b"]),
    ("=CHOOSE({1,3},\"a\",\"b\")", 2, &["a", "#VALUE!"]),
    (
        "=CHOOSE({1,2},Data!A1:A3,Data!B1:B3)",
        2,
        &["1", "10", "2", "20", "3", "30"],
    ),
    (
        "=VLOOKUP(20,CHOOSE({1,2},Data!B1:B3,Data!A1:A3),2,FALSE)",
        1,
        &["2"],
    ),
];

#[test]
fn branch_functions_take_array_arguments_element_by_element() {
    assert_spills(BRANCH_FUNCTION_RESULTS);
}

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
    ("=SUM(SUMIFS(Data!B1:B3,Data!A1:A3,{1,3}))", 1, &["40"]),
    (
        "=SUMIFS(Data!B1:B3,Data!A1:A3,Data!A2:A3)",
        1,
        &["20", "30"],
    ),
    (
        "=COUNTIFS(Data!A1:A3,{1,2},Data!B1:B3,{10;20})",
        2,
        &["1", "0", "0", "1"],
    ),
    (
        "=AVERAGEIFS(Data!B1:B3,Data!A1:A3,{1,9})",
        2,
        &["10", "#DIV/0!"],
    ),
    (
        "=MAXIFS(Data!B1:B3,Data!A1:A3,{\">1\",\"<3\"})",
        2,
        &["30", "20"],
    ),
    (
        "=MINIFS(Data!B1:B3,Data!A1:A3,{\">1\",\"<3\"})",
        2,
        &["20", "10"],
    ),
    (LATE_CRITERION, 2, &["10", "30"]),
    ("=CONCATENATE({\"a\",\"b\"},\"c\")", 2, &["ac", "bc"]),
    ("=XLOOKUP(3,{3,1,3},{7,8,9},,0,{1,-1})", 2, &["7", "9"]),
    ("=XMATCH(3,{3,1,3},0,{1,-1})", 2, &["1", "3"]),
];

const LATE_CRITERION: &str = "=SUMIFS(Data!B1:B3,\
    Data!A1:A3,\">0\",Data!A1:A3,\">0\",Data!A1:A3,\">0\",\
    Data!A1:A3,\">0\",Data!A1:A3,\">0\",Data!A1:A3,\">0\",\
    Data!A1:A3,\">0\",Data!A1:A3,\">0\",Data!A1:A3,\">0\",\
    Data!A1:A3,{1,3})";

/// TEXTBEFORE's delimiters aren't lifted: Microsoft documents an array there
/// as "any of them". The other rows are not yet checked in Excel.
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
    ("=PROB({1,2,3},{0.2,0.3,0.5},{1,2},3)", 2, &["1", "0.8"]),
    ("=ARRAYTOTEXT(Data!A1:A3,{0,1})", 2, &["1, 2, 3", "{1;2;3}"]),
    ("=TOCOL(Data!A1:B2,0,{FALSE,TRUE})", 2, &["1", "1"]),
    // A one-cell reference or a single error is one value, `{0}` an array.
    (
        "=TOROW(Data!A1:B3,0,TAKE(Data!A1:A2,1))",
        6,
        &["1", "2", "3", "10", "20", "30"],
    ),
    (
        "=TOROW(Data!A1:B3,0,(Data!A1:A2 Data!A2:A3))",
        6,
        &["1", "2", "3", "10", "20", "30"],
    ),
    (
        "=WRAPROWS(Data!A1:A3,2,FILTER(Data!A1:A2,{FALSE;FALSE}))",
        2,
        &["1", "2", "3", "#CALC!"],
    ),
    (
        "=WRAPROWS(Data!A1:A3,2,-Data!A1:A1)",
        2,
        &["1", "2", "3", "-1"],
    ),
    (
        "=WRAPROWS(Data!A1:A3,2,IFERROR(Data!A1:A1,0))",
        2,
        &["1", "2", "3", "1"],
    ),
    (
        "=WRAPROWS(Data!A1:A3,2,LAMBDA(x,x)(Data!A1:A1))",
        2,
        &["1", "2", "3", "1"],
    ),
    ("=WRAPROWS(Data!A1:A3,2,{0})", 1, &["1"]),
    ("=WRAPROWS(Data!A1:A3,2,Data!A1:A1+{5})", 1, &["1"]),
    (
        "=WRAPROWS(Data!A1:A3,2,CHOOSEROWS(Data!A1:A2,1))",
        1,
        &["1"],
    ),
    ("=SEQUENCE(TAKE(Data!A2:A3,1))", 1, &["1", "2"]),
    ("=SEQUENCE({2})", 1, &["1"]),
];

#[test]
fn functions_that_take_one_value_run_once_for_each_element() {
    assert_spills(LIFTED_FUNCTION_RESULTS);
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
    ("=WORKDAY.INTL(45000,5,Data!A1:A2)", 1, &["45007", "45007"]),
    (
        "=WORKDAY.INTL(45000,5,LET(x,Data!A1:A2,x))",
        1,
        &["45007", "45007"],
    ),
    (
        "=IMABS(IFS({TRUE;FALSE},Data!A1:A2,TRUE,3))",
        1,
        &["1", "3"],
    ),
    ("=EDATE(SWITCH(1,1,Data!A1:A2),1)", 1, &["#VALUE!", ""]),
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
    ("=EDATE(LET(x,Data!A1:A2,x),1)", 1, &["#VALUE!", ""]),
    ("=EDATE(LET(x,Data!A1:A2,+x),1)", 1, &["32", "33"]),
    ("=EDATE(DROP(Data!A1:A3,1),1)", 1, &["#VALUE!", ""]),
    ("=EDATE(TAKE(Data!A1:A2,1),1)", 1, &["32"]),
    (
        "=DSUM(Data!A1:B3,LET(x,Data!A1:A2,x),Data!A1:A2)",
        1,
        &["#VALUE!", ""],
    ),
];

#[test]
fn toolpak_functions_refuse_a_range_and_lift_an_array() {
    assert_spills(TOOLPAK_FUNCTION_RESULTS);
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

/// LARGE takes every place from the same random numbers, so its results fall.
/// Building the list again for each place mixed different lists, and made a
/// lookup in a computed list take a thousand times as long.
#[test]
fn a_computed_list_is_the_same_for_every_element() {
    assert_results(&[
        (
            "=LET(x,LARGE(RANDARRAY(50),SEQUENCE(50)),AND(DROP(x,-1)>=DROP(x,1)))",
            "TRUE",
        ),
        (
            "=SUM(MATCH(SEQUENCE(2000),SORT(SEQUENCE(2000),1,-1),0))",
            "2001000",
        ),
    ]);
}

/// Each element would build a million cells to show one of them.
#[test]
fn a_call_that_builds_too_much_for_its_elements_is_an_error() {
    assert_results(&[("=SUM(SEQUENCE(1000000+SEQUENCE(1000)))", "#NUM!")]);
}

/// The SEQUENCE in the untaken branch builds no array. The second formula
/// takes that branch and shows that the count sees it.
#[test]
fn a_scalar_condition_evaluates_only_the_branch_it_takes() {
    let result_and_arrays_built = |formula: &str| {
        let (mut store, report) = data_workbook(1, 1);
        store.set_formula(report, 0, 0, formula, 0);
        crate::eval::matrix::reset_matrix_resource_stats();
        store.commit_sources();
        let [_, _, arrays_built] = crate::eval::matrix::matrix_resource_stats();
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

/// A list as a count of TAKE, DROP and TRIMRANGE or as a position of INDEX runs
/// the call once for each element, which keeps the first value of its result.
/// A part of a range is a reference, which no element can hold: `#VALUE!`, after
/// any error of the call. Verified in Excel 16.0.20625.
#[test]
fn a_list_of_counts_or_positions_runs_the_call_for_each_element() {
    let data: &[&[&str]] = &[
        &["4", "7", "p"],
        &["6", "9", "q"],
        &["4", "11", "r"],
        &["8", "13", "s"],
        &["5", "10"],
        &["7", "12"],
    ];
    let cases: Vec<(String, &str)> = [
        ("DROP({4,7;6,9;4,11},{1;2})", "{6;4}"),
        ("TAKE({4,7;6,9;4,11},{1;2})", "{4;4}"),
        ("TAKE(A1:B4*1,{1;2})", "{4;4}"),
        ("TAKE({1,2,3;4,5,6},-1,{1,-1})", "{4,6}"),
        ("DROP(A1:B6,{0},1)", "{#VALUE!}"),
        ("DROP(A1:B6,1,{1})", "{#VALUE!}"),
        ("DROP(A1:B6,{1234},1)", "{#CALC!}"),
        ("TAKE(A1:B6,{0},1)", "{#CALC!}"),
        ("TAKE(A1:B6,{1},1)", "{#VALUE!}"),
        (
            "DROP(A1:B6,{1;2},{1,-1})",
            "{#VALUE!,#VALUE!;#VALUE!,#VALUE!}",
        ),
        ("TAKE(A1:B6,{1;#N/A},1)", "{#VALUE!;#N/A}"),
        ("TRIMRANGE(A1:B9,{0;1})", "{#VALUE!;#VALUE!}"),
        ("TRIMRANGE(A1:B9,0,{0;#N/A})", "{#VALUE!;#N/A}"),
        ("TRIMRANGE(+A1:B9,{1;2})", "{4;4}"),
        ("INDEX(A1:B4,{1;2},0)", "{4;6}"),
        ("INDEX(A1:B4,{1;3},)", "{4;4}"),
        ("INDEX(A1:B4,{0;1},2)", "{7;7}"),
        ("INDEX(A1:B4,{1;3},2)", "{7;11}"),
        ("INDEX(A1:B4,{1;3},{1,2})", "{4,7;4,11}"),
        ("INDEX(A1:C4,{1;2;3},{1;2})", "{4;9;#N/A}"),
        ("INDEX(A1:A4,{1;9;-1;2})", "{4;#REF!;#VALUE!;6}"),
        ("INDEX(A1:A4,{1;#N/A;2})", "{4;#N/A;6}"),
        ("INDEX(SORT(A1:B4,2,-1),SEQUENCE(2),{1,2})", "{8,13;4,11}"),
        ("INDEX((A1:A4,B1:B4),{1;2},1,{1,2})", "{4,7;6,9}"),
        ("INDEX(,0,1)", "#VALUE!"),
        ("INDEX(A1:B4,{1;3})", "{#REF!;#REF!}"),
        ("INDEX(A1:B6,-0.000253557683701762)", "#VALUE!"),
        ("INDEX(A1:B6,{1},1)", "{4}"),
        ("MAP(INDEX(A1:B4,{1;2},0),LAMBDA(v,SUM(v)))", "{4;6}"),
        ("SORT(TRIMRANGE(A1:B9,{0;1}))", "{#VALUE!;#VALUE!}"),
    ]
    .into_iter()
    .map(|(call, expected)| (format!("=ARRAYTOTEXT({call},1)"), expected))
    .collect();
    assert_results_on(data, &cases);
}

/// Every element of a list chooses a row or column, in order. The list is one
/// row or column of numbers; an error in it is the result. Verified in Excel
/// 16.0.20625.
#[test]
fn chooserows_and_choosecols_take_every_element_of_a_list() {
    let data: &[&[&str]] = &[
        &["4", "7", "p", "1"],
        &["6", "9", "q", "2"],
        &["4", "11", "r"],
        &["8", "13", "s"],
    ];
    let cases: Vec<(String, &str)> = [
        ("CHOOSEROWS(A1:B4,{1;3})", "{4,7;4,11}"),
        ("CHOOSEROWS(A1:B4,{1,3})", "{4,7;4,11}"),
        ("CHOOSEROWS(A1:B4,{1,3},{2;4})", "{4,7;4,11;6,9;8,13}"),
        ("CHOOSEROWS(A1:B4,{1;2},3)", "{4,7;6,9;4,11}"),
        ("CHOOSEROWS(A1:B4,D1:D2)", "{4,7;6,9}"),
        ("CHOOSEROWS(A1:B4,{-1,-2})", "{8,13;4,11}"),
        ("CHOOSEROWS(A1:B4,{1.9,3})", "{4,7;4,11}"),
        (
            "CHOOSEROWS(A1:B4,SEQUENCE(ROWS(A1:B4),,4,-1))",
            "{8,13;4,11;6,9;4,7}",
        ),
        ("CHOOSEROWS(A1:B4,IF({1;1},{1;2}),3)", "{4,7;6,9;4,11}"),
        ("CHOOSEROWS(A1:B4,\"2\")", "{6,9}"),
        ("CHOOSEROWS(A1:B4,OFFSET(D2,0,0))", "{6,9}"),
        ("CHOOSEROWS(A1:B4,D2:D3)", "#VALUE!"),
        ("CHOOSEROWS(A1:B4,{#N/A,0})", "#N/A"),
        ("LET(k,{2;1},CHOOSEROWS(A1:B4,k))", "{6,9;4,7}"),
        ("CHOOSECOLS(5,{1,1,1})", "{5,5,5}"),
        ("CHOOSEROWS(A1:B4,{\"2\",1})", "#VALUE!"),
        ("CHOOSEROWS(A1:B4,{TRUE},3)", "#VALUE!"),
        ("CHOOSEROWS(A1:B4,{1,0})", "#VALUE!"),
        ("CHOOSEROWS(A1:B4,{1,9})", "#VALUE!"),
        ("CHOOSEROWS(A1:B4,{1,3;2,4})", "#VALUE!"),
        ("CHOOSEROWS(A1:B4,{1,#N/A})", "#N/A"),
        ("CHOOSEROWS(#N/A,1,#DIV/0!)", "#N/A"),
        ("CHOOSEROWS(#DIV/0!,\"abc\",3)", "#DIV/0!"),
        ("CHOOSECOLS(A1:C2,{3,1})", "{\"p\",4;\"q\",6}"),
        ("CHOOSECOLS(A1:C2,{3;1},2)", "{\"p\",4,7;\"q\",6,9}"),
        ("CHOOSECOLS(A1:B2,1,{2;1})", "{4,7,4;6,9,6}"),
        ("CHOOSECOLS(A1:B2,{1;#N/A},2)", "#N/A"),
    ]
    .into_iter()
    .map(|(call, expected)| (format!("=ARRAYTOTEXT({call},1)"), expected))
    .collect();
    assert_results_on(data, &cases);
}

/// SORT, SORTBY and UNIQUE run only for the first element of an option that is
/// a list, EXPAND refuses a list as its pad value, and FILTER returns all of one.
/// Verified in Excel 16.0.20625.
#[test]
fn a_list_as_an_option_or_fill_value_of_an_array_function() {
    let data: &[&[&str]] = &[&["4", "7"], &["6", "9"], &["4", "11"]];
    let cases: Vec<(String, &str)> = [
        ("SORT({4;6;5},1,1,{FALSE;TRUE})", "{4;#VALUE!}"),
        ("SORT({4;6;5},1,-1,{FALSE;TRUE})", "{6;#VALUE!}"),
        ("SORT(A1:B3,1,1,{TRUE,FALSE})", "{4,#VALUE!}"),
        ("SORT(A1:B3,1,1,{FALSE;#N/A})", "{4;#N/A}"),
        ("SORT(A1:B3,1,1,{1})", "{4}"),
        ("SORT(A1:A3,1,1,{\"a\";FALSE})", "{#VALUE!;4}"),
        ("SORT(A1:A3,{1;2},1,{FALSE;TRUE})", "{#VALUE!;4}"),
        ("UNIQUE(A1:A3,{FALSE;\"a\"})", "{4;#VALUE!}"),
        ("UNIQUE(A1:A3,{FALSE;TRUE},{FALSE;#N/A})", "{4;#N/A}"),
        ("SORTBY(A1:A3,B1:B3,{1,-1;1,1})", "{4,;,}"),
        ("SORTBY(A1:A3,B1:B3,{1;5})", "{4;#VALUE!}"),
        ("SORTBY(A1:A3,B1:B3,1,A1:A3,{1;-1})", "{4;#VALUE!}"),
        ("FILTER(A1:B3,A1:A3>99,B1:B2)", "{7;9}"),
        ("EXPAND({1,2},2,2,A1:A1)", "{1,2;4,4}"),
        ("UNIQUE({4;6;4},{FALSE;TRUE})", "{4;}"),
        ("UNIQUE({4;6;4},FALSE,{FALSE;TRUE})", "{4;}"),
        ("UNIQUE(A1:A3,{TRUE},FALSE)", "{4}"),
        ("SORTBY({4;6;8},{1;2;3},{-1;1})", "{8;}"),
        ("SORTBY(A1:A3,B1:B3,{1;#N/A})", "{4;#N/A}"),
        ("FILTER(A1:B3,A1:A3>99,{\"x\",\"y\"})", "{\"x\",\"y\"}"),
        ("FILTER(A1:B3,A1:A3>5,{\"x\",\"y\"})", "{6,9}"),
        ("EXPAND({1,2},2,2,{\"x\",\"y\"})", "#VALUE!"),
        ("EXPAND({1,2},2,2,{1})", "#VALUE!"),
        ("EXPAND({1,2},2,2,TAKE(A1:A2,1))", "{1,2;4,4}"),
        (
            "EXPAND({1,2},2,2,FILTER(A1:A2,{FALSE;FALSE}))",
            "{1,2;#CALC!,#CALC!}",
        ),
        ("SORTBY(A1:A3,B1:B3,{5;-1})", "{#VALUE!;4}"),
        ("EXPAND({1,2},2,2,A1:A2)", "#VALUE!"),
        ("EXPAND({1,2},2,2,A1)", "{1,2;4,4}"),
        ("SEQUENCE(2,{1;#N/A},5,1)", "{5;#N/A}"),
        ("SEQUENCE(2,1,5,{1;#N/A})", "{5;#N/A}"),
        ("FILTER(A1:A3,,\"none\")", "#VALUE!"),
        ("FILTER(,A1)", "#VALUE!"),
        ("TAKE(,2,1)", "#VALUE!"),
        ("DROP(,1,1)", "#VALUE!"),
    ]
    .into_iter()
    .map(|(call, expected)| (format!("=ARRAYTOTEXT({call},1)"), expected))
    .collect();
    assert_results_on(data, &cases);
}

/// The size known before the calculation counts the elements of a list, not
/// the arguments; debug builds compare it with every spill.
#[test]
fn a_list_chooses_a_row_or_column_with_each_element() {
    assert_spills(&[
        ("=CHOOSEROWS(Data!A1:A2,{2;1;2})", 1, &["2", "1", "2"]),
        ("=CHOOSEROWS({1;2},1,{2,1})", 1, &["1", "2", "1"]),
        ("=FILTER({1;2},{0;0},{7,8,9})", 3, &["7", "8", "9"]),
        ("=SORT({2;1},1,1,{FALSE;TRUE})", 1, &["1", "#VALUE!"]),
        ("=UNIQUE({4;6;4},{FALSE;TRUE})", 1, &["4", "0"]),
        (
            "=CHOOSECOLS({1,2;3,4},{2,1},2)",
            3,
            &["2", "1", "2", "4", "3", "4"],
        ),
    ]);
}

/// The source is calculated once and each element reads one value of it: with a
/// copy or a scan for each element, these would read 400 million values each.
/// 40,000 positions would also pass the step limit of a lifted call if each
/// element were charged for the whole source.
#[test]
fn every_element_of_a_list_reads_one_shared_source() {
    assert_results_on(
        &[],
        &[
            (
                "=SUM(INDEX(SORT(SEQUENCE(40000),,-1),SEQUENCE(40000)))",
                "800020000",
            ),
            ("=SUM(TAKE(SEQUENCE(20000),-SEQUENCE(20000)))", "200010000"),
            (
                "=SUM(DROP(SEQUENCE(20000),SEQUENCE(20000,,0)))",
                "200010000",
            ),
            (
                "=SUM(DROP(SEQUENCE(20000,2),SEQUENCE(20000,,0),1))",
                "400020000",
            ),
            (
                "=SUM(TRIMRANGE(SEQUENCE(20000),MOD(SEQUENCE(20000),4)))",
                "20000",
            ),
            (
                "=ROWS(TRIMRANGE(F1:F20000,MOD(SEQUENCE(20000),4)))",
                "20000",
            ),
            // A source that fails as a whole gives its error to every element.
            (
                "=SUM(--ISERROR(INDEX(FILTER(SEQUENCE(20000),SEQUENCE(20000)<0),SEQUENCE(20000))))",
                "20000",
            ),
            (
                "=SUM(ERROR.TYPE(INDEX(FILTER(SEQUENCE(3),SEQUENCE(3)<0),{1;#N/A})))",
                "28",
            ),
        ],
    );
}
