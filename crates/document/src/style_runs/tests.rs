use sheetwrite_base::{Area, CellPos, Col, Row};

use super::{StyleRuns, StylesByPlace};
use crate::block_area::{cells_of, offset_in};

fn area((top, left): (u32, u32), (bottom, right): (u32, u32)) -> Area {
    let at = |row, column| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    Area::new(at(top, left), at(bottom, right))
}

#[test]
fn equal_neighbours_are_one_run_and_every_cell_has_a_style() {
    let cells = area((2, 1), (4, 2));

    let joined = StyleRuns::from_counts(cells, [(2, Some(5)), (2, Some(5)), (2, None)]).unwrap();
    assert_eq!(joined.runs().len(), 2);
    let one_by_one = [Some(5), Some(5), Some(5), Some(5), None, None];
    assert_eq!(StyleRuns::new(cells, one_by_one), Some(joined));

    for count in [5, 7] {
        assert_eq!(StyleRuns::from_counts(cells, [(count, None)]), None);
    }
}

/// Against asking for each cell, for every part of an area that has runs over two columns.
#[test]
fn a_part_has_the_styles_of_its_cells() {
    let whole = area((1, 1), (4, 3));
    let styles = [1, 1, 2, 2, 2, 2, 3, 1, 1, 1, 1, 2].map(|style| (style != 3).then_some(style));
    let runs = StyleRuns::new(whole, styles).unwrap();
    let by_place = StylesByPlace::new(&runs);
    let style_at = |at| {
        let offset = offset_in(whole, at);
        styles[usize::try_from(offset.column * 4 + offset.row).unwrap()]
    };

    for first in cells_of(whole) {
        for last in cells_of(whole).filter(|last| last.row >= first.row && last.col >= first.col) {
            let part = Area::new(first, last);
            let expected = StyleRuns::new(part, cells_of(part).map(style_at)).unwrap();
            assert_eq!(by_place.part(part).unwrap().into_owned(), expected);
        }
    }

    // Below the first column, the runs go on with the cells of the second one.
    for (first, last) in [
        ((4, 1), (5, 1)),
        ((4, 3), (5, 3)),
        ((0, 1), (1, 1)),
        ((1, 0), (1, 1)),
    ] {
        let half_outside = area(first, last);
        assert_eq!(by_place.part(half_outside), None);
        assert_eq!(runs.of_parts(&[(half_outside, half_outside)]), None);
    }
}
