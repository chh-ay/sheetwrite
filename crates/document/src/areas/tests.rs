use super::*;
use sheetwrite_base::{Col, Row};

fn area([row, column, rows, columns]: [u32; 4]) -> Area {
    let cell = |at_row, at_column| CellPos {
        row: Row::new(at_row).unwrap(),
        col: Col::new(at_column).unwrap(),
    };
    Area::new(
        cell(row, column),
        cell(row + rows - 1, column + columns - 1),
    )
}

/// Few areas on a small sheet, so that lists with and without an overlap are both common.
#[test]
fn an_overlap_is_found_just_as_by_comparing_every_pair() {
    let mut state = 0x2545_F491_u32;
    let mut below = |limit: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % limit
    };

    let mut found = [0; 2];
    for _ in 0..4_000 {
        let count = 2 + below(5);
        let areas: Vec<_> = (0..count)
            .map(|_| area([below(12), below(12), 1 + below(6), 1 + below(6)]))
            .collect();
        let mut pairs = areas
            .iter()
            .enumerate()
            .flat_map(|(place, one)| areas[place + 1..].iter().map(move |other| (one, other)));
        let expected = pairs.any(|(one, other)| one.intersects(*other));

        assert_eq!(has_overlap(&areas), expected, "{areas:?}");
        found[usize::from(expected)] += 1;
    }
    assert!(found.iter().all(|&count| count > 400), "{found:?}");
}
