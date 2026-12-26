use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::{PageBreaks, PageSetup, TitleRows};
use crate::address::areas::Areas;

fn rows(first: u32, last: u32) -> Lines {
    Lines::between(Axis::Row, first - 1, last - 1).unwrap()
}

fn with_breaks(before_rows: &[u32]) -> PageSetup {
    let lines = before_rows.iter().map(|row| row - 1).collect();
    PageSetup {
        row_breaks: PageBreaks::new(lines),
        ..PageSetup::default()
    }
}

/// Recorded in Excel 16.0 build 20625. A break is named by the row after it.
#[test]
fn a_page_break_goes_with_the_row_after_it() {
    let move_6_before_12 = LineShift::Move(LineMove::new(rows(6, 6), 10).unwrap());
    for (before, shift, after) in [
        (&[6][..], LineShift::Insert(rows(3, 3)), &[7][..]),
        (&[6], LineShift::Insert(rows(6, 6)), &[7]),
        (&[6], LineShift::Remove(rows(6, 6)), &[]),
        (&[6, 9], LineShift::Remove(rows(5, 7)), &[6]),
        (&[6], move_6_before_12, &[11]),
    ] {
        let mut expected = with_breaks(after);
        if after.is_empty() {
            expected.row_breaks = None;
        }

        let shifted = with_breaks(before).after_shift(Shift::Lines(shift));
        assert_eq!(shifted, expected, "{before:?} {shift:?}");
    }
}

/// Recorded in Excel 16.0 build 20625, with the area `A1:C10` and two title rows.
#[test]
fn print_areas_and_titles_follow_like_references() {
    let setup = |last_row: u32, titles: Option<u32>| {
        let last = CellPos {
            row: Row::new(last_row - 1).unwrap(),
            col: Col::new(2).unwrap(),
        };
        let first = CellPos {
            row: Row::new(0).unwrap(),
            col: Col::new(0).unwrap(),
        };
        PageSetup {
            areas: Areas::new(vec![Area::new(first, last)]),
            title_rows: titles.and_then(|last_title| TitleRows::new(0, last_title - 1)),
            ..PageSetup::default()
        }
    };

    let before = setup(10, Some(2));
    let insert = Shift::Lines(LineShift::Insert(rows(2, 2)));
    assert_eq!(before.after_shift(insert), setup(11, Some(3)));

    let remove = Shift::Lines(LineShift::Remove(rows(1, 2)));
    assert_eq!(before.after_shift(remove), setup(8, None));
}
