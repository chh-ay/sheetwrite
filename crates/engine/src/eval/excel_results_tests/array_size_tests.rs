use super::{assert_results_on, assert_spills, formula_mismatches, write_cells, CellStore, DATA};

#[test]
fn sizes_count_before_an_error_in_a_value() {
    assert_results_on(
        &[&["1", "=NA()"], &["2"], &["3"]],
        &[
            ("=DROP(B1,1)", "#CALC!"),
            ("=DROP(NA(),1)", "#N/A"),
            ("=TREND(A1:A3,B1,5)", "#REF!"),
            ("=LINEST(A1:A3,NA(),NA())", "#REF!"),
            ("=LINEST(1/0,A1:A3,NA())", "#DIV/0!"),
            ("=GROWTH(0,A1:A3,5)", "#NUM!"),
            ("=TREND((A1:A3,A1),A1:A3,5)", "#REF!"),
            ("=MODE.MULT(OFFSET(A1,{0;1},0),4,4)", "#VALUE!"),
            ("=UNIQUE(1/0,NA())", "#DIV/0!"),
            ("=SORT(1/0,NA())", "#DIV/0!"),
            ("=UNIQUE(ABS(MMULT(1/0,1)),NA())", "#DIV/0!"),
            ("=COUNTA(ABS(MMULT(1/0,1)),6)", "2"),
            ("=MMULT(2,LAMBDA(x,x))", "#VALUE!"),
            ("=ISFORMULA(DROP(A1,1))", "#CALC!"),
            ("=FORECAST.ETS.STAT(12,4,-5,2,\"x\",9)", "#VALUE!"),
        ],
    );
}

#[test]
fn array_functions_take_an_argument_of_any_size() {
    assert_spills(&[
        ("=TAKE(Data!A1:B3,,1)", 1, &["1", "2", "3"]),
        ("=DROP(Data!A1:B3,,1)", 1, &["10", "20", "30"]),
        ("=DROP(Data!A1:B3,,)", 2, &["1", "10", "2", "20", "3", "30"]),
        ("=SORT(TAKE(Data!A1:B3,,1),,-1)", 1, &["3", "2", "1"]),
        ("=INDEX(Data!A1:B3,2,)", 2, &["2", "20"]),
        ("=SORT(INDEX(Data!A1:B3,,1),,-1)", 1, &["3", "2", "1"]),
        ("=INDEX(SORT(Data!A1:B3,,-1),1,)", 2, &["3", "30"]),
        // A position just below 0 is 0; a larger one is an error.
        ("=INDEX(Data!A1:B3,2,-0.0000001)", 2, &["2", "20"]),
        ("=INDEX(Data!A1:B3,2,-0.000001)", 1, &["#VALUE!"]),
        ("=SORT(SEQUENCE(Data!A3),,-1)", 1, &["3", "2", "1"]),
        ("=SORT(SEQUENCE(,Data!A3),,-1,TRUE)", 3, &["3", "2", "1"]),
        ("=UNIQUE(SEQUENCE(Data!A2))", 1, &["1", "2"]),
        ("=FILTER(SEQUENCE(Data!A3),{1;0;1})", 1, &["1", "3"]),
        ("=TRANSPOSE(SEQUENCE(Data!A3))", 3, &["1", "2", "3"]),
        ("=SORT(MUNIT(Data!A2))", 2, &["0", "1", "1", "0"]),
        ("=SORT(EXPAND(Data!A1,Data!A2,1,0))", 1, &["0", "1"]),
        (
            "=SORT(WRAPROWS({3,4,1,2},Data!A2))",
            2,
            &["1", "2", "3", "4"],
        ),
        (
            "=SORT(MAKEARRAY(Data!A3,1,LAMBDA(r,c,-r)))",
            1,
            &["-3", "-2", "-1"],
        ),
        (
            "=SORT(FILTERXML(\"<r><a>2</a><a>1</a></r>\",\"//a\"))",
            1,
            &["1", "2"],
        ),
        (
            "=LAMBDA(n,SORT(MAKEARRAY(n,1,LAMBDA(r,c,-r))))(3)",
            1,
            &["-3", "-2", "-1"],
        ),
        ("=LAMBDA(n,SORT(SEQUENCE(n),,-1))(2)", 1, &["2", "1"]),
        ("=SORT(LET(n,Data!A2,SEQUENCE(n)),,-1)", 1, &["2", "1"]),
        (
            "=SORT(REDUCE(0,{2,1},LAMBDA(a,b,VSTACK(a,b))))",
            1,
            &["0", "1", "2"],
        ),
        ("=SORT(IF(Data!A1>0,Data!A1:A3,0),,-1)", 1, &["3", "2", "1"]),
        (
            "=SORT(CHOOSE(Data!A2,Data!B1:B3,Data!A1:A3),,-1)",
            1,
            &["3", "2", "1"],
        ),
        (
            "=SORT(IFS(Data!A1=1,Data!A1:A3,TRUE,0),,-1)",
            1,
            &["3", "2", "1"],
        ),
        ("=UNIQUE(IF(Data!A1>0,{1;1;2},0))", 1, &["1", "2"]),
        (
            "=FILTER(IF(Data!A1>0,Data!A1:B3,0),{0;1;1})",
            2,
            &["2", "20", "3", "30"],
        ),
        (
            "=MAP(IF(Data!A1>0,Data!A1:A3,0),LAMBDA(v,v*2))",
            1,
            &["2", "4", "6"],
        ),
        (
            "=MAP(Data!A1:A2,Data!A1:A5,LAMBDA(a,b,a+b))",
            1,
            &["2", "4", "#N/A", "#N/A", "#N/A"],
        ),
        (
            "=SCAN(0,IF(Data!A1>0,Data!A1:A3,0),LAMBDA(a,v,a+v))",
            1,
            &["1", "3", "6"],
        ),
        (
            "=BYROW(IF(Data!A1>0,Data!A1:B3,0),LAMBDA(r,SUM(r)))",
            1,
            &["11", "22", "33"],
        ),
        (
            "=BYCOL(IF(Data!A1>0,Data!A1:B3,0),LAMBDA(c,SUM(c)))",
            2,
            &["6", "60"],
        ),
        (
            "=FREQUENCY(IF(Data!A1>0,Data!A1:A3,0),IF(Data!A1>0,{1;2},0))",
            1,
            &["1", "1", "1"],
        ),
        (
            "=SORT(VSTACK(IF(Data!A1>0,Data!A1:A3,0),9),,-1)",
            1,
            &["9", "3", "2", "1"],
        ),
        (
            "=SORT(HSTACK(Data!A1:A3,IF(Data!A1>0,Data!B1:B3,0)),,-1)",
            2,
            &["3", "30", "2", "20", "1", "10"],
        ),
        (
            "=SORTBY(IF(Data!A1>0,Data!A1:A3,0),{3;2;1})",
            1,
            &["3", "2", "1"],
        ),
        (
            "=SORT(IF(Data!A1>0,Data!A1:A3,SEQUENCE(1048577)),,-1)",
            1,
            &["3", "2", "1"],
        ),
        ("=SORT(IFERROR(SEQUENCE(1048577),7))", 1, &["7"]),
        ("=SORT(TRIMRANGE(Data!A1:A9),,-1)", 1, &["3", "2", "1"]),
        (
            "=TRANSPOSE(TRIMRANGE(Data!A1:B9))",
            3,
            &["1", "2", "3", "10", "20", "30"],
        ),
        (
            "=MMULT(TRANSPOSE(FILTER(Data!A1:A3,Data!A1:A3>1)),{1;1})",
            1,
            &["5"],
        ),
        ("=MMULT(TOROW(Data!D1:D3,1),{1;1})", 1, &["#VALUE!"]),
        ("=MMULT(TOROW({1,2},1),{1;1})", 1, &["3"]),
        (
            "=MINVERSE(FILTER({1,0;0,2;3,3},{1;1;0}))",
            2,
            &["1", "0", "0", "0.5"],
        ),
        (
            "=ROUND(LINEST(FILTER(Data!A1:A3,Data!A1:A3>1),{1;2}),9)",
            2,
            &["1", "1"],
        ),
        (
            "=TREND(FILTER(Data!A1:A3,Data!A1:A3>1),{1;2})",
            1,
            &["2", "3"],
        ),
        (
            "=SORT(DROP(GROUPBY({\"a\";\"b\"},{1;2},SUM),,1),,-1)",
            1,
            &["3", "2", "1"],
        ),
        ("=SORT(SEQUENCE(1048577))", 1, &["#VALUE!"]),
        ("=SEQUENCE(0)", 1, &["#CALC!"]),
        ("=TAKE(Data!A1:B3,0)", 1, &["#CALC!"]),
        ("=DROP(Data!A1:B3,0)", 2, &["1", "10", "2", "20", "3", "30"]),
        ("=DROP(Data!A1:B3,3)", 1, &["#CALC!"]),
    ]);
}

/// A list may stand in a row or a column for both functions, and an entry may
/// count from the end. The rules come from results recorded in Excel
/// 16.0.20625 over a sheet of five rows.
#[test]
fn chosen_rows_and_columns_can_be_a_list() {
    assert_spills(&[
        (
            "=CHOOSEROWS(Data!A1:B3,{1;3})",
            2,
            &["1", "10", "3", "30", ""],
        ),
        ("=SUM(CHOOSEROWS(Data!A1:B3,{1,3}))", 1, &["44"]),
        ("=SUM(CHOOSEROWS(Data!A:B,{1;3}))", 1, &["44"]),
        ("=SUM(CHOOSEROWS(Data!A1:B3,{1;-1}))", 1, &["44"]),
        (
            "=CHOOSECOLS(Data!A1:B3,{2,1})",
            2,
            &["10", "1", "20", "2", "30", "3", ""],
        ),
        ("=SUM(CHOOSECOLS(Data!A1:B3,{2;1}))", 1, &["66"]),
        ("=SUM(CHOOSEROWS(Data!A1:B3,{1,2;3,1}))", 1, &["#VALUE!"]),
        ("=SUM(CHOOSEROWS(Data!A1:B3,{1;9}))", 1, &["#VALUE!"]),
        ("=CHOOSECOLS(Data!A1:B3,{1,2;2,1})", 1, &["#VALUE!"]),
        // The first entry of a list that is wrong decides, and 9 is.
        ("=CHOOSEROWS(Data!A1:B3,{9,#N/A})", 1, &["#VALUE!"]),
        ("=CHOOSEROWS(Data!A1:B3,{#N/A,0})", 1, &["#N/A"]),
        ("=CHOOSEROWS(Data!A1:B3,9,#N/A)", 1, &["#N/A"]),
        // A written list of one entry is a list, where only numbers count.
        ("=SUM(CHOOSECOLS(Data!A1:B3,TRUE))", 1, &["6"]),
        ("=SUM(CHOOSECOLS(Data!A1:B3,{TRUE}))", 1, &["#VALUE!"]),
        ("=SUM(CHOOSECOLS(Data!A1:B3,1,{TRUE}))", 1, &["#VALUE!"]),
        // The formula tells a million rows, but the failed list is one entry.
        (
            "=CHOOSEROWS(Data!A1:B3,IFERROR(SEQUENCE(1048576,1,NA()),1))",
            2,
            &["1", "10", "", ""],
        ),
        ("=CHOOSEROWS(Data!B1:B3,Data!A2:A3)", 1, &["20", "30", ""]),
        (
            "=CHOOSEROWS(Data!B1:B3,SEQUENCE(2,,3,-1),1)",
            1,
            &["30", "20", "10", ""],
        ),
    ]);
}

/// An operator gives `#N/A` outside the smaller of its two arrays and doesn't
/// look at what the larger one holds there; a function does.
#[test]
fn operators_give_na_outside_the_smaller_array() {
    assert_spills(&[
        ("={1,2,\"a\"}*{1,2}", 3, &["1", "4", "#N/A"]),
        ("={1,2}*{1,2,\"a\"}", 3, &["1", "4", "#N/A"]),
        ("={1,2,#DIV/0!}&{1,2}", 3, &["11", "22", "#N/A"]),
        ("={1,2,#DIV/0!}={1,2}", 3, &["TRUE", "TRUE", "#N/A"]),
        ("=ERROR.TYPE({1,2,\"a\"}*{1,2})", 3, &["#N/A", "#N/A", "7"]),
        ("=ROUND({1,2,#DIV/0!},{1,2})", 3, &["1", "2", "#DIV/0!"]),
        ("=IF({1,1,#DIV/0!},{1,2})", 3, &["1", "2", "#DIV/0!"]),
        ("=NA()*\"a\"", 1, &["#N/A"]),
        ("=\"a\"*NA()", 1, &["#VALUE!"]),
    ]);
}

#[test]
fn an_error_in_an_argument_comes_before_a_spill_past_the_last_column() {
    assert_spills(&[
        ("=SEQUENCE(1,20000)", 1, &["#SPILL!"]),
        ("=SEQUENCE(1,20000,NA())", 1, &["#N/A"]),
        ("=SEQUENCE(1,20000,\"a\")", 1, &["#VALUE!"]),
        ("=IFERROR(SEQUENCE(1,20000,NA()),5)", 1, &["5"]),
        // The formula tells three cells, but the failed argument is one value.
        ("=IFERROR(SEQUENCE(3,1,NA()),5)", 1, &["5", ""]),
        ("=IF(SEQUENCE(3,1,NA()),1,2)", 1, &["#N/A", ""]),
        ("=ISERROR(SEQUENCE(3,1,NA()))", 1, &["TRUE", ""]),
        ("=TRANSPOSE(IFERROR(SEQUENCE(3,1,NA()),5))", 2, &["5", ""]),
        ("=IFERROR(SEQUENCE(1,20000),5)", 1, &["#SPILL!"]),
        ("=SEQUENCE(1,20000)*NA()", 1, &["#SPILL!"]),
        ("=TAKE(SEQUENCE(1,20000),1,3)", 3, &["1", "2", "3"]),
    ]);
}

/// A sheet's empty rows below its data change no result, whether it stores each
/// cell or has Excel's full size and pages.
#[test]
fn whole_columns_give_the_same_on_a_short_and_on_a_full_sheet() {
    const COLUMNS: usize = 8;
    const LAST_ROW: usize = 2999;
    let cases = [
        // The empty cell is one of the values.
        ("=ROWS(UNIQUE(Data!A:A))", "6"),
        ("=SUM(UNIQUE(Data!A:A))", "91"),
        ("=INDEX(SORT(Data!A:A),4)", "42"),
        ("=INDEX(SORT(Data!A:A,1,-1),1)", "43"),
        ("=SUM(FILTER(Data!A:B,Data!A:A<>\"\"))", "151"),
        ("=SUM(VLOOKUP({3;1},Data!A:B,2,FALSE))", "40"),
        (
            "=SUM(IFERROR(VLOOKUP(Data!A1:A1048576,Data!A:B,2,FALSE),0))",
            "60",
        ),
        ("=SUM(CHOOSEROWS(Data!A:B,1,3))", "44"),
        ("=SUM(BYCOL(Data!A:B,LAMBDA(c,MAX(c))))", "73"),
        ("=SUM(TOCOL(Data!A:A,1))", "91"),
        ("=MAX(IF(Data!A:A<>\"\",ROW(Data!A:A)))", "3001"),
        ("=COUNTA(Data!A:B+0)", "2097152"),
        ("=COUNTBLANK(Data!A:A)", "1048571"),
        (
            "=ROWS(FILTER(Data!A5:A1048576,Data!A5:A1048576<>\"\"))",
            "2",
        ),
        ("=SUM(--ISBLANK(SORT(Data!A:A)))", "1048571"),
        ("=SUM(TOROW(Data!A:A))", "91"),
        // More cells than 32 bits can count.
        ("=SUM(Data!A:A*TRANSPOSE(Data!A:A))", "#NUM!"),
        // Wider than a sheet.
        ("=TOROW(Data!A:A)", "#SPILL!"),
        ("=WRAPCOLS(Data!A:A,4)", "#SPILL!"),
        // A column without any cell isn't one empty cell.
        ("=SLOPE(Data!G:G,Data!G:G)", "#DIV/0!"),
        ("=ROWS(UNIQUE(Data!G:G))", "1"),
    ];

    for rows in [4000, 1_048_576] {
        let mut store = CellStore::new();
        let report = store.add_sheet(2, cases.len());
        let data = store.add_sheet(COLUMNS, rows);
        store.set_sheet_name(report, "report", "Report");
        store.set_sheet_name(data, "data", "Data");
        write_cells(&mut store, data, DATA);
        // Spills into the last two rows with content.
        store.set_formula(data, LAST_ROW, 0, "=SEQUENCE(2,1,42)", 0);
        store.commit_sources();

        let mismatches = formula_mismatches(&mut store, report, 0, &cases);
        assert!(
            mismatches.is_empty(),
            "{rows} rows:\n{}",
            mismatches.join("\n")
        );
    }
}
