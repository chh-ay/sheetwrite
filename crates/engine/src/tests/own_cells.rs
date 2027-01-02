//! Spills that name or read cells that they fill themselves.

use super::loops::{enter, enter_in_edits, orders, TypedCell};
use super::*;

/// A spill may name one of its own cells where its run doesn't read it.
#[test]
fn a_spill_that_names_its_own_cell_in_an_unused_branch_fills_its_cells() {
    for (formula, expected) in [
        ("=SEQUENCE(IF(D1,2,A1))", ["1", "2"]),
        ("=SEQUENCE(2,1,IF(D1,2,A1),0)", ["2", "2"]),
        ("=SEQUENCE(2,1,IF(D1,2,A2),0)", ["2", "2"]),
        ("=SEQUENCE(2,1,SUM(IF(D1,4,A1:A2))+2,1)", ["6", "7"]),
    ] {
        for iterates in [false, true] {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(4, 5);
            store.set_iterative_calculation(iterates, 100, 0.001);
            store.set_formula(sheet, 0, 0, formula, 0);
            let mut loops = Vec::new();
            for branch in [1.0, 0.0, 1.0] {
                store.set_number(sheet, 0, 3, branch, 0);
                store.commit_sources();
                loops.push(store.circular_references());
            }
            let values = [0, 1].map(|row| shown(&store, sheet, row, 0));
            assert_eq!(values, expected, "{formula}, {iterates}");
            let itself = [1, sheet, 0, 0];
            assert_eq!(loops, [&[][..], &itself, &[]], "{formula}, {iterates}");
        }
    }
}

/// OFFSET and INDIRECT can lead a spill to cells that it fills itself. It reads them as
/// empty, fills them, and is a loop. The first three are Excel's results.
#[test]
fn a_spill_led_to_its_own_cells_fills_them_and_is_a_loop() {
    type Case = (
        &'static [TypedCell],
        (usize, usize),
        &'static [&'static str],
    );
    let cases: [Case; 6] = [
        (
            &[(7, 5, "=7"), (3, 5, "=OFFSET(F6,0,0,3,1)")],
            (3, 5),
            &["0", "0", "7"],
        ),
        (
            &[(7, 6, "=7"), (3, 6, "=OFFSET(G4,1,0,4)")],
            (3, 6),
            &["0", "0", "0", "7"],
        ),
        (
            &[(8, 2, "=1"), (6, 2, "=C9+0"), (4, 2, "=OFFSET(C6,0,0,2,1)")],
            (4, 2),
            &["0", "1"],
        ),
        (
            &[(7, 5, "=7"), (3, 5, "=INDIRECT(\"F6:F8\")")],
            (3, 5),
            &["0", "0", "7"],
        ),
        (
            &[
                (
                    4,
                    2,
                    "=OFFSET(C6,0,MOD(ABS(N(A7)),4),MOD(ABS(N(D9)),3)+1,1)",
                ),
                (6, 2, "=INDIRECT(\"C9\")+1"),
                (8, 3, "=IF(N(A6)>2,SUM(A6:A5),1)"),
            ],
            (4, 2),
            &["0", "1"],
        ),
        (
            &[
                (3, 5, "=OFFSET(F6,0,0,MOD(ABS(N(D8)),3)+1,1)"),
                (6, 3, "=SEQUENCE(IF(ISERROR(E7),1,2))"),
                (7, 5, "=SEQUENCE(MOD(ABS(N(A1)),3)+1)+N(E1)"),
            ],
            (3, 5),
            &["0", "0", "1"],
        ),
    ];
    for (typed, (row, column), filled) in cases {
        for typed in orders(typed) {
            for (count, iterates) in [(1, false), (3, false), (1, true), (3, true)] {
                let mut store = CellStore::new();
                let sheet = store.add_sheet(8, 14);
                store.set_iterative_calculation(iterates, 100, 0.001);
                enter_in_edits(&mut store, sheet, &typed, count);

                let values: Vec<String> = (0..filled.len())
                    .map(|below| shown(&store, sheet, row + below, column))
                    .collect();
                assert_eq!(values, filled, "{typed:?}, iterates {iterates}");
                let itself = [1, sheet, row as u32, column as u32];
                // As in Excel, one that iterates is no circular reference.
                let listed = usize::from(!iterates) * itself.len();
                assert_eq!(
                    store.circular_references(),
                    itself[..listed],
                    "{typed:?}, iterates {iterates}"
                );
            }
        }
    }
}

/// Such a loop comes and goes with the cells that the spill fills.
#[test]
fn a_spill_is_a_loop_only_while_it_fills_a_cell_that_it_reads() {
    const SPILL: TypedCell = (3, 5, "=OFFSET(F6,0,0,D1,1)");
    let column_f = |store: &CellStore, sheet| {
        let values = (3..8).map(|row| shown(store, sheet, row, 5));
        values.collect::<Vec<_>>()
    };
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 14);
    let itself = [1, sheet, 3, 5];
    let steps: [(TypedCell, [&str; 5], bool); 8] = [
        ((7, 5, "=7"), ["", "", "", "", "7"], false),
        ((0, 3, "=3"), ["", "", "", "", "7"], false),
        (SPILL, ["0", "0", "7", "", "7"], true),
        ((7, 5, "=9"), ["0", "0", "9", "", "9"], true),
        // Two cells end above F6.
        ((0, 3, "=2"), ["0", "0", "", "", "9"], false),
        ((0, 3, "=3"), ["0", "0", "9", "", "9"], true),
        ((4, 5, "=1"), ["#SPILL!", "1", "", "", "9"], false),
        ((3, 5, "=5"), ["5", "1", "", "", "9"], false),
    ];
    let mut contents = std::collections::BTreeMap::new();
    for ((row, column, text), expected, is_loop) in steps {
        enter(&mut store, sheet, &[(row, column, text)]);
        contents.insert((row, column), text);
        let mut new = CellStore::new();
        assert_eq!(new.add_sheet(8, 14), sheet);
        let cells = contents.iter();
        let typed: Vec<TypedCell> = cells
            .map(|(&(row, column), &text)| (row, column, text))
            .collect();
        enter(&mut new, sheet, &typed);

        for kept_or_new in [&mut store, &mut new] {
            assert_eq!(column_f(kept_or_new, sheet), expected, "{typed:?}");
            let listed = usize::from(is_loop) * itself.len();
            assert_eq!(
                kept_or_new.circular_references(),
                itself[..listed],
                "{typed:?}"
            );
        }
    }
}
