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
fn rows_and_columns_end_where_excels_do() {
    assert_eq!(Row::new(1_048_575).map(Row::index), Some(1_048_575));
    assert_eq!(Row::new(1_048_576), None);
    assert_eq!(Col::new(16_383).map(Col::index), Some(16_383));
    assert_eq!(Col::new(16_384), None);
}

/// Each cell of `area` is in one piece, or in a hole, but never in both.
fn assert_without_all(area: Area, holes: &[Area]) {
    let pieces = area.without_all(holes);
    for row in 0..9 {
        for column in 0..9 {
            let at = cell(row, column);
            let left = area.contains(at) && !holes.iter().any(|hole| hole.contains(at));
            let found = pieces.iter().filter(|piece| piece.contains(at)).count();
            assert_eq!(
                found,
                usize::from(left),
                "{at:?} of {area:?} without {holes:?}: {pieces:?}"
            );
        }
    }
}

#[test]
fn an_area_without_holes_keeps_each_other_cell_once() {
    let area = Area::new(cell(1, 1), cell(6, 6));

    let corners = (0..8).flat_map(|top| (0..8).map(move |left| (top, left)));
    let holes: Vec<Area> = corners
        .flat_map(|(top, left)| {
            [(0, 0), (0, 3), (2, 0), (7, 7)]
                .map(|(rows, columns)| Area::new(cell(top, left), cell(top + rows, left + columns)))
        })
        .collect();
    for one in &holes {
        for other in &holes {
            assert_without_all(area, &[*one, *other]);
        }
    }

    let mut state: u32 = 1;
    let mut below = |limit: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % limit
    };
    for count in 0_u32..2_000 {
        let holes: Vec<Area> = (0..count % 12)
            .map(|_| {
                let (row, column) = (below(8), below(8));
                Area::new(cell(row, column), cell(row + below(3), column + below(3)))
            })
            .collect();
        assert_without_all(area, &holes);
    }
}

#[test]
fn holes_below_each_other_leave_one_area_on_each_side() {
    let area = Area::new(cell(0, 0), cell(8, 8));
    let holes: Vec<Area> = (2..7)
        .map(|row| Area::new(cell(row, 4), cell(row, 4)))
        .collect();
    assert_eq!(
        area.without_all(&holes),
        [
            Area::new(cell(0, 0), cell(1, 8)),
            Area::new(cell(2, 0), cell(6, 3)),
            Area::new(cell(2, 5), cell(6, 8)),
            Area::new(cell(7, 0), cell(8, 8)),
        ]
    );
}

#[test]
fn an_area_may_end_with_the_sheet() {
    let sheet = Area::new(cell(0, 0), cell(1_048_575, 16_383));
    let corner = Area::new(cell(1_048_575, 16_383), cell(1_048_575, 16_383));
    assert_eq!(sheet.without_all(&[sheet]), []);
    assert_eq!(
        sheet.without_all(&[corner]),
        [
            Area::new(cell(0, 0), cell(1_048_574, 16_383)),
            Area::new(cell(1_048_575, 0), cell(1_048_575, 16_382)),
        ]
    );
}
