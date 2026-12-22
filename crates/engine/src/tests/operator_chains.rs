//! Long runs of operators, up to the 8,192 characters Excel allows in a
//! formula. Nesting one tree level for each operator overflowed the stack.

use super::*;
use crate::calc::{parse, serialize};

/// Half the stack of the browser build.
const STACK_BYTES: usize = 512 * 1024;
/// The column the formulas stand in, right of the numbers they read.
const FORMULA_COLUMN: usize = 1;

/// `count` times `operand`, joined by `operator`.
fn chain(operand: &str, operator: &str, count: usize) -> String {
    vec![operand; count].join(operator)
}

/// Formulas over A1:A3 = 1, 2, 3 and their values, which follow the chains
/// recorded in Excel 16.
fn recorded_cases() -> Vec<(String, String)> {
    let every_operator = "1+1-1*1/1^1&1=1<1>".repeat(445);
    let formulas = [
        (chain("1", "+", 4096), "4096".to_owned()),
        (chain("1", "-", 2048), "-2046".to_owned()),
        (chain("1", "*", 2048), "1".to_owned()),
        (chain("1", "/", 2048), "1".to_owned()),
        (chain("1", "^", 2048), "1".to_owned()),
        (chain("1", "=", 2048), "FALSE".to_owned()),
        (chain("$A$1", "&", 1638), "1".repeat(1638)),
        (every_operator[..8001].to_owned(), "TRUE".to_owned()),
        (
            format!("SUM({})", chain("$A$1:$A$3", "+", 818)),
            "4908".to_owned(),
        ),
        (format!("{}1", "-".repeat(256)), "1".to_owned()),
        (format!("{}1", "-".repeat(257)), "-1".to_owned()),
        (format!("1{}", "%".repeat(8000)), "0".to_owned()),
        (format!("{}$A$1", "@".repeat(64)), "1".to_owned()),
    ];

    formulas
        .into_iter()
        .map(|(formula, value)| (format!("={formula}"), value))
        .collect()
}

fn on_a_small_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(test)
        .expect("create the test thread")
        .join()
        .expect("the test must finish on a small stack");
}

#[test]
fn chains_of_full_length_calculate_and_move_as_in_excel() {
    on_a_small_stack(|| {
        let cases = recorded_cases();
        let expected: Vec<(&str, &str)> = cases
            .iter()
            .map(|(formula, value)| (formula.as_str(), value.as_str()))
            .collect();
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, cases.len());
        for (row, number) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            store.set_number(sheet, row, 0, number, 0);
        }

        let mismatches = formula_mismatches(&mut store, sheet, FORMULA_COLUMN, &expected);
        assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));

        // The references move with their cells, and the values stay.
        assert!(store.add_rows(sheet, 0, 1).is_some());
        store.recompute(sheet);
        for (row, (formula, value)) in cases.iter().enumerate() {
            let moved = formula.replace("$A$3", "$A$4").replace("$A$1", "$A$2");
            let source = store.formula_source(sheet, row + 1, FORMULA_COLUMN);
            assert_eq!(source, Some(moved));
            assert_eq!(&shown(&store, sheet, row + 1, FORMULA_COLUMN), value);
        }
    });
}

#[test]
fn a_chain_is_written_with_one_pair_of_parentheses() {
    on_a_small_stack(|| {
        for (source, written) in [
            ("=1+2-3+4", "=(1+2-3+4)"),
            ("=1=2<>3", "=(1=2<>3)"),
            ("=1*2*3+4*5*6", "=((1*2*3)+(4*5*6))"),
            ("=-+-A1", "=-+-(A1)"),
            ("=A1%%%", "=(A1)%%%"),
        ] {
            let tree = parse(source).expect(source);
            assert_eq!(serialize(&tree), written);
            assert_eq!(parse(written).as_ref(), Ok(&tree), "{written}");
        }

        for (formula, _) in recorded_cases() {
            let tree = parse(&formula).expect("a formula Excel accepts");
            let written = serialize(&tree);
            assert_eq!(parse(&written), Ok(tree), "{}", &written[..40]);
        }
    });
}

#[test]
fn chains_apply_from_left_to_right_to_values_and_arrays() {
    let cases = [
        ("=10-2-3-4", "1"),
        ("=2^3^2^1", "64"),
        ("=1&2&3", "123"),
        ("=3>2>1", "TRUE"),
        ("=1+NA()+1/0", "#N/A"),
        ("=---\"5\"", "-5"),
        ("=+++\"a\"", "a"),
        ("=SUM({1,2,3}*{1;10}*2-1)", "126"),
        ("=SUM(---{1,2,3})", "-6"),
        ("=COUNT({1,2}+{1,2,3}+1)", "2"),
        ("=LET(x,2,x*x*x)", "8"),
        ("=LAMBDA(x,x+x+x)(4)", "12"),
        // A written 0 selects the whole column, with signs before it too.
        ("=SUM(INDEX({1,2;3,4},---0,1))", "4"),
        // MAP refuses a calculated value after its first list.
        ("=SUM(MAP({1},1+2+3,LAMBDA(a,b,a+b)))", "#VALUE!"),
        ("=SUM(MAP({1},{2}+3+4,LAMBDA(a,b,a+b)))", "10"),
    ];
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, cases.len());

    let mismatches = formula_mismatches(&mut store, sheet, 0, &cases);

    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}
