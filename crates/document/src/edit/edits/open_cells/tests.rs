use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::open_cells;
use crate::document::tests::Random;

fn area(rows: (u32, u32), columns: (u32, u32)) -> Area {
    let cell = |row, column| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    Area::new(cell(rows.0, columns.0), cell(rows.1, columns.1))
}

/// Each open cell is in one part, and no closed cell in any.
#[test]
fn parts_the_cells_as_looking_at_each_one_does() {
    let mut random = Random(7);

    for _ in 0..3_000 {
        let mut ends = |count: u32| {
            let first = random.below(count);
            (first, first + random.below(count - first))
        };
        let all = area(ends(7), ends(6));
        let place_count = ends(6).0;
        let closed: Vec<Area> = (0..place_count).map(|_| area(ends(7), ends(6))).collect();
        let open = open_cells(all, &closed);

        for row in 0..7 {
            for column in 0..6 {
                let cell = area((row, row), (column, column));
                let is_open = all.covers(cell) && !closed.iter().any(|place| place.covers(cell));
                let count = open.iter().filter(|part| part.covers(cell)).count();
                assert_eq!(count, usize::from(is_open), "{all:?} without {closed:?}");
            }
        }
    }
}

#[test]
fn rows_that_are_open_alike_stay_together() {
    let all = area((0, 9), (0, 3));

    assert_eq!(open_cells(all, &[]), [all]);
    assert_eq!(open_cells(all, &[all]), []);
    assert_eq!(
        open_cells(all, &[area((4, 4), (0, 3))]),
        [area((0, 3), (0, 3)), area((5, 9), (0, 3))]
    );
    assert_eq!(
        open_cells(all, &[area((2, 4), (0, 0)), area((5, 7), (0, 0))]),
        [
            area((0, 1), (0, 3)),
            area((2, 7), (1, 3)),
            area((8, 9), (0, 3))
        ]
    );
}

/// Each column is closed down to a row of its own, in a random order. Starting
/// all columns again at each of these rows would give hundreds of thousands of
/// parts.
#[test]
fn a_part_goes_on_when_only_other_columns_change() {
    let mut random = Random(3);
    let count = 1_000;
    let mut depths: Vec<u32> = (0..count).collect();
    for place in (1..count).rev() {
        depths.swap(
            usize_from_u32(place),
            usize_from_u32(random.below(place + 1)),
        );
    }

    let closed: Vec<Area> = (0..)
        .zip(&depths)
        .map(|(column, &depth)| area((0, depth), (column, column)))
        .collect();
    let part_count = open_cells(area((0, 2_000), (0, count - 1)), &closed).len();

    assert!(part_count <= 3 * closed.len(), "{part_count} parts");
}
