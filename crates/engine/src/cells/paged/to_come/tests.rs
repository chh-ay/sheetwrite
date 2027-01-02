use std::collections::BTreeSet;

use super::*;

const ROWS: usize = 24;
const COLUMNS: usize = 6;

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(self.0 >> 33).unwrap() % end
    }
}

fn area(first: (usize, usize), last: (usize, usize)) -> Area {
    Area::new(
        cell_at(first.0, first.1).unwrap(),
        cell_at(last.0, last.1).unwrap(),
    )
}

/// Every answer against a set of single cells, while areas are added anywhere.
#[test]
fn it_answers_like_a_set_of_cells() {
    let mut random = Random(7);
    for _ in 0..200 {
        let mut to_come = ToCome::default();
        let mut cells = BTreeSet::new();
        for _ in 0..6 {
            let corner = |random: &mut Random| (random.below(ROWS), random.below(COLUMNS));
            let added = area(corner(&mut random), corner(&mut random));
            to_come.add(added);
            cells.extend(added.cells());

            for column in 0..COLUMNS {
                let is_in = |row: usize| cells.contains(&cell_at(row, column).unwrap());
                for row in 0..ROWS {
                    assert_eq!(to_come.contains(row, column), is_in(row));
                    let differs = (row..ROWS).find(|&below| is_in(below) != is_in(row));
                    let after = if is_in(row) { ROWS } else { usize::MAX };
                    let same_until = to_come.same_until(row, column);
                    assert_eq!(same_until, differs.unwrap_or(after), "{row} {column}");
                    for end in row + 1..=ROWS {
                        let all = (row..end).all(is_in);
                        assert_eq!(to_come.covers(column, row..end), all);
                    }
                }
            }
        }
    }
}

#[test]
fn a_sheet_without_a_source_and_one_with_nothing_else_have_no_border() {
    let none = ToCome::default();
    assert!(none.is_empty() && !none.contains(5, 1));
    assert_eq!(none.same_until(5, 1), usize::MAX);

    let whole = ToCome::whole_sheet();
    assert!(!whole.is_empty() && whole.contains(2_000_000, 1));
    assert!(whole.covers(1, 0..2_000_000));
}

#[test]
fn neighbours_are_joined() {
    let mut to_come = ToCome::default();
    for row in (0..100).rev() {
        to_come.add(area((row, 1), (row, 2)));
    }
    assert_eq!(to_come.areas(), [area((0, 1), (99, 2))]);
}
