use super::{restyled, JudgedCells, SheetArea, StyleRuns};
use crate::document::ids::SheetId;
use crate::edit::edits::plan::tests::model::area;

#[test]
fn nothing_is_changed_beyond_the_open_cells() {
    let cells = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: area((0, 0), (3, 1)),
    };
    let closed = vec![area((2, 0), (3, 1))];
    let open = JudgedCells { cells, closed }.open();

    let [upper] = open.as_slice() else {
        panic!("rows 1 and 2 are one piece");
    };
    for (last_row, is_allowed) in [(0, true), (1, true), (2, false)] {
        let styled = StyleRuns::uniform(area((0, 0), (last_row, 1)), 1);
        let change = restyled(upper.cells(), styled);
        assert_eq!(change.is_some(), is_allowed, "{last_row}");
    }
}
