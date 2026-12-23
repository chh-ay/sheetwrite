//! Reshape, regression and matrix results checked against Excel.

use super::*;

/// The TOCOL, TOROW, WRAPROWS, WRAPCOLS, EXPAND, HSTACK, VSTACK and SORTBY
/// examples, their documented errors, and results read by other functions.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn reshape_functions() {
    let names = r#"{"Ben";"Peter";"Mary";"Sam";"John";"Hillary";"Jenny";"James";"Agnes";"Harry""#;
    let tocol = format!("{names};\"Felicity\";\"Joe\"}}");
    // Excel keeps a blank source cell blank inside the array: ARRAYTOTEXT
    // writes nothing for it and ISBLANK is TRUE (verified in Excel 16.0.20625).
    let tocol_blanks = format!("{names};;}}");
    let tocol_skip = format!("{names}}}");
    let by_column =
        r#"{"Ben";"John";"Agnes";"Peter";"Hillary";"Harry";"Mary";"Jenny";"Sam";"James"}"#;
    let by_row = by_column.replace(';', ",");
    assert_results_on(
        &[
            &["Ben", "Peter", "Mary", "Sam", "Ben", "Peter", "Mary", "Sam"],
            &[
                "John", "Hillary", "Jenny", "James", "John", "Hillary", "Jenny", "James",
            ],
            &["Agnes", "Harry", "Felicity", "Joe", "Agnes", "Harry"],
        ],
        &[
            ("=ARRAYTOTEXT(TOCOL(A1:D3),1)", tocol.as_str()),
            ("=ARRAYTOTEXT(TOCOL(E1:H3),1)", tocol_blanks.as_str()),
            ("=ARRAYTOTEXT(TOCOL(E1:H3,1),1)", tocol_skip.as_str()),
            ("=ARRAYTOTEXT(TOCOL(E1:H3,1,TRUE),1)", by_column),
            ("=ARRAYTOTEXT(TOROW(E1:H3,1,TRUE),1)", by_row.as_str()),
            ("=ISBLANK(INDEX(TOCOL(E1:H3),12,1))", "TRUE"),
            ("=ISBLANK(INDEX(HSTACK(G3,A1),1,1))", "TRUE"),
            ("=ISBLANK(INDEX(VSTACK(H3),1,1))", "TRUE"),
            ("=ISBLANK(INDEX(EXPAND(A1,2,1,H3),2,1))", "TRUE"),
            ("=ARRAYTOTEXT(HSTACK(G3,A1),1)", r#"{,"Ben"}"#),
        ],
    );
    assert_results_on(
        &[
            &["A", "B", "C", "D", "E", "F", "G"],
            &["1", "2", "A", "B", "X", "Y", ""],
            &["3", "4", "C", "D", "", "", ""],
            &["5", "6", "", "", "", "", ""],
            &["A", "B", "C", "", "AA", "BB", "CC"],
            &["D", "E", "F", "", "DD", "EE", "FF"],
            &["1", "2", "A", "B", "C", "=1/0"],
            &["3", "4", "D", "E", "F"],
            &["5", "6"],
        ],
        &[
            (
                "=ARRAYTOTEXT(WRAPROWS(A1:G1,3),1)",
                r#"{"A","B","C";"D","E","F";"G",#N/A,#N/A}"#,
            ),
            (
                "=ARRAYTOTEXT(WRAPROWS(A1:G1,3,\"x\"),1)",
                r#"{"A","B","C";"D","E","F";"G","x","x"}"#,
            ),
            (
                "=ARRAYTOTEXT(WRAPCOLS(A1:G1,3,\"x\"),1)",
                r#"{"A","D","G";"B","E","x";"C","F","x"}"#,
            ),
            ("=ARRAYTOTEXT(WRAPROWS(A1:C1,5),1)", r#"{"A","B","C"}"#),
            (
                "=ARRAYTOTEXT(EXPAND(A3:B4,3,3),1)",
                "{3,4,#N/A;5,6,#N/A;#N/A,#N/A,#N/A}",
            ),
            (
                "=ARRAYTOTEXT(EXPAND(A3,3,3,\"-\"),1)",
                r#"{3,"-","-";"-","-","-";"-","-","-"}"#,
            ),
            ("=ARRAYTOTEXT(EXPAND(A3:B4,,3),1)", "{3,4,#N/A;5,6,#N/A}"),
            ("=ARRAYTOTEXT(EXPAND(A3:B4,G3,G3),1)", "{3,4;5,6}"),
            (
                "=ARRAYTOTEXT(HSTACK(A5:C6,E5:G6),1)",
                r#"{"A","B","C","AA","BB","CC";"D","E","F","DD","EE","FF"}"#,
            ),
            (
                "=ARRAYTOTEXT(HSTACK(A2:B4,C2:D3,E2:F2),1)",
                r#"{1,2,"A","B","X","Y";3,4,"C","D",#N/A,#N/A;5,6,#N/A,#N/A,#N/A,#N/A}"#,
            ),
            (
                "=ARRAYTOTEXT(VSTACK(A5:C6,E5:G6),1)",
                r#"{"A","B","C";"D","E","F";"AA","BB","CC";"DD","EE","FF"}"#,
            ),
            (
                "=ARRAYTOTEXT(VSTACK(A2:B4,C2:D3,E2:F2),1)",
                r#"{1,2;3,4;5,6;"A","B";"C","D";"X","Y"}"#,
            ),
            (
                "=ARRAYTOTEXT(VSTACK(A7:B9,C7:E8,F7),1)",
                r#"{1,2,#N/A;3,4,#N/A;5,6,#N/A;"A","B","C";"D","E","F";#DIV/0!,#N/A,#N/A}"#,
            ),
            ("=ARRAYTOTEXT(HSTACK(1,\"two\"),1)", r#"{1,"two"}"#),
            ("=WRAPROWS(A3:B4,2)", "#VALUE!"),
            ("=WRAPCOLS(A3:B4,2)", "#VALUE!"),
            ("=WRAPROWS(A3:A4,0)", "#NUM!"),
            ("=WRAPCOLS(A3:A4,-1)", "#NUM!"),
            ("=WRAPROWS(A3:A4,\"two\")", "#VALUE!"),
            ("=EXPAND(A3:B4,1)", "#VALUE!"),
            ("=EXPAND(A3:B4,2,1)", "#VALUE!"),
            ("=EXPAND(A3:B4,2000000,2)", "#NUM!"),
            ("=TOCOL(A3:B4,4)", "#VALUE!"),
            ("=TOROW(A3:B4,-1)", "#VALUE!"),
            ("=TOCOL(E3:F3,1)", "#CALC!"),
            ("=TOCOL()", "#VALUE!"),
            ("=WRAPROWS(A3:A4)", "#VALUE!"),
            ("=EXPAND(A3:B4)", "#VALUE!"),
            ("=HSTACK()", "#VALUE!"),
            ("=SUM(TOCOL(A3:B4))", "18"),
            ("=SUM(EXPAND(A3:B4,3,3,1))", "23"),
            ("=SUM(HSTACK(A3:B4,A3:B4))", "36"),
            ("=ARRAYTOTEXT(VSTACK(B4,A3)+0,1)", "{6;3}"),
            ("=ARRAYTOTEXT(TRANSPOSE(TOCOL(A3:B4)),1)", "{3,4,5,6}"),
            (
                "=ARRAYTOTEXT(TAKE(VSTACK(A3:B4,A3:B4),3),1)",
                "{3,4;5,6;3,4}",
            ),
            (
                "=ARRAYTOTEXT(TOROW(HSTACK(A3:A4,B3:B4),0,TRUE),1)",
                "{3,5,4,6}",
            ),
        ],
    );
    // https://support.microsoft.com/en-us/office/sortby-function-cd2d7a62-1b93-435c-b561-d6a35134f28f
    assert_results_on(
        &[
            &["Tom", "East", "30", "", "x", "y", "z"],
            &["Amy", "West", "20", "", "1", "3", "2"],
            &["Sal", "East", "20"],
            &["Bob", "West", "30"],
            &["Eve", "East", "10"],
        ],
        &[
            (
                "=ARRAYTOTEXT(SORTBY(A1:A5,C1:C5),1)",
                r#"{"Eve";"Amy";"Sal";"Tom";"Bob"}"#,
            ),
            (
                "=ARRAYTOTEXT(SORTBY(A1:C5,B1:B5,1,C1:C5,-1),1)",
                r#"{"Tom","East",30;"Sal","East",20;"Eve","East",10;"Bob","West",30;"Amy","West",20}"#,
            ),
            ("=ARRAYTOTEXT(SORTBY(E1:G1,E2:G2,-1),1)", r#"{"y","z","x"}"#),
            ("=SORTBY(A1:A5,C1:C4)", "#VALUE!"),
            ("=SORTBY(A1:A5,C1:C5,2)", "#VALUE!"),
            ("=SORTBY(A1:A5,C1:C5,1,E1:G1)", "#VALUE!"),
        ],
    );
}

/// The LINEST, LOGEST, TREND, GROWTH, FREQUENCY, PROB, MODE.MULT examples,
/// collinear and horizontal inputs, domains and the size limits, and the
/// legacy names that read like their successors.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn regression_functions() {
    assert_results_on(
        &[
            &["1", "0", "6", "1", "3", "1", "2", "6", "1", "0"],
            &["9", "4", "12", "2", "5", "2", "4", "48", "2", "1"],
            &["5", "2", "24", "3", "7", "3", "6", "24", "3", "0"],
            &["7", "3", "48", "4", "9", "4", "8", "192", "4", "1"],
        ],
        &[
            ("=INDEX(LINEST(A1:A4,B1:B4,,FALSE),1,1)", "~2.000000000000"),
            ("=INDEX(LINEST(A1:A4,B1:B4,,FALSE),1,2)", "~1.000000000000"),
            ("=SUMXMY2(TREND(A1:A4,B1:B4,B1:B4),{1;9;5;7})<1E-24", "TRUE"),
            // LOGEST fits y=b*m^x; GROWTH evaluates the same curve.
            ("=INDEX(LOGEST(C1:C4,D1:D4,TRUE,TRUE),1,1)", "~2.000000000000"),
            ("=INDEX(LOGEST(C1:C4,D1:D4,TRUE,TRUE),1,2)", "~3.000000000000"),
            ("=SUMXMY2(GROWTH(C1:C4,D1:D4,D1:D4),{6;12;24;48})<1E-20", "TRUE"),
            ("=INDEX(LINEST(D1:D4,,FALSE,TRUE),1,1)", "~1.000000000000"),
            ("=INDEX(LINEST(D1:D4,,FALSE,TRUE),1,2)", "0"),
            ("=INDEX(LINEST(D1:D4,,FALSE,TRUE),2,2)", "#N/A"),
            ("=INDEX(LINEST(D1:D4,,FALSE,TRUE),4,2)", "3"),
            ("=INDEX(LOGEST(C1:C4,D1:D4,FALSE,TRUE),1,1)", "~2.884499140615"),
            ("=INDEX(LOGEST(C1:C4,D1:D4,FALSE,TRUE),1,2)", "1"),
            // LINEST documents zero coefficients and errors for redundant
            // columns.
            ("=INDEX(LINEST(E1:E4,F1:G4,TRUE,TRUE),1,1)", "0"),
            ("=INDEX(LINEST(E1:E4,F1:G4,TRUE,TRUE),2,1)", "0"),
            ("=INDEX(LINEST(E1:E4,F1:G4,TRUE,TRUE),1,2)", "~2.000000000000"),
            ("=INDEX(LINEST(E1:E4,F1:G4,TRUE,TRUE),4,2)", "2"),
            (
                "=SUMXMY2(TREND(TRANSPOSE(E1:E4),TRANSPOSE(F1:G4),TRANSPOSE(F1:G4)),{3,5,7,9})<1E-24",
                "TRUE",
            ),
            // The LOGEST model with two predictors is b*m1^x1*m2^x2.
            ("=SUMXMY2(LOGEST(H1:H4,I1:J4),{4,2,3})<1E-24", "TRUE"),
            ("=SUMXMY2(GROWTH(H1:H4,I1:J4,I1:J4),{6;48;24;192})<1E-20", "TRUE"),
            // A two-dimensional range is one predictor when both shapes agree.
            ("=SUMXMY2(TREND(I1:J4,I1:J4),{1,0;2,1;3,0;4,1})<1E-24", "TRUE"),
        ],
    );
    // Microsoft LINEST example 3 publishes the first column of all five rows.
    assert_results_on(
        &[
            &["2310", "2", "2", "20", "142000"],
            &["2333", "2", "2", "12", "144000"],
            &["2356", "3", "1.5", "33", "151000"],
            &["2379", "3", "2", "43", "150000"],
            &["2402", "2", "3", "53", "139000"],
            &["2425", "4", "2", "23", "169000"],
            &["2448", "2", "1.5", "99", "126000"],
            &["2471", "2", "2", "34", "142900"],
            &["2494", "3", "3", "23", "163000"],
            &["2517", "4", "4", "55", "169000"],
            &["2540", "2", "3", "22", "149000"],
        ],
        &[
            (
                "=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),1,1)",
                "~-234.237165",
            ),
            ("=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),2,1)", "~13.2680115"),
            (
                "=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),3,1)",
                "~0.996747993",
            ),
            ("=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),4,1)", "~459.753674"),
            ("=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),5,1)", "~1732393319"),
            ("=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),4,2)", "6"),
            ("=INDEX(LINEST(E1:E11,A1:D11,TRUE,TRUE),3,3)", "#N/A"),
        ],
    );
    // https://support.microsoft.com/en-us/office/frequency-function-44e3be2b-eca0-42cd-a3f7-fd9ea898fdb9
    // https://support.microsoft.com/en-us/office/prob-function-9ac30561-c81c-4259-8253-34f0a238fc49
    // https://support.microsoft.com/en-us/office/mode-mult-function-50fd9464-b2ba-4191-b57a-39446689ae8c
    assert_results_on(
        &[
            &["79", "70", "0", "0.2", "1", "7", "1", "", "13", "1", "2"],
            &[
                "85", "79", "1", "0.3", "2", "8", "'1", "", "12", "2", "ignored",
            ],
            &["78", "89", "2", "0.1", "3", "9", "2", "", "11", "3"],
            &["85", "", "3", "0.4", "4", "", "2", "", "8", "4"],
            &["50", "", "", "", "3", "", "", "", "4"],
            &["81", "", "", "", "2", "", "", "", "3"],
            &["95", "", "", "", "1", "", "", "", "2"],
            &["88", "", "", "", "2", "", "", "", "1"],
            &["97", "", "", "", "3", "", "", "", "1"],
            &["", "", "", "", "5", "", "", "", "1"],
            &["", "", "", "", "6"],
            &["", "", "", "", "1"],
        ],
        &[
            ("=ARRAYTOTEXT(FREQUENCY(A1:A9,B1:B3),1)", "{1;2;4;2}"),
            ("=PROB(C1:C4,D1:D4,2)", "~0.100000000000"),
            ("=PROB(C1:C4,D1:D4,1,3)", "~0.800000000000"),
            ("=RANK(85,A1:A9)", "4"),
            ("=PERCENTILE(C1:C4,0.5)", "~1.500000000000"),
            ("=QUARTILE(C1:C4,2)", "~1.500000000000"),
            ("=PERCENTRANK(C1:C4,1)", "~0.333000000000"),
            // Text in the bins is skipped.
            ("=ARRAYTOTEXT(FREQUENCY(J1:J4,K1:K3),1)", "{2;2}"),
            ("=ARRAYTOTEXT(MODE.MULT(E1:E12),1)", "{1;2;3}"),
            ("=MODE.MULT(F1:F3)", "#N/A"),
            // TRUE and "1" don't count, typed or in a cell.
            ("=MODE.MULT(1,\"1\",TRUE,2)", "#N/A"),
            ("=MODE.MULT(G1:G4)", "2"),
            ("=MODE.MULT(E1:E3,1/0)", "#DIV/0!"),
            ("=MODE.MULT(0,-0,5)", "0"),
            ("=PERCENTILE(I1:I10,0.3)=PERCENTILE.INC(I1:I10,0.3)", "TRUE"),
            ("=QUARTILE(I1:I10,3)=QUARTILE.INC(I1:I10,3)", "TRUE"),
            ("=QUARTILE(I1:I10,5)", "#NUM!"),
            ("=QUARTILE.INC(I1:I10,5)", "#NUM!"),
            ("=RANK(8,I1:I10,1)=RANK.EQ(8,I1:I10,1)", "TRUE"),
            ("=RANK(1,I1:I10)=RANK.EQ(1,I1:I10)", "TRUE"),
            ("=PERCENTRANK(I1:I10,5)=PERCENTRANK.INC(I1:I10,5)", "TRUE"),
        ],
    );
    assert_results_on(
        &[&["1", "1", "0.2"], &["0", "2", "0.3"], &["3", "3", "0.4"]],
        &[
            ("=LOGEST(A1:A3,B1:B3)", "#NUM!"),
            ("=GROWTH(A1:A3,B1:B3)", "#NUM!"),
            ("=LINEST(A1:A3,B1:B2)", "#REF!"),
            ("=PROB(A1:A3,C1:C2,1)", "#N/A"),
            ("=PROB(A1:A3,C1:C3,1)", "#NUM!"),
            ("=RANK(8,A1:A3)", "#N/A"),
            ("=PERCENTILE(A1:A3,2)", "#NUM!"),
            ("=FREQUENCY(A1:A3,SEQUENCE(1048576))", "#NUM!"),
            ("=LINEST(SEQUENCE(300000))", "#NUM!"),
            ("=ROWS(TREND(B1:B3,B1:B3,SEQUENCE(1048576)))", "1048576"),
            ("=TREND(B1:B3,B1:B3,SEQUENCE(1048577))", "#VALUE!"),
        ],
    );
    assert_results_on(
        &[
            &["1", "0"],
            &["9", "4"],
            &["5", "2", "text"],
            &["7", "3"],
            &[""],
        ],
        &[
            ("=LINEST(A1:A5,B1:B5)", "#VALUE!"),
            ("=TREND(A1:A4,B1:B4,C1:C4)", "#VALUE!"),
            ("=LOGEST(A1:A4,C1:C4)", "#VALUE!"),
        ],
    );
}

/// The MDETERM, MINVERSE, MMULT and MUNIT examples, singular and
/// non-square matrices, text and blank cells, and the size limit.
#[test]
fn matrix_functions() {
    assert_results_on(
        &[&["1", "3", "", "", "3"], &["7", "2", "", ""]],
        &[
            ("=MDETERM({1,3,8,5;1,3,6,1;1,1,1,0;7,3,10,2})", "~88.000000000"),
            ("=MDETERM({3,6,1;1,1,0;3,10,2})", "~1.000000000"),
            ("=MDETERM({3,6;1,1})", "~-3.000000000"),
            ("=MDETERM({1,3,8,5;1,3,6,1})", "#VALUE!"),
            ("=MDETERM({1,2;2,4})", "~0.000000000"),
            ("=MDETERM({1,\"text\";1,1})", "#VALUE!"),
            ("=MDETERM(MUNIT(3))", "~1.000000000"),
            // A single number is a 1×1 array.
            ("=MDETERM(5)", "5"),
            ("=MAP(3,LAMBDA(a,a+1))", "4"),
            ("=BYROW(3,LAMBDA(r,SUM(r)))", "3"),
            ("=BYCOL(3,LAMBDA(c,SUM(c)))", "3"),
            ("=REDUCE(1,5,LAMBDA(a,b,a+b))", "6"),
            ("=SCAN(1,5,LAMBDA(a,b,a+b))", "6"),
            // REDUCE's accumulator can be an array of any size, and an error
            // is passed on as a value.
            ("=ROWS(REDUCE(1,{1,2,3},LAMBDA(a,b,SEQUENCE(b))))", "3"),
            ("=SUM(REDUCE(1,{1,2,3},LAMBDA(a,b,SEQUENCE(b))))", "6"),
            ("=REDUCE(0,{1,2},LAMBDA(a,b,IF(b=1,{1,2},SUM(a)+b)))", "5"),
            ("=ROWS(REDUCE(0,SEQUENCE(5),LAMBDA(a,b,VSTACK(a,b))))", "6"),
            ("=SUM(REDUCE({1,2},{1,2},LAMBDA(a,b,a+b)))", "9"),
            ("=REDUCE(0,{1,2},LAMBDA(a,b,IF(b=1,1/0,5)))", "5"),
            ("=REDUCE(0,{1,2},LAMBDA(a,b,IFERROR(a,7)+b))", "3"),
            ("=REDUCE(1/0,{1,2},LAMBDA(a,b,b))", "2"),
            ("=REDUCE(,{1,2},LAMBDA(a,b,ISOMITTED(a)))", "FALSE"),
            ("=SCAN(0,{1,2},LAMBDA(a,b,{1,2}))", "#CALC!"),
            ("=SUMXMY2(MINVERSE({4,-1;2,0}),{0,0.5;-1,2})<1E-18", "TRUE"),
            (
                "=SUMXMY2(MINVERSE({1,2,1;3,4,-1;0,2,0}),{0.25,0.25,-0.75;0,0,0.5;0.75,-0.25,-0.25})<1E-18",
                "TRUE",
            ),
            ("=MINVERSE({1,2;2,4})", "#NUM!"),
            ("=MINVERSE({1,3,8;1,3,6})", "#VALUE!"),
            ("=ARRAYTOTEXT(MMULT(A1:B2,{2,0;0,2}),1)", "{2,6;14,4}"),
            ("=ARRAYTOTEXT(MUNIT(3),1)", "{1,0,0;0,1,0;0,0,1}"),
            ("=ARRAYTOTEXT(MMULT({1,2,3},MUNIT(3)),1)", "{1,2,3}"),
            ("=ARRAYTOTEXT(MUNIT(E1),1)", "{1,0,0;0,1,0;0,0,1}"),
            ("=MMULT(A1:B2,{1,2,3})", "#VALUE!"),
            ("=MMULT(A1:B2,C1:D2)", "#VALUE!"),
            ("=MUNIT(0)", "#VALUE!"),
            ("=MUNIT(2000)", "#NUM!"),
            (
                "=SUM(MMULT(SEQUENCE(1000,1000,1,0),SEQUENCE(1000,1000,1,0)))",
                "1000000000",
            ),
            ("=MDETERM(MUNIT(1000))", "1"),
            ("=MDETERM(MUNIT(1000)*2)=2^1000", "TRUE"),
            ("=SUM(MINVERSE(MUNIT(1000)))", "1000"),
        ],
    );
}

/// A formula past its work budget is `#NUM!` whatever stands around the part
/// that was too much. Only that formula: another one reads its error as any
/// other, and has a budget of its own.
#[test]
fn a_formula_past_its_work_budget_is_an_error_as_a_whole() {
    // A product of this size costs a little more than half of the budget, and
    // its argument's error keeps the test from calculating it.
    let product = "MMULT(SEQUENCE(1024,1024,NA()),SEQUENCE(1024,1024))";
    let once = format!("=IFERROR(SUM({product}),7)");
    let twice = format!("=IFERROR(SUM({product}),7)+IFERROR(SUM({product}),7)");
    let counted = format!("=COUNT({product})+COUNT({product})");
    assert_results_on(
        &[&[&twice]],
        &[
            (once.as_str(), "7"),
            (&twice, "#NUM!"),
            (&counted, "#NUM!"),
            ("=IFERROR(A1,5)", "5"),
        ],
    );
}

/// GROUPBY and PIVOTBY as Excel lays them out: a blank, 0 and
/// FALSE are three keys (the blank last, however the keys sort), headers show
/// only for `field_headers` 2 or 3, totals are the grand total alone unless
/// `total_depth` asks for subtotals (then `Grand Total`, and a subtotal's
/// remaining labels empty), and PIVOTBY leaves a row and column with no
/// sources rows in common empty. Each expected text is Excel's ARRAYTOTEXT.
#[test]
fn group_and_pivot_keys_headers_and_totals_follow_excel() {
    // Key, Sub (twice, for two column fields side by side) and Val. Excel
    // gives the same with HSTACK, which keeps a blank as a blank.
    let data: &[&[&str]] = &[
        &["Key", "Sub", "Sub", "Val"],
        &["b", "x", "x", "1"],
        &["a", "y", "y", "2"],
        &["0", "x", "x", "3"],
        &["=FALSE", "y", "y", "4"],
        &["", "x", "x", "5"],
        &["a", "x", "x", "6"],
        &["0", "y", "y", "7"],
        &["=TRUE", "x", "x", "8"],
    ];
    let cases: Vec<(String, &str)> = [
        ("GROUPBY(A2:A9,D2:D9,SUM)", r#"{0,10;"a",8;"b",1;FALSE,4;TRUE,8;,5;"Total",36}"#),
        ("GROUPBY(A2:A9,D2:D9,SUM,2)", r#"{"Row Field 1","Value 1";0,10;"a",8;"b",1;FALSE,4;TRUE,8;,5;"Total",36}"#),
        ("GROUPBY(A1:A9,D1:D9,SUM,3)", r#"{"Key","Val";0,10;"a",8;"b",1;FALSE,4;TRUE,8;,5;"Total",36}"#),
        ("GROUPBY(A2:A9,D2:D9,SUM,,0)", r#"{0,10;"a",8;"b",1;FALSE,4;TRUE,8;,5}"#),
        ("GROUPBY(A2:A9,D2:D9,SUM,,-1)", r#"{"Total",36;0,10;"a",8;"b",1;FALSE,4;TRUE,8;,5}"#),
        ("GROUPBY(A2:A9,D2:D9,SUM,,,-1)", r#"{TRUE,8;FALSE,4;"b",1;"a",8;0,10;,5;"Total",36}"#),
        ("GROUPBY(A2:A9,D2:D9,SUM,,,2)", r#"{"b",1;FALSE,4;,5;"a",8;TRUE,8;0,10;"Total",36}"#),
        ("GROUPBY(A2:A9,D2:D9,SUM,,,,D2:D9>3)", r#"{0,7;"a",6;FALSE,4;TRUE,8;,5;"Total",30}"#),
        ("GROUPBY(A2:B9,D2:D9,SUM)", r#"{0,"x",3;0,"y",7;"a","x",6;"a","y",2;"b","x",1;FALSE,"y",4;TRUE,"x",8;,"x",5;"Total","",36}"#),
        ("GROUPBY(A2:B9,D2:D9,SUM,,2)", r#"{0,"x",3;0,"y",7;0,"",10;"a","x",6;"a","y",2;"a","",8;"b","x",1;"b","",1;FALSE,"y",4;FALSE,"",4;TRUE,"x",8;TRUE,"",8;,"x",5;,"",5;"Grand Total","",36}"#),
        ("GROUPBY(A2:B9,D2:D9,SUM,,-2)", r#"{"Grand Total","",36;0,"",10;0,"x",3;0,"y",7;"a","",8;"a","x",6;"a","y",2;"b","",1;"b","x",1;FALSE,"",4;FALSE,"y",4;TRUE,"",8;TRUE,"x",8;,"",5;,"x",5}"#),
        ("PIVOTBY(A2:A9,B2:B9,D2:D9,SUM)", r#"{"","x","y","Total";0,3,7,10;"a",6,2,8;"b",1,"",1;FALSE,"",4,4;TRUE,8,"",8;,5,"",5;"Total",23,13,36}"#),
        ("PIVOTBY(A2:A9,B2:B9,D2:D9,COUNT)", r#"{"","x","y","Total";0,1,1,2;"a",1,1,2;"b",1,"",1;FALSE,"",1,1;TRUE,1,"",1;,1,"",1;"Total",5,3,8}"#),
        ("PIVOTBY(A1:A9,B1:B9,D1:D9,SUM,3)", r#"{"","Sub","","";"","x","y","Total";"Key","Val","Val","Val";0,3,7,10;"a",6,2,8;"b",1,"",1;FALSE,"",4,4;TRUE,8,"",8;,5,"",5;"Total",23,13,36}"#),
        ("PIVOTBY(A2:A9,B2:B9,D2:D9,SUM,2)", r#"{"","Column Field 1","","";"","x","y","Total";"Row Field 1","Value 1","Value 1","Value 1";0,3,7,10;"a",6,2,8;"b",1,"",1;FALSE,"",4,4;TRUE,8,"",8;,5,"",5;"Total",23,13,36}"#),
        ("PIVOTBY(A2:A9,B2:C9,D2:D9,SUM,,,,2)", r#"{"","x","x","y","y","Grand Total";"","x","","y","","";0,3,3,7,7,10;"a",6,6,2,2,8;"b",1,1,"","",1;FALSE,"","",4,4,4;TRUE,8,8,"","",8;,5,5,"","",5;"Total",23,23,13,13,36}"#),
    ]
    .into_iter()
    .map(|(call, expected)| (format!("=ARRAYTOTEXT({call},1)"), expected))
    .collect();
    assert_results_on(data, &cases);
}
