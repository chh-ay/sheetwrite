//! Spills whose sizes depend on each other, which close a ring with some sizes and open it
//! with others.

use super::loops::{enter, orders, Shown, TypedCell};
use super::*;

const COLUMNS: [usize; 3] = [3, 7, 11];

/// Each step enters cells; an empty text clears one.
type Steps = &'static [&'static [(&'static str, &'static str)]];

/// The rows that D1, H1 and L1 have, and the columns of the listed loop.
type State = ([usize; 3], &'static [u32]);

/// What each sheet shows after its steps, and when it's entered at once.
const STATES: [[State; 2]; 8] = [
    [([1, 1, 25], &[]), ([1, 1, 1], &[3, 7, 11])],
    [([1, 1, 6], &[]), ([2, 15, 1], &[])],
    [([3, 1, 9], &[]), ([45, 4, 1], &[])],
    [([4, 1, 1], &[7, 11]), ([4, 3, 38], &[])],
    [([1, 1, 20], &[]), ([10, 43, 1], &[])],
    [([1, 1, 8], &[]), ([44, 7, 1], &[])],
    [([1, 1, 32], &[]), ([37, 4, 1], &[])],
    [([0, 2, 13], &[]), ([0, 1, 1], &[7, 11])],
];

const SHEETS: [Steps; 8] = [
    &[
        &[("H1", "=SEQUENCE(MAX(1,16-COUNT(L3:L34)))")],
        &[("L1", "=SEQUENCE(1+MAX(0,MIN($A$3,24-COUNT(D2:D41))))")],
        &[("D1", "=SEQUENCE(IF(H4=\"\",$A$3+1,20))")],
    ],
    &[
        &[("L1", "=SEQUENCE(1+MAX(0,MIN($A$3,5-COUNT(H4:H18))))")],
        &[("D1", "=SEQUENCE(1+COUNTBLANK(L2:L2))")],
        &[("H1", "=SEQUENCE(IF(D2=\"\",$A$3+1,15))")],
    ],
    &[
        &[("H1", "=SEQUENCE(1+COUNTBLANK(L3:L5))"), ("A1", "12")],
        &[("L1", "=SEQUENCE(MAX(1,9-COUNT(D4:D44)))"), ("A1", "2")],
        &[("D1", "=SEQUENCE(IF(H2=\"\",$A$1+1,45))")],
    ],
    &[
        &[
            ("H1", "=SEQUENCE(MAX(1,38-COUNT(L4:L53)))"),
            ("L1", "=SEQUENCE(MAX(1,34-COUNT(H2:H23)))"),
        ],
        &[
            ("L1", "=SEQUENCE(1+MAX(0,MIN($A$2,37-COUNT(H4:H37))))"),
            ("A1", "3"),
        ],
        &[("D1", "=SEQUENCE(1+MAX(0,MIN($A$1,20-COUNT(L4:L17))))")],
    ],
    &[
        &[
            ("L1", "=SEQUENCE(MAX(1,20-COUNT(H2:H21)))"),
            ("D1", "=SEQUENCE(1+COUNTBLANK(L3:L4))"),
        ],
        &[("D1", "=SEQUENCE(1+MAX(0,MIN($A$2,9-COUNT(L2:L36))))")],
        &[("H1", "=SEQUENCE(IF(D4=\"\",$A$3+1,43))")],
    ],
    &[
        &[("H1", "=SEQUENCE(1+MAX(0,MIN($A$2,6-COUNT(L2:L21))))")],
        &[("L1", "=SEQUENCE(MAX(1,8-COUNT(D4:D24)))")],
        &[("D1", "=SEQUENCE(IF(H4=\"\",$A$3+1,44))"), ("A1", "6")],
    ],
    &[
        &[("L1", "=SEQUENCE(MAX(1,32-COUNT(D3:D45)))")],
        &[("H1", "=SEQUENCE(1+COUNTBLANK(L2:L4))")],
        &[("D1", "=SEQUENCE(IF(H4=\"\",$A$3+1,37))")],
    ],
    &[
        &[("D1", "=SEQUENCE(IF(L2=\"\",$A$2+1,44))")],
        &[("H1", "=SEQUENCE(1+MAX(0,MIN($A$1,12-COUNT(L3:L51))))")],
        &[("L1", "=SEQUENCE(MAX(1,13-COUNT(H4:H52)))"), ("A3", "3")],
        &[("D1", "")],
    ],
];

fn state_after(steps: &[&[(&str, &str)]]) -> ([usize; 3], Vec<u32>) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(14, 70);
    for step in steps {
        for &(cell, text) in *step {
            let column = usize::from(cell.as_bytes()[0] - b'A');
            let row: usize = cell[1..].parse().unwrap();
            match text.parse::<f64>() {
                Ok(number) => store.set_number(sheet, row - 1, column, number, 0),
                Err(_) if text.is_empty() => store.clear_cell(sheet, row - 1, column, 0),
                Err(_) => {
                    store.set_formula(sheet, row - 1, column, text, 0);
                }
            }
        }
        store.commit_sources();
    }

    let alone = store.check_alone();
    assert!(alone.wrong.is_empty(), "{steps:?}: {:?}", alone.wrong);
    let listed = store.circular_references();
    let mut in_loop = Vec::new();
    let mut at = 0;
    while let Some(&count) = listed.get(at) {
        let cells = listed[at + 1..][..count as usize * 3].chunks(3);
        in_loop.extend(cells.map(|cell| cell[2]));
        at += 1 + count as usize * 3;
    }

    // Each sequence begins with 1, so anything else comes from a loop.
    for column in COLUMNS {
        let first = shown(&store, sheet, 0, column);
        let is_listed = in_loop.contains(&(column as u32));
        let is_a_sequence = first.is_empty() || first == "1";
        assert!(
            is_a_sequence != is_listed,
            "column {column} shows {first:?} in {steps:?}, listed {in_loop:?}"
        );
    }
    let filled = |column: usize| {
        let is_filled = |row: &usize| !shown(&store, sheet, *row, column).is_empty();
        (0..70).filter(is_filled).count()
    };
    (COLUMNS.map(filled), in_loop)
}

/// Three spills that size each other can have two states of rest, and an edited sheet can
/// be in another one than a new sheet with the same contents. These eight of 20,000
/// random sheets are known. In both states each value fits the others, or a loop is
/// listed.
#[test]
fn two_states_of_rest_each_fit_or_list_their_loop() {
    for (steps, states) in SHEETS.into_iter().zip(STATES) {
        let mut contents = std::collections::BTreeMap::new();
        for &(cell, text) in steps.iter().copied().flatten() {
            contents.insert(cell, text);
        }
        let at_once: Vec<(&str, &str)> = contents.into_iter().collect();
        let shown = [state_after(steps), state_after(&[&at_once])];
        let expected = states.map(|(rows, in_loop)| (rows, in_loop.to_vec()));
        assert_eq!(shown, expected, "{steps:?}");
    }
}

/// Two spills whose sizes depend on each other close a ring with their first sizes. It
/// is a loop only if it is still closed once the sizes no longer change.
#[test]
fn a_ring_through_sizes_is_a_loop_only_if_it_stays_closed() {
    type Case = (
        [TypedCell; 2],
        &'static [(usize, usize, &'static str)],
        &'static [u32],
    );
    let cases: [Case; 4] = [
        // D3 is filled only until H1 fills H5 and H6.
        (
            [
                (0, 3, "=SEQUENCE(1+COUNTBLANK(H5:H6))"),
                (0, 7, "=SEQUENCE(6+COUNT(D3))"),
            ],
            &[(0, 3, "1"), (1, 3, ""), (5, 7, "6"), (6, 7, "")],
            &[],
        ),
        (
            [
                (0, 1, "=SEQUENCE(IF(E3=\"\",3,1))"),
                (0, 4, "=SEQUENCE(4+N(OFFSET(B1,2,0)))"),
            ],
            &[(0, 1, "1"), (1, 1, ""), (3, 4, "4"), (4, 4, "")],
            &[],
        ),
        // The same with one total for each reference of a list.
        (
            [
                (
                    0,
                    1,
                    "=SUBTOTAL(9,OFFSET(A1,SEQUENCE(IF(E3=\"\",3,1))-1,0))",
                ),
                (0, 4, "=SEQUENCE(4+N(OFFSET(B1,2,0)))"),
            ],
            &[(0, 1, "0"), (1, 1, ""), (3, 4, "4"), (4, 4, "")],
            &[],
        ),
        // D2 is filled while H5 is empty, and H5 while D2 is filled.
        (
            [
                (0, 3, "=SEQUENCE(1+COUNTBLANK(H5))"),
                (0, 7, "=SEQUENCE(4+COUNT(D2))"),
            ],
            &[(0, 3, "0"), (1, 3, ""), (0, 7, "0"), (1, 7, "")],
            &[2, 0, 0, 3, 0, 0, 7],
        ),
    ];
    for (formulas, expected, listed) in cases {
        for (typed, step) in orders(&formulas)
            .into_iter()
            .flat_map(|typed| [(typed.clone(), 1), (typed, 2)])
        {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(8, 10);
            for cells in typed.chunks(step) {
                enter(&mut store, sheet, cells);
            }
            for &(row, column, value) in expected {
                let cell = shown(&store, sheet, row, column);
                assert_eq!(cell, value, "{row}, {column}, {step} at a time: {typed:?}");
            }
            assert_eq!(store.circular_references(), listed, "{typed:?}");
        }
    }
}

/// A call fills one cell for each reference of a list, which the arguments that take
/// one value don't tell. Each formula here reads a cell that only the list fills.
#[test]
fn a_list_of_references_fills_its_cells_before_they_are_read() {
    let cases: [[TypedCell; 3]; 3] = [
        [
            (0, 3, "=SUBTOTAL(9,OFFSET(A1,{0;1;2},0))"),
            (0, 5, "=SEQUENCE(D3)"),
            (0, 7, "=SUM(F1:F9)"),
        ],
        [
            (0, 3, "=SUBTOTAL(9,TAKE(A3:B3,{1;1;1},1))"),
            (0, 5, "=SEQUENCE(D3)"),
            (0, 7, "=SUM(F1:F9)"),
        ],
        // The list's own positions come from another spill.
        [
            (0, 7, "=SUM(D1#)*6/12"),
            (0, 3, "=COUNTIF(OFFSET(A1,F1#-1,0),\">0\")+3"),
            (0, 5, "=SEQUENCE(3)"),
        ],
    ];
    for formulas in cases {
        for (typed, step) in orders(&formulas)
            .into_iter()
            .flat_map(|typed| [(typed.clone(), 1), (typed, 3)])
        {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(8, 10);
            for (row, number) in [1.0, 2.0, 3.0].into_iter().enumerate() {
                store.set_number(sheet, row, 0, number, 0);
            }
            for cells in typed.chunks(step) {
                enter(&mut store, sheet, cells);
            }
            assert_eq!(
                shown(&store, sheet, 0, 7),
                "6",
                "{step} at a time: {typed:?}"
            );

            store.set_number(sheet, 2, 0, 0.0, 0);
            store.commit_sources();
            store.set_number(sheet, 2, 0, 3.0, 0);
            store.commit_sources();
            assert_eq!(shown(&store, sheet, 0, 7), "6", "changed twice: {typed:?}");
            assert!(store.circular_references().is_empty(), "{typed:?}");
        }
    }
}

/// What D1 and H1 and the cells below them show, and the cells of each loop.
fn rings_shown(store: &mut CellStore, sheet: u32) -> Shown {
    let cells = (0..60).flat_map(|row| [(row, 3), (row, 7)]);
    let values = cells.map(|(row, column)| shown(store, sheet, row, column));
    Shown {
        values: values.collect(),
        loops: store.circular_references(),
    }
}

/// A ring can have more than one state of rest, and can need more rounds than it gets.
/// An edited sheet shows what the same sheet shows when it's entered at once.
#[test]
fn an_edited_ring_rests_where_a_new_one_does() {
    // With 1 in A1, both have 3 rows and would keep them.
    let with_two_rests = [
        (0, 3, "=SEQUENCE(IF(A1=1,3,IF(H3<>\"\",3,1)))"),
        (0, 7, "=SEQUENCE(IF(D3=\"\",1,3))"),
    ];
    // D1 loses a row in each round, as many as A1 says.
    let with_a_late_rest = [
        (0, 3, "=SEQUENCE(1+MAX(0,MIN(A1,48-COUNT(H2:H60))))"),
        (0, 7, "=SEQUENCE(50-COUNT(D2:D40))"),
    ];
    let entered = |formulas: &[TypedCell], step: usize, first: u32| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 60);
        store.set_number(sheet, 0, 0, f64::from(first), 0);
        for cells in formulas.chunks(step) {
            enter(&mut store, sheet, cells);
        }
        (store, sheet)
    };

    let mut are_loops = Vec::new();
    for formulas in [with_two_rests, with_a_late_rest] {
        for last in 0..15 {
            let (mut new, sheet) = entered(&formulas, 2, last);
            let expected = rings_shown(&mut new, sheet);
            are_loops.push(!expected.loops.is_empty());
            for (typed, first) in orders(&formulas)
                .into_iter()
                .flat_map(|typed| [0, 1, 5, 14].map(|first| (typed.clone(), first)))
            {
                let (mut store, edited) = entered(&typed, 1, first);
                store.set_number(edited, 0, 0, f64::from(last), 0);
                store.commit_sources();
                let after_number = rings_shown(&mut store, edited);
                assert_eq!(
                    after_number, expected,
                    "A1 from {first} to {last}: {typed:?}"
                );

                let (row, column, _) = typed[0];
                store.set_number(edited, row, column, 2.0, 0);
                store.commit_sources();
                enter(&mut store, edited, &typed[..1]);
                let typed_again = rings_shown(&mut store, edited);
                assert_eq!(typed_again, expected, "{last}, typed again: {typed:?}");
            }
        }
    }
    let late = &are_loops[15..];
    assert!(!late[1] && late[14], "the limit lies between: {late:?}");
    assert_eq!(are_loops[..15], [false; 15]);
}
