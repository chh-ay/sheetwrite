use sheetwrite_base::{CellPos, Col, Row};

use super::*;

fn area(top: u32, left: u32, bottom: u32, right: u32) -> Area {
    let cell = |row, column| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    Area::new(cell(top, left), cell(bottom, right))
}

#[test]
fn only_cells_with_a_style_are_written() {
    // Three rows, and column after column: the first two alike, the third not.
    let columns = [
        [Some(4), Some(5), None],
        [Some(4), Some(4), None],
        [Some(4), None, Some(4)],
    ];
    let runs = StyleRuns::new(area(1, 1, 3, 3), columns.into_iter().flatten()).unwrap();
    let expected = [area(1, 1, 2, 2), area(1, 3, 1, 3), area(3, 3, 3, 3)];
    assert_eq!(runs.written_areas(), expected);

    let whole = area(0, 0, 1_048_575, 16_383);
    assert_eq!(StyleRuns::uniform(whole, 4).written_areas(), [whole]);
    let none = StyleRuns::new(area(0, 0, 1, 0), [None, None]).unwrap();
    assert_eq!(none.written_areas(), []);
}
