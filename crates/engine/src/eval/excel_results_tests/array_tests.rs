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
            ("=ROWS(HSTACK(SUM,MAX))", "1"),
            ("=COLUMNS(HSTACK(SUM,MAX))", "2"),
            ("=ARRAYTOTEXT(HSTACK(SUM,MAX),1)", "{#CALC!,#CALC!}"),
            ("=ARRAYTOTEXT(HSTACK(NoSuchName,1),1)", "#NAME?"),
            ("=ARRAYTOTEXT(EXPAND(A3:B4,,3),1)", "{3,4,#N/A;5,6,#N/A}"),
            ("=ARRAYTOTEXT(EXPAND(A3:B4,G3,G3),1)", "#VALUE!"),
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
            // Typed TRUE and "1" count as 1; a text "1" in a cell does not.
            ("=MODE.MULT(1,\"1\",TRUE,2)", "1"),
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

/// `filter_array` can leave out the header row, and data without headers takes
/// one true value for all rows. A filter that keeps nothing is `#VALUE!`. As Excel
/// 16.0.20625 returns them.
#[test]
fn group_and_pivot_filters_follow_excel() {
    let data: &[&[&str]] = &[
        &["Region", "Units", "Product", "", "", "keep"],
        &["East", "5", "x", "", "1", "1"],
        &["West", "7", "y", "", "0", "0"],
        &["East", "9", "x", "", "1", "1"],
        &["West", "11", "x", "", "1", "1"],
        &["North", "13", "y", "", "1", "1"],
    ];
    let above_five = r#"{"East",9;"North",13;"West",18}"#;
    let flagged = r#"{"East",14;"North",13;"West",11}"#;
    let all = r#"{"East",14;"North",13;"West",18}"#;
    let cases: Vec<(String, &str)> = [
        ("GROUPBY(A1:A6,B1:B6,SUM,,0,,B2:B6>5)", above_five),
        ("GROUPBY(A1:A6,B1:B6,SUM,,0,,B1:B6>5)", above_five),
        ("GROUPBY(A1:A6,B1:B6,SUM,1,0,,E2:E6)", flagged),
        ("GROUPBY(A1:A6,B1:B6,SUM,1,0,,F1:F6)", flagged),
        ("GROUPBY(A1:A6,B1:B6,SUM,0,0,,E2:E6)", "#VALUE!"),
        ("GROUPBY(A1:A6,B1:B6,SUM,2,0,,E2:E6)", "#VALUE!"),
        ("GROUPBY(A1:A6,B1:B6,SUM,,0,,E2:E5)", "#VALUE!"),
        ("GROUPBY(A1:A6,B1:B6,SUM,,0,,{1,0,1,1,1})", "#VALUE!"),
        ("GROUPBY(A1:A6,B1:B6,SUM,,0,,E2:E6>9)", "#VALUE!"),
        ("GROUPBY(A2:A6,B2:B6,SUM,,0,,B3:B6>5)", "#VALUE!"),
        (
            "GROUPBY(A2:A6,B2:B6,SUM,3,0,,B3:B6>5)",
            r#"{"East",5;"East",9;"North",13;"West",18}"#,
        ),
        ("GROUPBY(A2:A6,B2:B6,SUM,0,0,,TRUE)", all),
        ("GROUPBY(A2:A6,B2:B6,SUM,0,0,,{1})", all),
        ("GROUPBY(A2:A6,B2:B6,SUM,0,0,,0)", "#VALUE!"),
        ("GROUPBY(A2:A6,B2:B6,SUM,0,0,,\"a\")", "#VALUE!"),
        ("GROUPBY(A2:A6,B2:B6,SUM,0,0,,#N/A)", "#N/A"),
        ("GROUPBY(A1:A6,B1:B6,SUM,3,0,,1)", "#VALUE!"),
        ("GROUPBY(A1:A6,B1:B6,SUM,3,0,,#N/A)", "#N/A"),
        (
            "PIVOTBY(A1:A6,C1:C6,B1:B6,SUM,,0,,0,,B2:B6>5)",
            r#"{"","x","y";"East",9,"";"North","",13;"West",11,7}"#,
        ),
    ]
    .into_iter()
    .map(|(call, expected)| (format!("=ARRAYTOTEXT({call},1)"), expected))
    .collect();
    assert_results_on(data, &cases);
}

/// Lists of functions in GROUPBY and PIVOTBY, as Excel 16.0.20625 returns
/// them: side by side or below each other, their labels, how they pair with
/// value columns, which columns a sort can name, and what one function may
/// return. Each expected text is Excel's result in ARRAYTOTEXT's strict form.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn group_and_pivot_function_lists_follow_excel() {
    let data: &[&[&str]] = &[
        &[
            "Region", "Kind", "Sales", "Cost", "", "", "", "lab1", "lab2",
        ],
        &["East", "B", "10", "1"],
        &["West", "C", "20", "2"],
        &["East", "C", "30", "3"],
        &["North", "B", "40", "4"],
        &["West", "B", "50", "5"],
        &["East", "B", "60", "6"],
    ];
    let mut store = CellStore::new();
    let sheet = store.add_sheet(16, 64);
    write_cells(&mut store, sheet, data);
    for (name, formula) in [
        ("MyList", "=HSTACK(SUM,MAX)"),
        ("MySum", "=SUM"),
        ("MyMax", "=LAMBDA(x,MAX(x))"),
        ("MyLabels", "=VSTACK(HSTACK(SUM,MAX),$H$1:$I$1)"),
    ] {
        assert!(store.set_named_formula(name, -1, formula));
    }
    let cases: Vec<(String, &str)> = [
        ("GROUPBY(A1:A7,C1:C7,HSTACK(SUM,AVERAGE))", r#"{"","SUM","AVERAGE";"Region","Sales","Sales";"East",100,33.3333333333333;"North",40,40;"West",70,35;"Total",210,35}"#),
        ("GROUPBY(A1:A7,C1:C7,HSTACK(SUM,AVERAGE),2,0)", r#"{"","SUM","AVERAGE";"Row Field 1","Value 1","Value 1";"East",100,33.3333333333333;"North",40,40;"Region",0,#DIV/0!;"West",70,35}"#),
        ("GROUPBY(A1:A7,C1:D7,HSTACK(SUM,AVERAGE),1,-1)", r#"{"","SUM","AVERAGE";"Total",210,3.5;"East",100,3.33333333333333;"North",40,4;"West",70,3.5}"#),
        ("PIVOTBY(A1:A7,B1:B7,C1:D7,HSTACK(SUM,AVERAGE))", r#"{"","Kind","","","","","";"","B","B","C","C","Total","Total";"","SUM","AVERAGE","SUM","AVERAGE","SUM","AVERAGE";"Region","Sales","Cost","Sales","Cost","Sales","Cost";"East",70,3.5,30,3,100,3.33333333333333;"North",40,4,"","",40,4;"West",50,5,20,2,70,3.5;"Total",160,4,50,2.5,210,3.5}"#),
        ("PIVOTBY(A1:A7,B1:B7,C1:C7,HSTACK(SUM,AVERAGE),1,0,,0)", r#"{"","B","B","C","C";"","SUM","AVERAGE","SUM","AVERAGE";"East",70,35,30,30;"North",40,40,"","";"West",50,50,20,20}"#),
        ("GROUPBY(A2:B7,C2:C7,HSTACK(SUM,AVERAGE),0,2)", r#"{"","","SUM","AVERAGE";"East","B",70,35;"East","C",30,30;"East","",100,33.3333333333333;"North","B",40,40;"North","",40,40;"West","B",50,50;"West","C",20,20;"West","",70,35;"Grand Total","",210,35}"#),
        ("GROUPBY(A2:B7,C2:C7,VSTACK(SUM,MAX),0,2)", r#"{"East","B","SUM",70;"East","B","MAX",60;"East","C","SUM",30;"East","C","MAX",30;"East","","SUM",100;"East","","MAX",60;"North","B","SUM",40;"North","B","MAX",40;"North","","SUM",40;"North","","MAX",40;"West","B","SUM",50;"West","B","MAX",50;"West","C","SUM",20;"West","C","MAX",20;"West","","SUM",70;"West","","MAX",50;"Grand Total","","SUM",210;"Grand Total","","MAX",60}"#),
        ("GROUPBY(A1:A7,C1:C7,VSTACK(SUM,MAX),3,0)", r#"{"Region","","Sales";"East","SUM",100;"East","MAX",60;"North","SUM",40;"North","MAX",40;"West","SUM",70;"West","MAX",50}"#),
        ("GROUPBY(A1:A7,C1:D7,VSTACK(SUM,MAX),3,0)", r#"{"Region","","","";"East","SUM","Sales",100;"East","MAX","Cost",6;"North","SUM","Sales",40;"North","MAX","Cost",4;"West","SUM","Sales",70;"West","MAX","Cost",5}"#),
        ("PIVOTBY(A1:A7,B1:B7,C1:C7,VSTACK(SUM,MAX),3,1,,0)", r#"{"","","Kind","";"","","B","C";"Region","","Sales","Sales";"East","SUM",70,30;"East","MAX",60,30;"North","SUM",40,"";"North","MAX",40,"";"West","SUM",50,20;"West","MAX",50,20;"Total","SUM",160,50;"Total","MAX",60,30}"#),
        ("PIVOTBY(A1:A7,B1:B7,C1:D7,VSTACK(SUM,MAX),3,1,,1)", r#"{"","","","Kind","","";"Region","","","B","C","Total";"East","SUM","Sales",70,30,100;"East","MAX","Cost",6,3,6;"North","SUM","Sales",40,"",40;"North","MAX","Cost",4,"",4;"West","SUM","Sales",50,20,70;"West","MAX","Cost",5,2,5;"Total","SUM","Sales",160,50,210;"Total","MAX","Cost",6,3,6}"#),
        ("GROUPBY(A1:A7,C1:C7,HSTACK(SUM))", r#"{"East",100;"North",40;"West",70;"Total",210}"#),
        ("GROUPBY(A1:A7,C1:D7,HSTACK(SUM,AVERAGE,COUNT))", "#VALUE!"),
        ("GROUPBY(A1:A7,C1:C7,VSTACK(HSTACK(SUM,MAX),HSTACK(MIN,COUNT)))", "#VALUE!"),
        ("GROUPBY(A2:A7,C2:C7,VSTACK(HSTACK(SUM,MAX),H1:I1))", r#"{"","lab1","lab2";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        (r#"GROUPBY(A2:A7,C2:C7,HSTACK(VSTACK(SUM,MAX),{"a";"b"}))"#, r#"{"East","a",100;"East","b",60;"North","a",40;"North","b",40;"West","a",70;"West","b",50;"Total","a",210;"Total","b",60}"#),
        (r#"GROUPBY(A2:A7,C2:C7,HSTACK(SUM,"x",MAX))"#, r#"{"East","x",100;"North","x",40;"West","x",70;"Total","x",210}"#),
        (r#"GROUPBY(A2:A7,C2:C7,VSTACK(SUM,"x"))"#, r#"{"","x";"East",100;"North",40;"West",70;"Total",210}"#),
        (r#"GROUPBY(A2:A7,C2:C7,VSTACK(HSTACK(SUM,MAX),"a"))"#, r#"{"","a",#N/A;"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        (r#"GROUPBY(A2:A7,C2:C7,HSTACK("x",SUM))"#, "#VALUE!"),
        (r#"GROUPBY(A2:A7,C2:C7,HSTACK(SUM,MAX,"x"))"#, "#VALUE!"),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(SUM,NOTHING))", "#NAME?"),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(LAMBDA(x,SUM(x)),LAMBDA(x,MAX(x))))", r#"{"","CUSTOM1","CUSTOM2";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(LAMBDA(x,y,SUM(x)/SUM(y)),SUM))", r#"{"","CUSTOM","SUM";"East",0.476190476190476,100;"North",0.19047619047619,40;"West",0.333333333333333,70;"Total",1,210}"#),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(LAMBDA(x,TAKE(x,1)),SUM))", r#"{"","CUSTOM","SUM";"East",#VALUE!,100;"North",#VALUE!,40;"West",#VALUE!,70;"Total",#VALUE!,210}"#),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(LAMBDA(x,y,z,1),SUM))", "#VALUE!"),
        ("GROUPBY(A2:A7,C2:C7,LAMBDA(x,INDEX(x,1,1)))", r#"{"East",10;"North",40;"West",20;"Total",10}"#),
        ("GROUPBY(A2:A7,C2:C7,LAMBDA(x,FILTER(x,x=40)))", r#"{"East",#CALC!;"North",#VALUE!;"West",#CALC!;"Total",#VALUE!}"#),
        ("GROUPBY(A2:A7,C2:C7,MODE.SNGL)", r#"{"East",#N/A;"North",#N/A;"West",#N/A;"Total",#N/A}"#),
        ("GROUPBY(A2:A7,C2:C7,POWER)", r#"{"East",#VALUE!;"North",#VALUE!;"West",#VALUE!;"Total",#VALUE!}"#),
        ("GROUPBY(A2:A7,C2:C7,N)", r#"{"East",#VALUE!;"North",#VALUE!;"West",#VALUE!;"Total",#VALUE!}"#),
        ("GROUPBY(A2:A7,C2:C7,TEXTJOIN)", "#VALUE!"),
        ("GROUPBY(A2:A7,C2:C7,CHOOSE(2,SUM,MAX))", r#"{"East",60;"North",40;"West",50;"Total",60}"#),
        ("GROUPBY(A2:A7,C2:C7,SORT(HSTACK(SUM,MAX),,,TRUE))", r#"{"","MAX","SUM";"East",60,100;"North",40,40;"West",50,70;"Total",60,210}"#),
        ("GROUPBY(A2:A7,C2:C7,MAP({1,2},LAMBDA(i,CHOOSE(i,SUM,MAX))))", r#"{"","SUM","MAX";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        ("GROUPBY(A2:A7,C2:C7,LAMBDA(f,HSTACK(f,MAX))(SUM))", r#"{"","SUM","MAX";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        ("LET(f,HSTACK(SUM,MAX),GROUPBY(A2:A7,C2:C7,f))", r#"{"","SUM","MAX";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        ("LAMBDA(k,GROUPBY(A2:A7,C2:C7,HSTACK(LAMBDA(x,SUM(x)*k),SUM)))(3)", r#"{"","CUSTOM","SUM";"East",300,100;"North",120,40;"West",210,70;"Total",630,210}"#),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(SUM,AVERAGE),0,1,-3)", r#"{"","SUM","AVERAGE";"North",40,40;"West",70,35;"East",100,33.3333333333333;"Total",210,35}"#),
        ("GROUPBY(A2:A7,C2:C7,VSTACK(SUM,AVERAGE),0,1,-3)", "#VALUE!"),
        ("PIVOTBY(A2:A7,B2:B7,C2:C7,HSTACK(SUM,AVERAGE),0,1,,1,3)", "#VALUE!"),
        ("PIVOTBY(A2:A7,B2:B7,C2:C7,VSTACK(SUM,AVERAGE),0,1,,1,3)", r#"{"","","C","B","Total";"East","SUM",30,70,100;"East","AVERAGE",30,35,33.3333333333333;"North","SUM","",40,40;"North","AVERAGE","",40,40;"West","SUM",20,50,70;"West","AVERAGE",20,50,35;"Total","SUM",50,160,210;"Total","AVERAGE",25,40,35}"#),
        ("PIVOTBY(A2:A7,B2:B7,C2:D7,SUM)", r#"{"","B","B","C","C","Total","Total";"East",70,7,30,3,"","";"North",40,4,"","","","";"West",50,5,20,2,"","";"Total",160,16,50,5,"",""}"#),
        ("PIVOTBY(A2:A7,B2:B7,C2:C7,HSTACK(PERCENTOF,SUM),0,1,,1,,,1)", r#"{"","B","B","C","C","Total","Total";"","PERCENTOF","SUM","PERCENTOF","SUM","PERCENTOF","SUM";"East",0.7,70,0.3,30,1,100;"North",1,40,"","",1,40;"West",0.714285714285714,50,0.285714285714286,20,1,70;"Total",0.761904761904762,160,0.238095238095238,50,1,210}"#),
        ("GROUPBY(A2:A7,C2:C7,MyList)", r#"{"","SUM","MAX";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        ("GROUPBY(A2:A7,C2:C7,HSTACK(MySum,MyMax))", r#"{"","SUM","CUSTOM";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
        ("GROUPBY(A2:A7,C2:C7,MyLabels)", r#"{"","lab1","lab2";"East",100,60;"North",40,40;"West",70,50;"Total",210,60}"#),
    ]
    .into_iter()
    .map(|(call, expected)| {
        let formula = if expected.starts_with('{') {
            format!("=ARRAYTOTEXT({call},1)")
        } else {
            format!("={call}")
        };
        (formula, expected)
    })
    .collect();
    assert_formulas(&mut store, sheet, 12, &cases);
}
