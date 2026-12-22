//! Arguments written empty, as in `=ROUND(2.5,)`, against Excel 16.0.20625.

use super::{assert_results, data_workbook};
use crate::formula_tokens::check_formula_syntax;
use crate::store::CellStore;
use crate::tests::support::{assert_formulas, shown, write_cells};

/// One call per line, with one argument left empty: the formula, the columns
/// of its result, and the cells Excel shows, row by row, tab-separated. For a
/// call Excel doesn't take when it is entered, `refused`. Left out are random
/// functions, and four calls that differ for another reason: RATE without
/// payments, XIRR with the guess 0, and GROUPBY and PIVOTBY without values.
const RECORDED: &str = include_str!("empty_arguments.tsv");

/// The cells the recorded calls read.
const GRID: &[&[&str]] = &[
    &[
        "4", "7", "p", "45000", "", "=1+1", "", "", "4", "k", "v", "k",
    ],
    &["6", "9", "q", "45031", "", "", "", "", "5", "1", "5", "1"],
    &["4", "11", "p", "45062", "", "", "", "", "6", "2", "6"],
    &["8", "13", "s", "45093", "", "", "", "", "7", "1", "7", "k"],
    &["5", "10", "q", "45124", "", "", "", "", "8", "3", "8", "3"],
    &["7", "12", "t", "45155", "", "", "", "", "9", "1", "9"],
];

const FORMULA_ROW: usize = 20;
const FORMULA_COLUMN: usize = 20;

/// The columns and cells of the result at the formula cell.
fn result(store: &CellStore, sheet: u32) -> (usize, Vec<String>) {
    let spills = store.spill_ranges(sheet);
    let (rows, columns) = match *spills.as_slice() {
        [first_row, first_column, last_row, last_column] => (
            (last_row - first_row + 1) as usize,
            (last_column - first_column + 1) as usize,
        ),
        _ => (1, 1),
    };

    let cells = (0..rows * columns)
        .map(|index| {
            let row = FORMULA_ROW + index.div_euclid(columns);
            shown(store, sheet, row, FORMULA_COLUMN + index % columns)
        })
        .collect();
    (columns, cells)
}

/// Whether two cells agree, numbers to twelve digits.
fn agrees(actual: &str, recorded: &str) -> bool {
    const TOLERANCE: f64 = 1e-12;
    if actual == recorded {
        return true;
    }

    match (actual.parse::<f64>(), recorded.parse::<f64>()) {
        (Ok(left), Ok(right)) => (left - right).abs() <= TOLERANCE * right.abs().max(1.0),
        _ => false,
    }
}

#[test]
fn a_call_with_one_empty_argument_gives_what_excel_gives() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(40, 60);
    write_cells(&mut store, sheet, GRID);

    let mismatches: Vec<String> = RECORDED
        .lines()
        .filter_map(|line| {
            let (formula, recorded) = line.split_once('\t').expect("a formula and its result");
            let is_refused = check_formula_syntax(formula).is_some();
            if is_refused || recorded == "refused" {
                return (is_refused != (recorded == "refused"))
                    .then(|| format!("{formula}: refused {is_refused}, Excel {recorded}"));
            }

            store.set_formula(sheet, FORMULA_ROW, FORMULA_COLUMN, formula, 0);
            store.commit_sources();
            let (columns, cells) = result(&store, sheet);

            let mut fields = recorded.split('\t');
            let is_as_wide = fields.next() == Some(columns.to_string().as_str());
            let expected: Vec<&str> = fields.collect();
            let is_equal = is_as_wide
                && cells.len() == expected.len()
                && cells
                    .iter()
                    .zip(&expected)
                    .all(|(actual, wanted)| agrees(actual, wanted));
            (!is_equal).then(|| format!("{formula}: Excel {recorded}, got {cells:?}"))
        })
        .collect();

    assert!(
        mismatches.is_empty(),
        "{} calls\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

/// An empty argument is a value of its own, also when a branch, LET or LAMBDA
/// passes it on.
#[test]
fn an_empty_value_stays_empty_where_it_is_passed_on() {
    assert_results(&[
        ("=AVERAGE(5,,)", "~1.666666667"),
        ("=COUNT(,)", "2"),
        ("=COUNTA(,)", "2"),
        ("=MAX(-1,)", "0"),
        ("=PRODUCT(5,)", "5"),
        ("=PRODUCT(,)", "0"),
        ("=IF(TRUE,)&\"x\"", "x"),
        ("=ISBLANK(IF(TRUE,))", "TRUE"),
        ("=LET(a,,COUNTA(a))", "1"),
        ("=LAMBDA(a,b,AVERAGE(a,b))(5,)", "2.5"),
        ("=LET(a,IF(TRUE,),AVERAGE(5,a))", "2.5"),
        // A name without a value is an empty argument wherever it is used.
        ("=LET(a,,CEILING.MATH(-7.3,a))", "-7"),
        ("=LET(a,,EDATE(45000,a))", "#N/A"),
        (
            "=MULTINOMIAL(2,IF(TRUE,(Data!A1:A2,Data!A2:A3)))",
            "#VALUE!",
        ),
    ]);
}

/// Only a single result stays empty: in an array an empty branch is 0.
#[test]
fn an_empty_branch_of_an_array_is_zero() {
    assert_results(&[
        ("=AVERAGE(5,IF({TRUE},))", "2.5"),
        ("=AVERAGE(5,IF({TRUE;TRUE},))", "~1.666666667"),
        ("=COUNT(IF({TRUE;FALSE},,1))", "2"),
        ("=CONCAT(CHOOSE({1;2},,5)&\"x\")", "0x5x"),
        ("=CONCAT(IFERROR({1;2}/0,)&\"x\")", "0x0x"),
    ]);
}

/// Excel skips an empty cell in a list, even when the list is that one cell.
/// For `IMPRODUCT` an empty cell is 0.
#[test]
fn one_empty_cell_is_an_empty_list() {
    assert_results(&[
        ("=RANK(0,Data!F9)", "#N/A"),
        ("=RANK.EQ(0,Data!F9)", "#N/A"),
        ("=RANK.AVG(0,IF(TRUE,Data!F9))", "#N/A"),
        ("=Z.TEST(Data!F9,4,2)", "#N/A"),
        ("=ZTEST(IF(TRUE,Data!F9),4)", "#N/A"),
        ("=IMPRODUCT(5,Data!F9)", "0"),
        ("=IMPRODUCT(5,IF(TRUE,Data!F9))", "0"),
        ("=IMPRODUCT(5,INDIRECT(\"Data!F9\"))", "0"),
        ("=IMPRODUCT(Data!F7:F9)", "0"),
        ("=IMPRODUCT(5,+Data!F9)", "0"),
        ("=PRODUCT(5,+Data!F9)", "0"),
        ("=SUMPRODUCT(+Data!F9)", "#VALUE!"),
        // An argument left empty is skipped, also when a call passes it on.
        ("=IMPRODUCT(5,)", "5"),
        ("=IMPRODUCT(5,IF(TRUE,))", "5"),
        ("=IMPRODUCT(5,LET(a,,a))", "5"),
        ("=PRODUCT(5,IF(TRUE,))", "5"),
    ]);
}

/// A function that hands on a reference keeps an empty cell one that a list
/// skips, and TRUE in a cell one that SUM skips. A function that makes a value
/// of the cell gives an empty value, which counts as 0, or a typed TRUE.
#[test]
fn a_cell_that_is_passed_on_stays_a_cell() {
    const CELL: &str = "Data!F9";
    const HANDED_ON: &[&str] = &[
        "CELL",
        "(CELL)",
        "@CELL",
        "IF(TRUE,CELL)",
        "IFS(TRUE,CELL)",
        "SWITCH(1,1,CELL)",
        "CHOOSE(1,CELL)",
        "INDEX(CELL,1)",
        "XLOOKUP(1,Data!A1,CELL)",
        "LET(a,CELL,a)",
        "LAMBDA(a,a)(CELL)",
    ];
    const MADE_A_VALUE: &[&str] = &["+CELL", "IFERROR(CELL,1)", "IFNA(CELL,1)"];

    let mut cases = Vec::new();
    for (arguments, average, sum) in [(HANDED_ON, "5", "5"), (MADE_A_VALUE, "2.5", "6")] {
        for argument in arguments {
            let empty = argument.replace("CELL", CELL);
            cases.push((format!("=AVERAGE(5,{empty})"), average));
            cases.push((format!("=MEDIAN(5,{empty})"), average));
            let flag = argument.replace("CELL", "Data!F1");
            cases.push((format!("=SUM(5,{flag})"), sum));
        }
    }
    for (formula, expected) in [
        ("=LET(a,Data!F9,AVERAGE(5,a))", "5"),
        ("=LET(a,Data!F1,SUM(5,a))", "5"),
        ("=LET(a,Data!F2,SUM(5,a))", "5"),
        ("=SUM(5,IF(TRUE,Data!F2))", "5"),
        ("=LAMBDA(a,AVERAGE(5,a))(Data!F9)", "5"),
        ("=COUNT(VLOOKUP(1,Data!A1:F1,5,FALSE))", "1"),
        ("=COUNTA(LOOKUP(1,Data!A1,Data!E1))", "1"),
        ("=ISBLANK(VLOOKUP(1,Data!A1:F1,5,FALSE))", "TRUE"),
    ] {
        cases.push((formula.to_owned(), expected));
    }

    let (mut store, report) = data_workbook(2, cases.len());
    let data = report + 1;
    store.set_bool(data, 0, 5, true, 0);
    store.set_string(data, 1, 5, "7", 0);
    assert_formulas(&mut store, report, 0, &cases);
}
