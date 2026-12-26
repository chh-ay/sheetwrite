use std::collections::BTreeSet;

use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::{corners, OthersCells, CHUNK_MAX};
use crate::document::ids::SheetId;

fn cell(row: u32, column: u32) -> Area {
    let place = CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };

    Area::new(place, place)
}

/// The row at a step, and how many steps there are.
type Order = fn(u32, u32) -> u32;

/// More than four chunks of cells in this order, some of them twice.
#[test]
fn each_cell_is_kept_once_and_from_the_top_in_any_order() {
    let count = u32::try_from(CHUNK_MAX).unwrap() * 4 + 3;
    let orders: [Order; 3] = [
        |step, _| step,
        |step, count| count - 1 - step,
        // 1009 is prime and no divisor of the count, so this visits every row.
        |step, count| step * 1009 % count,
    ];
    let sheet = SheetId::new("data").unwrap();

    for order in orders {
        let mut cells = OthersCells::default();
        let mut expected = BTreeSet::new();
        for step in 0..count {
            for area in [cell(order(step, count), step % 3), cell(step % 40, 0)] {
                cells.add(sheet.clone(), area);
                expected.insert(corners(area));
            }
        }

        let kept: Vec<_> = cells.on_sheet(&sheet).map(corners).collect();
        assert!(kept.iter().eq(&expected));
        let (_, areas) = &cells.0[0];
        assert!(areas.0.len() > 4);
        assert!(areas
            .0
            .iter()
            .all(|chunk| (1..=CHUNK_MAX).contains(&chunk.len())));
    }
}
