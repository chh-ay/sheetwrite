use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;

use super::{FilterColumn, FilterColumns, SheetFilter};
use crate::table::sort_keys::SortKeys;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row - 1).unwrap(),
        col: Col::new(column - 1).unwrap(),
    }
}

/// The area `A1:C14` with a condition on column B, as in Excel's recorded cases.
fn recorded_filter() -> SheetFilter {
    let column = FilterColumn {
        column: cell(1, 2).col,
        condition: None,
        hides_button: true,
    };
    let columns = FilterColumns::new(vec![column]).unwrap();
    SheetFilter::new(
        Area::new(cell(1, 1), cell(14, 3)),
        columns,
        SortKeys::default(),
    )
    .unwrap()
}

/// The first and last cell, then the filtered columns, each counted from 1.
fn shown(filter: &SheetFilter) -> String {
    let (first, last) = (filter.area().first(), filter.area().last());
    let filtered = filter.columns().as_slice().iter();
    let columns: Vec<_> = filtered
        .map(|one| (one.column.index() + 1).to_string())
        .collect();
    format!(
        "{},{} {},{} [{}]",
        first.row.index() + 1,
        first.col.index() + 1,
        last.row.index() + 1,
        last.col.index() + 1,
        columns.join(" ")
    )
}

/// Recorded in Excel 16.0 build 20625.
#[test]
fn a_filter_follows_its_header_and_a_condition_its_column() {
    let one = |axis, line: u32| Lines::new(axis, line - 1, 1).unwrap();
    let insert = |axis, line| Shift::Lines(LineShift::Insert(one(axis, line)));
    let remove = |axis, line| Shift::Lines(LineShift::Remove(one(axis, line)));
    let cut = Cut::new(recorded_filter().area(), cell(1, 5)).unwrap();

    for (shift, expected) in [
        (insert(Axis::Row, 8), Some("1,1 15,3 [2]")),
        (insert(Axis::Row, 1), Some("2,1 15,3 [2]")),
        (remove(Axis::Row, 1), None),
        (remove(Axis::Column, 2), Some("1,1 14,2 []")),
        (remove(Axis::Column, 1), Some("1,1 14,2 [1]")),
        (insert(Axis::Column, 2), Some("1,1 14,4 [3]")),
        (Shift::Cut(cut), Some("1,1 14,3 [2]")),
    ] {
        let after = recorded_filter().after_shift(shift);
        assert_eq!(after.as_ref().map(shown).as_deref(), expected, "{shift:?}");
    }
}

/// Recorded in Excel 16.0 build 20625, with the filter on `A1:C10` there.
#[test]
fn cells_that_shift_move_a_filter_only_across_its_whole_width() {
    let part = |shift, first: u32, last: u32| {
        let axis = match shift {
            LineShift::Insert(lines) | LineShift::Remove(lines) => lines.axis().other(),
            LineShift::Move(_) => unreachable!("cells don't move this way"),
        };
        let across = Lines::between(axis, first - 1, last - 1).unwrap();
        Shift::Part(PartShift::new(shift, across).unwrap())
    };
    let one = |axis, line: u32| Lines::new(axis, line - 1, 1).unwrap();
    let up = |row, first, last| part(LineShift::Remove(one(Axis::Row, row)), first, last);
    let down = |row, first, last| part(LineShift::Insert(one(Axis::Row, row)), first, last);
    let left = |column, last| part(LineShift::Remove(one(Axis::Column, column)), 1, last);

    let same = Some("1,1 14,3 [2]");
    for (name, shift, expected) in [
        ("E1 up", up(1, 5, 5), same),
        ("A1 up", up(1, 1, 1), same),
        ("B1 up", up(1, 2, 2), same),
        ("A1:C1 up", up(1, 1, 3), None),
        ("A1:E1 up", up(1, 1, 5), None),
        ("A5 up", up(5, 1, 1), same),
        ("A5:C5 up", up(5, 1, 3), Some("1,1 13,3 [2]")),
        ("A1:A14 left", left(1, 14), same),
        ("B1:B14 left", left(2, 14), same),
        ("B1:B4 left", left(2, 4), same),
        ("A1:C1 down", down(1, 1, 3), Some("2,1 15,3 [2]")),
        ("A5:C5 down", down(5, 1, 3), Some("1,1 15,3 [2]")),
    ] {
        let after = recorded_filter().after_shift(shift);
        assert_eq!(after.as_ref().map(shown).as_deref(), expected, "{name}");
    }
}

#[test]
fn a_column_outside_the_area_is_refused() {
    let own = recorded_filter();
    let narrow = Area::new(cell(1, 3), cell(14, 3));
    let filter = SheetFilter::new(narrow, own.columns().clone(), SortKeys::default());
    assert_eq!(filter, None);
}
