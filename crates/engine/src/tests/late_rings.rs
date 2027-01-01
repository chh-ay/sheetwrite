//! Three spills that size each other can have two states of rest, and an edited sheet can
//! be in another one than a new sheet with the same contents. These eight of 20,000 random
//! sheets are known. In both states each value fits the others, or a loop is listed.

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
