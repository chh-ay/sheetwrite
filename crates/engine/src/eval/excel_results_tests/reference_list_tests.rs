//! `OFFSET(A1,{0;1},0)` and its relatives: a list of references. Every answer is
//! recorded in Excel 16.0.20625.

use super::*;

const DATA: &[&[&str]] = &[
    &["4", "7", "5"],
    &["6", "9", "p"],
    &["4", "11"],
    &["8", "13", "TRUE"],
];

fn assert_arrays(cases: &[(&str, &str)]) {
    let as_text: Vec<(String, &str)> = cases
        .iter()
        .map(|&(call, expected)| (format!("=ARRAYTOTEXT({call},1)"), expected))
        .collect();
    assert_results_on(DATA, &as_text);
}

#[test]
fn a_function_that_takes_a_reference_runs_for_each_one() {
    assert_arrays(&[
        ("SUBTOTAL(9,OFFSET(A1,{0;1;2},0))", "{4;6;4}"),
        ("SUBTOTAL(9,OFFSET(A1,{0;1},0,2,1))", "{10;10}"),
        ("SUBTOTAL(9,INDIRECT({\"A1:A2\";\"A2:A3\"}))", "{10;10}"),
        ("COUNTIF(TAKE(A1:B4,{1;2}),\">4\")", "{1;3}"),
        ("N(OFFSET(A1,{0;1;2},0))", "{4;6;4}"),
        ("T(INDIRECT({\"C1\",\"C2\"}))", "{\"\",\"p\"}"),
        ("ROW(OFFSET(A1,{0;1},0,2,1))", "{1;2}"),
        ("AREAS(OFFSET(A1,{0;1},0,2,1))", "{1;1}"),
        ("RANK(4,OFFSET(A1,{0;1},0,2,1))", "{2;2}"),
    ]);
}

#[test]
fn a_list_pairs_up_with_other_arrays() {
    assert_arrays(&[
        ("SUBTOTAL({9;3;1},OFFSET(A1,{0;1},0,2,1))", "{10;2;#N/A}"),
        ("SUBTOTAL({9,3},OFFSET(A1,{0;1},0,2,1))", "{10,2;10,2}"),
        ("SUBTOTAL(9,OFFSET(A1,{0;1},{0,1},2,1))", "{10,16;10,20}"),
    ]);
}

#[test]
fn a_summing_function_reads_the_first_cell_of_each_reference() {
    assert_results_on(
        DATA,
        &[
            ("=SUM(OFFSET(A1,{0;1},0))", "10"),
            ("=SUM(OFFSET(A1,{0;1},0,2,1))", "10"),
            ("=AVERAGE(OFFSET(A1,{0;1},0,2,1))", "5"),
            ("=SUM(OFFSET(A1,{0;1},{0,1},2,1))", "26"),
            // Every other function gets an error for each.
            ("=COUNT(OFFSET(A1,{0;1},0,2,1))", "0"),
            ("=COUNTA(OFFSET(A1,{0;1},0,2,1))", "2"),
            ("=MEDIAN(OFFSET(A1,{0;1},0,2,1))", "#VALUE!"),
            ("=ROWS(OFFSET(A1,{0;1},0,2,1))", "2"),
            ("=MATCH(6,OFFSET(A1,{0;1},0,2,1),0)", "#N/A"),
            ("=ISREF(OFFSET(A1,{0;1},0))", "FALSE"),
        ],
    );
}

#[test]
fn as_values_each_reference_is_an_error() {
    assert_arrays(&[
        ("OFFSET(A1,{0;1},0)", "{#VALUE!;#VALUE!}"),
        ("INDIRECT(\"A1\",{TRUE,FALSE})", "{#VALUE!,#REF!}"),
        ("TAKE(A1:B4,{1,2})", "{#VALUE!,#VALUE!}"),
        ("ROUND(OFFSET(A1,{0;1},0),0)", "{#VALUE!;#VALUE!}"),
        // The parts of an array are no references.
        (
            "COUNTIF(TAKE({4,7;6,9;4,11},{1;2}),\">4\")",
            "{#VALUE!;#VALUE!}",
        ),
        ("ABS(TAKE({4,7;6,9;4,11},{1;2}))", "{4;4}"),
        ("COUNTIF(INDEX(A1:A4,{4;1}),\">4\")", "{#VALUE!;#VALUE!}"),
        ("N(INDEX(A1:A4,{4;1}))", "{8;4}"),
        ("N(XLOOKUP({4;6},A1:A4,B1:B4))", "{7;9}"),
    ]);
}

#[test]
fn let_lambda_and_helpers_pass_the_references_on() {
    assert_arrays(&[
        (
            "LET(v,OFFSET(A1,{0;1},0,2,1),SUM(v)+SUBTOTAL(9,v))",
            "{20;20}",
        ),
        ("LAMBDA(v,SUBTOTAL(9,v))(OFFSET(A1,{0;1},0,2,1))", "{10;10}"),
        ("MAP(OFFSET(A1,{0;1},0,2,1),LAMBDA(v,SUM(v)))", "{10;10}"),
        ("BYROW(OFFSET(A1,{0;1},0,2,1),LAMBDA(v,SUM(v)))", "{4;6}"),
        (
            "BYROW(OFFSET(A1,{0;1},0,2,1),LAMBDA(v,SUBTOTAL(9,v)))",
            "{10;10}",
        ),
        (
            "REDUCE(0,OFFSET(A1,{0;1},0,3,1),LAMBDA(a,v,a+v))",
            "{10;10;12}",
        ),
    ]);
}

/// `{1}` makes a list of one, a single number doesn't.
#[test]
fn one_position_is_a_list_only_as_an_array() {
    assert_results_on(
        DATA,
        &[
            ("=SUM(OFFSET(A1,{1},0,2,1))", "6"),
            ("=SUM(OFFSET(A1,SEQUENCE(1),0,2,1))", "6"),
            ("=ROWS(OFFSET(A1,{1},0,2,1))", "1"),
            ("=SUM(TAKE(A1:A4,{2}))", "4"),
            ("=SUM(OFFSET(A1,ROW(A2)-1,0,2,1))", "10"),
            ("=SUM(OFFSET(A1,MAX({0;1}),0,2,1))", "10"),
            ("=SUM(TAKE(A1:A4,ROW(A2)))", "10"),
        ],
    );
}

#[test]
fn a_position_without_cells_is_that_entry_s_error() {
    assert_arrays(&[
        ("N(OFFSET(A1,X1:X2,0))", "{4;4}"),
        ("SUBTOTAL(9,OFFSET(A1,0,0,{1;0},1))", "{4;#REF!}"),
        ("N(OFFSET(A1,{\"1\";\"2\"},0))", "{6;4}"),
        ("N(OFFSET(A1,{1;\"x\"},0))", "{6;#VALUE!}"),
        ("N(OFFSET(A1,{1;#N/A},0))", "{6;#N/A}"),
        ("SUBTOTAL(9,INDIRECT({\"A1:A2\";\"nope\"}))", "{10;#REF!}"),
        ("SUM(OFFSET(A1,{-1;1},0))", "#REF!"),
        ("COUNTA(OFFSET(A1,{-1;1},0))", "{2}"),
    ]);
}

/// With a row and a column, INDEX gives the reference itself, whose cells spill.
#[test]
fn an_entry_can_be_picked_out_of_a_list() {
    assert_arrays(&[
        ("INDEX(OFFSET(A1,{0;1},0,2,1),2,1)", "{6;4}"),
        ("INDEX(OFFSET(A1,{0;1},0,2,1),2)", "{#VALUE!}"),
        ("INDEX(OFFSET(A1,{0;1},0,2,1),0,1)", "{#VALUE!;#VALUE!}"),
        ("INDEX(OFFSET(A1,{0;1},0,2,1),{1;2})", "{#VALUE!;#VALUE!}"),
    ]);
    assert_results_on(
        DATA,
        &[
            ("=SUM(INDEX(OFFSET(A1,{0;1},0,2,1),2,1))", "10"),
            ("=SUM(INDEX(OFFSET(A1,{0;1},0,2,1),1))", "4"),
            ("=SUBTOTAL(9,INDEX(OFFSET(A1,{0;1},0,2,1),2))", "10"),
            ("=SUBTOTAL(9,TAKE(OFFSET(A1,{0;1},0,2,1),1))", "10"),
            ("=SUM(@OFFSET(A1,{0;1},0,2,1))", "10"),
        ],
    );
}

/// Each reference of a list is a read, whichever formula was entered first.
#[test]
fn a_list_sees_the_cells_that_a_spill_fills_later() {
    let spill = (0, 0, "=SEQUENCE(D1)");
    let total = (0, 2, "=SUM(SUBTOTAL(9,OFFSET(A1,{0;1},0,2,1)))");
    for formulas in [[spill, total], [total, spill]] {
        let (mut store, report) = data_workbook(4, 4);
        store.set_number(report, 0, 3, 2.0, 0);
        for (row, column, formula) in formulas {
            store.set_formula(report, row, column, formula, 0);
        }
        store.commit_sources();

        for (count, expected) in [(2.0, "5"), (1.0, "1"), (3.0, "8")] {
            store.set_number(report, 0, 3, count, 0);
            store.commit_sources();
            assert_eq!(shown(&store, report, 0, 2), expected, "{count} rows");
        }
    }
}

/// Excel takes a list as long as a column.
#[test]
fn a_list_can_be_as_long_as_a_column() {
    assert_results_on(
        DATA,
        &[
            (
                "=SUM(SUBTOTAL(9,OFFSET(A1,MOD(SEQUENCE(65537),2),0,2,1)))",
                "655370",
            ),
            ("=ROWS(OFFSET(A1,SEQUENCE(100000)-1,0))", "100000"),
        ],
    );
}
