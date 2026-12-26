use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;

use super::count_after_shift;

/// Recorded in Excel 16.0 build 20625 with three frozen rows.
#[test]
fn the_freeze_line_follows_the_rows_before_it() {
    let rows = |first, last| Lines::between(Axis::Row, first - 1, last - 1).unwrap();
    let put_before =
        |row: u32, before: u32| LineShift::Move(LineMove::new(rows(row, row), before - 2).unwrap());

    for (shift, expected) in [
        (LineShift::Insert(rows(2, 2)), 4),
        (LineShift::Insert(rows(4, 4)), 3),
        (LineShift::Remove(rows(2, 2)), 2),
        (LineShift::Remove(rows(1, 5)), 1),
        (put_before(2, 9), 2),
    ] {
        assert_eq!(count_after_shift(3, shift), expected, "{shift:?}");
    }
}
