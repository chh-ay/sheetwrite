//! Everyday formulas whose rules were read from results that Excel 16.0
//! calculated: fractions, signs, typed text and patterns as arguments.

use super::assert_results_on;
use super::workbook_cases::assert_spills_with;

/// The lists the recordings read: numbers in A and B, letters in C.
const LISTS: &[&[&str]] = &[
    &["4", "7", "p", "k", "v", "k"],
    &["6", "9", "q", "1", "5", "1"],
    &["4", "11", "p", "2", "6"],
    &["8", "13", "s", "1", "7"],
    &["5", "10", "q", "3", "8"],
    &["7", "12", "t", "1", "9"],
];

#[test]
fn dates_and_times_take_parts_below_zero() {
    assert_results_on(
        LISTS,
        &[
            ("=TIME(1,-10,0)", "~0.034722222222"),
            ("=TIME(1,-2.5,5)", "~0.039641203704"),
            ("=TIME(0,0,-1)", "#NUM!"),
            ("=TIME(-0.0000000002,4,13)", "~0.002928240741"),
            ("=DATE(2024,1,-2.5)", "45288"),
            ("=DATE(2024,-2.5,15)", "45184"),
            ("=DATE(2024,1,1E+15)", "78058"),
            ("=DATE(2024,32767,15)", "#NUM!"),
            ("=DATE(2024,3-0.0000002,1)", "45352"),
            ("=DATE(2024,3-0.0000005,1)", "45323"),
            ("=HOUR(0.999999)", "0"),
            ("=MINUTE(0.999999)", "0"),
            ("=SECOND(0.12345678901234567)", "47"),
            ("=HOUR(2958465)", "0"),
            ("=HOUR(2958466)", "#NUM!"),
        ],
    );
}

#[test]
fn typed_values_and_fractions_count_as_in_excel() {
    assert_results_on(
        LISTS,
        &[
            ("=COUNT(\"5\",TRUE,\"x\")", "2"),
            ("=COUNT({\"5\",TRUE,1})", "1"),
            ("=COUNT(\"12:30\",A1:C1)", "3"),
            ("=TEXTJOIN({\",\",\";\"},TRUE,\"a\",\"b\",\"c\")", "a,b;c"),
            (
                "=TEXTJOIN({\"-\";\"+\"},TRUE,\"a\",\"\",{\"c\",\"d\"})",
                "a-c+d",
            ),
            ("=LARGE(A1:A6,1.4)", "7"),
            ("=LARGE(A1:A6,2.5)", "6"),
            ("=LARGE(A1:A6,0.5)", "#NUM!"),
            ("=SMALL(A1:A6,1.5)", "4"),
            ("=AGGREGATE(14,4,A1:A6,2.5)", "6"),
            ("=DSUM(D1:E6,2.5,F1:F2)", "21"),
            ("=DSUM(D1:E6,TRUE,F1:F2)", "3"),
            ("=DSUM(D1:E6,0.5,F1:F2)", "#VALUE!"),
            ("=DCOUNT(D1,1,F1:F2)", "#VALUE!"),
            ("=FACTDOUBLE(-1)", "1"),
            ("=FACTDOUBLE(-1.2)", "#NUM!"),
            ("=FACTDOUBLE(TRUE)", "#VALUE!"),
            ("=NEGBINOM.DIST(2,3,1,FALSE)", "#NUM!"),
            ("=NEGBINOM.DIST(2,4,0,TRUE)", "#NUM!"),
            ("=NEGBINOM.DIST(-0.2,5,0.1,FALSE)", "#NUM!"),
            ("=SUMX2MY2(A1:A3,C1:C3)", "#DIV/0!"),
            ("=SUMXMY2({#VALUE!;1},{1;2;3})", "#N/A"),
            ("=SUMX2MY2(A1:A6,F3)", "#VALUE!"),
            ("=SHEETS(\"Sheet1\")", "#N/A"),
            ("=TYPE(LAMBDA(x,x))", "128"),
            ("=XIRR({-100,60,60},{45292,45200,45658})", "~1.31369"),
            (
                "=XIRR({-100;30;50;60},{45000;45100;45300;45500},1234)",
                "~0.450068",
            ),
            ("=XIRR({-100,110},{45292,45291})", "#NUM!"),
            (
                "=XIRR({-100;30;50;60},{45500;45300;45100;45000},0.1)",
                "#NUM!",
            ),
        ],
    );
}

#[test]
fn an_array_expression_may_end_in_one_value_or_fail() {
    assert_results_on(
        &[&["1", "=NA()"], &["2"], &["3"]],
        &[
            ("=TYPE(A1:A3)", "64"),
            ("=TYPE({5})", "64"),
            ("=TYPE(LET(p,A1:A3,SUM(p)))", "1"),
            ("=TYPE(LET(p,A1:A3,\"text\"))", "2"),
            ("=TYPE(LET(p,A1:A3,INDEX(p,2))*3)", "1"),
            ("=TYPE(IFERROR(LET(p,A1:A3,NA()),15))", "1"),
            ("=TYPE(IF(TRUE,NA(),A1:A3))", "16"),
            ("=TYPE(FILTER(A1:A3,A1:A3>99))", "16"),
            ("=ROWS(VSTACK(IF(TRUE,NA(),A1:A3),1))", "#N/A"),
            ("=EXPAND(IF(TRUE,NA(),A1:A3),2,2,0)", "#N/A"),
            ("=COLUMNS(IF(TRUE,B1,A1:A3)&{1,2})", "2"),
            ("=COLUMNS(IF(TRUE,IF(TRUE,B1,A1:A3),A1:A3)&{1,2})", "2"),
            ("=SUM(IFERROR(IF(TRUE,B1,A1:A3)*{1,2},5))", "10"),
            ("=COLUMNS(IF(TRUE,NA(),A1:A3)&{1,2})", "2"),
            ("=COLUMNS(FILTER(A1:A3,A1:A3>99)&{1,2})", "2"),
            ("=ROWS(VSTACK(IF(TRUE,B1,A1:A3),1))", "2"),
            ("=ROWS(VSTACK(LET(p,A1:A3,B1),1))", "2"),
            ("=ROWS(VSTACK(LET(p,A1:A3,NA()),1))", "#N/A"),
            ("=EXPAND(LET(p,A1:A3,B1),1,2,0)", "#N/A"),
            ("=EXPAND(B1,1,2,0)", "#N/A"),
            ("=SORT(A1:A3,9)^{1,2,3}", "#VALUE!"),
            ("=SORT(A1:A3,9)&{1,2,3}&1", "#VALUE!"),
            ("=COUNT(SORT(A1:A3,9)&{1,2}+1)", "0"),
            ("=INDEX(EXPAND(LAMBDA(x,x),2,2,0),2,2)", "0"),
            ("=LAMBDA(x,IFERROR(x,0))(FILTER(A1:A3,A1:A3>99))", "0"),
            ("=LAMBDA(x,5)(FILTER(A1:A3,A1:A3>99))", "5"),
            ("=LAMBDA(x,TYPE(x))(FILTER(A1:A3,A1:A3>99))", "16"),
            ("=LAMBDA(x,ROWS(x))(FILTER(A1:A3,A1:A3>99))", "#CALC!"),
            (
                "=ARRAYTOTEXT(GROUPBY(A1:A3,A1:A3,LAMBDA(v,IF(TRUE,NA(),v))),1)",
                "{1,#N/A;2,#N/A;3,#N/A;\"Total\",#N/A}",
            ),
            (
                "=ARRAYTOTEXT(GROUPBY(A1:A3,A1:A3,LAMBDA(v,TAKE(v,1))),1)",
                "{1,#VALUE!;2,#VALUE!;3,#VALUE!;\"Total\",#VALUE!}",
            ),
            (
                "=ARRAYTOTEXT(GROUPBY(A1:A3,A1:A3,LAMBDA(v,XLOOKUP(2,v,v,0))),1)",
                "{1,0;2,2;3,0;\"Total\",2}",
            ),
            (
                "=ARRAYTOTEXT(GROUPBY(A1:A3,A1:A3,LAMBDA(v,INDEX(v,1,1))),1)",
                "{1,1;2,2;3,3;\"Total\",1}",
            ),
            (
                "=ARRAYTOTEXT(GROUPBY(A1:A3,A1:A3,LAMBDA(v,IF(SUM(v)=2,NA(),SUM(v)))),1)",
                "{1,1;2,#N/A;3,3;\"Total\",6}",
            ),
        ],
    );
}

#[test]
fn a_let_name_is_calculated_once_and_its_cells_stay_cells() {
    assert_results_on(
        &[&["1", "5"], &["2"], &["3"]],
        &[
            // Forty draws: a cell that is chosen anew for each use would show.
            (
                "=SUM(MAP(SEQUENCE(40),LAMBDA(n,LET(x,IF(RAND()>0.5,A1,A2),ABS(SUM(x)-x)))))",
                "0",
            ),
            ("=LET(x,IF(TRUE,RAND(),A1:A3),SUM(x)-SUM(x))", "0"),
            ("=LET(x,IF(TRUE,RAND(),A1:A3),SUM(x)-x)", "0"),
            ("=LET(x,IF(TRUE,RAND(),A1:A3),x-SUM(x))", "0"),
            ("=LET(x,CHOOSE(1,RAND(),A1:A3),SUM(x)-MAX({1,2}*0+x))", "0"),
            ("=LET(x,IF(TRUE,RANDARRAY(3),A1),SUM(x)-SUM(x))", "0"),
            ("=LET(x,IF(RAND()<2,RAND(),A1:A3),SUM(x)-MAX(x))", "0"),
            ("=LET(x,IF(TRUE,A1:A3,RAND()),ROWS(x)+SUM(x))", "9"),
            ("=LET(x,IF(TRUE,B2,A1:A3),COUNTA(x)+COUNTA(x))", "0"),
            // It spills into the row below, so it stays the last one.
            ("=LET(x,IF(TRUE,A2:A3,1),ROW(x))", "2"),
        ],
    );
}

#[test]
fn a_let_name_for_a_chosen_cell_is_the_cell() {
    assert_results_on(
        &[&["5"], &["2"], &["7"]],
        &[
            ("=LET(x,IF(A1>1,A2,A3),ISREF(x))", "TRUE"),
            ("=LET(x,IF(A1>1,A2,A3),MATCH(2,x,0))", "1"),
            ("=LET(x,IF(A1>1,A2,A3),COUNTBLANK(x))", "0"),
            (r#"=LET(x,IF(A1>1,A2,A3),SUMIF(x,">1"))"#, "2"),
            ("=LET(x,IF(A1>1,A2,A3),ROW(x))", "2"),
            ("=LET(x,XLOOKUP(5,A1:A3,A1:A3),ISREF(x))", "TRUE"),
            ("=LET(x,XLOOKUP(5,A1:A3,A1:A3),ROW(x))", "1"),
            ("=LET(x,IF(A1>1,Z1,Z2),COUNTA(x))", "0"),
            ("=LET(x,IF(TRUE,Z1,1),y,x,COUNTA(y))", "0"),
            ("=LET(x,CHOOSE(1,Z1,1),COUNTA(x))", "0"),
            // A use may write the name in the other case, also outside ASCII.
            ("=LET(Ärger,IF(A1>1,Z1,Z2),COUNTA(ärger))", "0"),
            ("=LET(Ärger,IF(A1>1,A2,A3),ROW(ärger))", "2"),
            ("=LET(x,IF(TRUE,Z1,1),AVERAGEA(x))", "#DIV/0!"),
            // The chosen cell takes part in an array like the choice written out.
            ("=LET(x,IF(TRUE,A2,A1:A3),SUM(x+0))", "2"),
            ("=LET(x,IF(TRUE,A2,A1:A3),SUMPRODUCT(x))", "2"),
            ("=LET(x,IF(TRUE,A2,A1:A3),INDEX(x,1))", "2"),
            ("=LET(x,IF(TRUE,Z1,A1:A3),ROWS(VSTACK(x,1)))", "2"),
            (r#"=LET(x,IF(TRUE,A2,A1:A3),TEXTJOIN(",",FALSE,x))"#, "2"),
            ("=LET(x,OFFSET(A1,1,0),ROWS(VSTACK(x,1)))", "2"),
            ("=LET(x,CHOOSE(2,A1,A2:A3),SUM(N(x)))", "2"),
            // `IFERROR` gives the value, not the cell.
            ("=LET(x,IFERROR(Z1,1),COUNTA(x))", "1"),
        ],
    );
}

/// One value stays one value where an array could have come instead.
#[test]
fn an_empty_cell_or_argument_stays_empty_through_a_let_name() {
    assert_results_on(
        &[&["5"], &["2"], &["7"]],
        &[
            (
                r#"=LET(x,IF(A2=2,Z1,A1:A3),IFERROR(IF(FALSE,FILTER(A1:A3,A1:A3>4),x),"E")&"|")"#,
                "|",
            ),
            (
                r#"=LET(x,CHOOSE(1,,2),IFERROR(IF(FALSE,FILTER(A1:A3,A1:A3>4),x),"E")&"|")"#,
                "|",
            ),
            // An array with one element is no single value.
            (
                r#"=LET(x,FILTER(Z1:Z3,A1:A3=5),IFERROR(IF(FALSE,A1:A3,x),"E")&"|")"#,
                "0|",
            ),
        ],
    );
}

#[test]
fn a_let_name_for_a_cell_with_an_error_reads_like_the_cell() {
    assert_results_on(
        &[&["1"], &["=NA()"], &["3"]],
        &[
            ("=SORT(A2,2)", "#N/A"),
            ("=LET(x,IF(TRUE,A2,5),SORT(x,2))", "#N/A"),
            ("=LET(x,IF(TRUE,A2,5),SORT(2,x))", "#N/A"),
            ("=LET(x,IF(TRUE,A2,5),CHOOSEROWS(x,2))", "#VALUE!"),
            ("=LET(x,IF(TRUE,A2,5),INDEX(x,2))", "#REF!"),
            ("=LET(x,IF(TRUE,A2,5),DROP(x,2))", "#CALC!"),
        ],
    );
}

#[test]
fn lookups_read_modes_and_patterns_as_excel_does() {
    assert_results_on(
        LISTS,
        &[
            ("=MATCH(4,A1:A6,0.5)", "3"),
            ("=MATCH(4,A1:A6,1234)", "3"),
            ("=MATCH(4,A1:A6,-2.5)", "1"),
            ("=MATCH(4,A1:A6,\"50%\")", "3"),
            ("=XMATCH(4,A1:A6,0.5,1)", "1"),
            ("=XMATCH(4,A1:A6,0,0.5)", "#VALUE!"),
            ("=XMATCH(4,A1:A6,0,-2.5)", "#VALUE!"),
            ("=INDEX(A1:B6,-0.1,1)", "#VALUE!"),
            ("=INDEX(IF(TRUE,A1:B6),2)", "#REF!"),
            ("=XMATCH(\"b*\",C1:C6,3)", "1"),
            ("=XMATCH(5,A1:A6,3)", "5"),
            ("=XLOOKUP(\"^[st]\",C1:C6,A1:A6,\"no\",3)", "8"),
            ("=XLOOKUP(\"^[st]\",C1:C6,A1:A6,\"no\",3,-1)", "7"),
            ("=XLOOKUP(\"(\",C1:C6,A1:A6,\"no\",3)", "#VALUE!"),
            ("=XLOOKUP(\"P\",C1:C6,A1:A6,\"no\",3)", "no"),
            ("=INDEX(A1:B3,2)", "#REF!"),
            ("=REGEXEXTRACT(\"ab12\",\"[0-9]+\",0,0.5)", "12"),
            ("=REGEXEXTRACT(\"ab12\",\"[0-9]+\",0,2.5)", "#VALUE!"),
            ("=BYROW(A1:B2)", "#CALC!"),
        ],
    );
    let numbers = &[
        ("A1", "4"),
        ("B1", "7"),
        ("A2", "6"),
        ("B2", "9"),
        ("A3", "4"),
        ("B3", "11"),
        ("A4", "8"),
        ("B4", "13"),
        ("A5", "5"),
        ("B5", "10"),
        ("A6", "7"),
        ("B6", "12"),
    ];
    assert_spills_with(
        numbers,
        &[],
        &[
            ("=INDEX({1,2;3,4},2)", 2, &["3", "4"]),
            ("=INDEX(A1:B4+0,2)", 2, &["6", "9"]),
            ("=REGEXEXTRACT(\"a1b2\",\"[a-z][0-9]\",1)", 2, &["a1", "b2"]),
            ("=FREQUENCY(A1:A6,TRUE)", 1, &["0", "6"]),
            ("=FREQUENCY(A1:A6,{5;#N/A})", 1, &["3", "3"]),
            ("=FREQUENCY(A1:A6,NA())", 1, &["#N/A"]),
        ],
    );
}

#[test]
fn a_call_can_leave_out_a_parameter_in_brackets() {
    assert_results_on(
        &[&["5"]],
        &[
            ("=LAMBDA(a,[b],IF(ISOMITTED(b),\"no b\",b))(1)", "no b"),
            ("=LAMBDA(a,[b],IF(ISOMITTED(b),\"no b\",b))(1,2)", "2"),
            ("=LAMBDA(a,[b],ISOMITTED(b))(1,)", "TRUE"),
            (
                "=LET(f,LAMBDA(a,[b],IF(ISOMITTED(b),\"no b\",b)),f(1))",
                "no b",
            ),
            ("=LAMBDA(a,b,a)(1)", "#VALUE!"),
            ("=LAMBDA([b],b)(1,2)", "#VALUE!"),
        ],
    );
}

#[test]
fn text_written_as_an_argument_is_skipped_or_read_as_in_excel() {
    assert_results_on(
        LISTS,
        &[
            ("=OR(3,4,4,5,\"abc\")", "TRUE"),
            ("=AND(TRUE,\"-3\")", "TRUE"),
            ("=XOR(3,4,4,5,\"2\")", "FALSE"),
            ("=OR(FALSE,\"TRUE\")", "TRUE"),
            ("=OR(\"abc\")", "#VALUE!"),
            ("=OR(\"abc\",1/0)", "#DIV/0!"),
            ("=MODE.SNGL(3,4,4,5,\"abc\")", "4"),
            ("=MODE.SNGL(7,3,\"7\")", "#N/A"),
            ("=MODE.SNGL(TRUE,TRUE)", "#N/A"),
            ("=MODE(\"7\",\"7\")", "#N/A"),
            ("=MODE.MULT(2,4,4&\"\")", "#N/A"),
            ("=MODE.SNGL({3,1,4,1,5,9,2,6,5,3})", "3"),
            ("=IMREAL(\"50%\")", "0.5"),
            ("=IMABS(\"1,234\")", "1234"),
            ("=IMSUM(\"1/2/2024\",\"2+i\")", "45295+i"),
            (
                "=IMPRODUCT(\"12:30\",\"2+i\")",
                "1.04166666666667+0.520833333333333i",
            ),
            ("=IMREAL(\"\")", "#NUM!"),
            ("=IMSUM(\"\",\"2+i\")", "#NUM!"),
            ("=COUNTBLANK(#REF!)", "#REF!"),
            ("=COUNTBLANK(LAMBDA(x,x))", "#VALUE!"),
        ],
    );
}

#[test]
fn functions_of_the_analysis_tool_pak_refuse_logical_values() {
    assert_results_on(
        LISTS,
        &[
            ("=EDATE(TRUE,1)", "#VALUE!"),
            ("=RANDBETWEEN(TRUE,3)", "#VALUE!"),
            ("=OCT2BIN(FALSE,NA())", "#N/A"),
            ("=COMPLEX(TRUE,3,\"i\")", "#VALUE!"),
            ("=CONVERT(TRUE,\"m\",\"ft\")", "#VALUE!"),
            ("=CUMPRINC(0.05,10,TRUE,1,3,0)", "#VALUE!"),
            ("=CUMPRINC(0.05,10,1000,1,3,FALSE)", "#VALUE!"),
        ],
    );
}

#[test]
fn loans_and_depreciation_take_parts_of_a_period() {
    assert_results_on(
        LISTS,
        &[
            ("=CUMPRINC(0.05,10,1000,2.5,3,0)", "~-87.653793899"),
            ("=CUMPRINC(0.05,10,1000,1,2.5,0)", "~-162.984378679"),
            ("=CUMPRINC(0.05,10,1000,0.999999,3,0)", "#NUM!"),
            (
                "=CUMPRINC(0.06,13.484832360186987,1000,1,3,0)",
                "~-159.973992104",
            ),
            ("=CUMIPMT(0.05,10,1000,2.5,3,0)", "~-41.850781066"),
            ("=CUMPRINC(0.05,10,1000,1,3,1)", "~-286.322069122"),
            ("=CUMIPMT(0.05,10,1000,1,3,1)", "~-83.691002207"),
            // A high rate repays almost nothing at first, and no digit is lost.
            (
                "=CUMPRINC(1234,10,1000,1,3,0)/-2.2820822686410473E-19",
                "~1",
            ),
            ("=CUMPRINC(1E+307,10,1000,1,3,0)", "#NUM!"),
            ("=CUMIPMT(0.01,2,1000,1,1,1)", "0"),
            ("=DB(1000,100,0.5,1,6)", "~249.975"),
            ("=DB(1000,100,5,0.5,6)", "~184.5"),
        ],
    );
}

#[test]
fn a_position_written_as_text_can_select_a_whole_line() {
    let numbers = &[
        ("A1", "4"),
        ("A2", "6"),
        ("A3", "4"),
        ("B1", "7"),
        ("B2", "9"),
        ("B3", "11"),
    ];
    assert_spills_with(
        numbers,
        &[],
        &[
            ("=INDEX(A1:B3,2,\"50%\")", 2, &["6", "9"]),
            ("=INDEX(A1:B3,\"12:30\",1)", 1, &["4", "6", "4"]),
            ("=INDEX(A1:B3,2,FALSE)", 2, &["6", "9"]),
        ],
    );
}

#[test]
fn lookup_reads_on_past_a_short_result_range() {
    assert_results_on(
        &[&["4", "10"], &["5", "20"], &["6", "30"], &["7", "40"]],
        &[
            ("=LOOKUP(7,A1:A4,B1:B2)", "40"),
            ("=LOOKUP(5,A1:A4,B1:B2)", "20"),
            ("=LOOKUP(7,A1:A4,{1,2})", "#N/A"),
        ],
    );
}

/// A function whose arguments are all single values gives a single value, also where one of them
/// could have been an array.
#[test]
fn a_function_of_single_values_is_one_value_in_a_group() {
    let functions = [
        ("ROUND(XLOOKUP(2,v,v,0),2)", ["0", "2", "0"]),
        (r#"LEN(TEXT(XLOOKUP(2,v,v,0),"0.0"))"#, ["3", "3", "3"]),
        ("ABS(INDEX(v,1,1))", ["1", "2", "3"]),
        ("ABS(IF(SUM(v)>1,XLOOKUP(2,v,v,0),9))", ["9", "2", "0"]),
        ("ROUND(CHOOSE(1,XLOOKUP(2,v,v,0),v),0)", ["0", "2", "0"]),
        ("IFERROR(XLOOKUP(2,v,v),0)", ["0", "2", "0"]),
    ];
    let mut formulas = Vec::new();
    for (body, values) in functions {
        for (row, value) in (1..=3).zip(values) {
            for formula in [
                format!("=INDEX(GROUPBY(A1:A3,A1:A3,LAMBDA(v,{body}),0,0),{row},2)"),
                format!(
                    "=INDEX(PIVOTBY(A1:A3,A1:A3,A1:A3,LAMBDA(v,{body}),0,0,,0),{row}+1,{row}+1)"
                ),
                format!("=INDEX(BYROW(A1:A3,LAMBDA(v,{body})),{row})"),
                format!("=INDEX(MAP(A1:A3,LAMBDA(v,{body})),{row})"),
            ] {
                formulas.push((formula, value));
            }
        }
    }
    for (body, expected) in [
        ("OFFSET(A2,0,0)+0", "2"),
        ("OFFSET(A2,0,0)", "#VALUE!"),
        (r#"INDIRECT("A2")"#, "#VALUE!"),
        ("IF(TRUE,A2)", "#VALUE!"),
        ("A2", "#VALUE!"),
        ("ROUND(v,0)", "#VALUE!"),
        ("ROUND({5},0)", "#VALUE!"),
    ] {
        let formula = format!("=INDEX(GROUPBY(A1:A3,A1:A3,LAMBDA(v,{body}),0,0),1,2)");
        formulas.push((formula, expected));
    }
    let cases: Vec<(&str, &str)> = formulas
        .iter()
        .map(|(formula, value)| (formula.as_str(), *value))
        .collect();
    assert_results_on(&[&["1"], &["2"], &["3"]], &cases);
}
