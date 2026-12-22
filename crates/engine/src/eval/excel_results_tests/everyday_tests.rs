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
            ("=COUNT(5,7,IF(TRUE,F1))", "2"),
            ("=COUNT(5,7,IF(TRUE,A1))", "3"),
            ("=SUM(5,7,IF(TRUE,F3))", "12"),
            ("=SUM(5,7,INDEX(C1:C6,1))", "12"),
            ("=AVERAGE(5,7,CHOOSE(1,C1))", "6"),
            ("=MAX(5,7,LET(x,C1,x))", "7"),
            ("=LET(x,C1,SUM(5,7,x))", "12"),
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
            ("=SUM(INDEX(A1:B6,-0.000000119,1))", "34"),
            ("=SUM(INDEX(A1:B6,-0.00000012,1))", "#VALUE!"),
            ("=INDEX(A1:A6,4-0.0000002)", "8"),
            ("=INDEX(A1:A6,4-0.0000005)", "4"),
            ("=CHOOSE(3-0.00000001,1,2,3)", "2"),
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
