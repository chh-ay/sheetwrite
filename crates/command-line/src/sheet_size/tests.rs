use sheetwrite_base::{Area, CellPos, Col, Row};

use super::AreasByRow;

/// On 8 rows by 8 columns, so that areas overlap, touch and lie within each other.
#[test]
fn areas_by_row_contain_what_one_of_them_contains() {
    let cell = |row: u32, column: u32| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    let mut state = 7_u32;
    let mut below = |end: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % end
    };

    for count in (0..6).cycle().take(600) {
        let areas: Vec<Area> = (0..count)
            .map(|_| {
                let (row, column) = (below(8), below(8));
                let last = cell(row + below(8 - row), column + below(8 - column));
                Area::new(cell(row, column), last)
            })
            .collect();
        let by_row = AreasByRow::new(areas.iter().copied());
        for at in (0..64).map(|place| cell(place / 8, place % 8)) {
            let expected = areas.iter().any(|area| area.contains(at));
            assert_eq!(by_row.contain(at), expected, "{areas:?} {at:?}");
        }
    }
}
