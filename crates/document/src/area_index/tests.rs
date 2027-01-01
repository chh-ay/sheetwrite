use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, CellPos, Col, Row};

use super::AreaIndex;

fn area(rows: (u32, u32), columns: (u32, u32)) -> Area {
    let at = |row, column| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    Area::new(at(rows.0, columns.0), at(rows.1, columns.1))
}

#[test]
fn a_tall_area_does_not_make_every_question_look_at_the_low_ones() {
    let low = (0..4_000).map(|row| area((row, row), (0, 0)));
    let index: AreaIndex = low.chain([area((0, 3_999), (1, 1))]).collect();

    let asked = area((3_000, 3_000), (0, 1));

    assert_eq!(index.meeting(asked).count(), 2);
    assert!(index.near(asked).count() <= 3);
}

#[test]
fn areas_of_every_height_are_found_where_they_meet() {
    let mut all = Vec::new();
    for height in [1, 2, 3, 4, 5, 8, 9, 40] {
        for first in [0, 1, 7, 30] {
            all.push(area(
                (first, first + height - 1),
                (first % 3, first % 3 + 1),
            ));
        }
    }
    let index: AreaIndex = all.iter().copied().collect();

    for first in 0..45 {
        for last in [first, first + 1, first + 6] {
            for column in 0..4 {
                let asked = area((first, last), (column, column));
                let found: FxHashSet<_> = index.meeting(asked).collect();
                let expected = all.iter().copied().filter(|own| own.intersects(asked));
                assert_eq!(found, expected.collect(), "{asked:?}");
            }
        }
    }
}
