use crate::area::{Area, CellPos, Col, Row};

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

#[test]
fn an_area_is_the_same_from_any_two_opposite_corners() {
    let area = Area::new(cell(2, 1), cell(5, 3));
    assert_eq!(Area::new(cell(5, 3), cell(2, 1)), area);
    assert_eq!(Area::new(cell(2, 3), cell(5, 1)), area);
    assert_eq!((area.first(), area.last()), (cell(2, 1), cell(5, 3)));
}

#[test]
fn an_area_ends_with_its_last_row_and_column() {
    let area = Area::new(cell(2, 1), cell(5, 3));
    for inside in [cell(2, 1), cell(2, 3), cell(5, 1), cell(5, 3)] {
        assert!(area.contains(inside), "{inside:?}");
    }
    for outside in [cell(1, 2), cell(6, 2), cell(3, 0), cell(3, 4)] {
        assert!(!area.contains(outside), "{outside:?}");
    }
}

#[test]
fn areas_that_only_touch_share_no_cell() {
    let area = Area::new(cell(2, 1), cell(5, 3));
    assert!(area.intersects(Area::new(cell(5, 3), cell(9, 9))));
    assert!(!area.intersects(Area::new(cell(6, 1), cell(9, 3))));
    assert!(!area.intersects(Area::new(cell(2, 4), cell(5, 9))));
    assert!(!area.intersects(Area::new(cell(0, 2), cell(1, 9))));
}

#[test]
fn the_last_number_is_no_row_or_column() {
    assert_eq!(Row::new(u32::MAX), None);
    assert_eq!(Col::new(u32::MAX), None);
    assert_eq!(Row::new(u32::MAX - 1).map(Row::index), Some(u32::MAX - 1));
}
