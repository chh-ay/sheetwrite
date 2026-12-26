use super::rectangles::Rectangles;
use crate::convert::u32_from_usize;
use crate::sheet::sheet_handle::SheetHandle;
use crate::tests::support::xorshift;
use crate::value::types::CellRange;

#[test]
fn rectangles_that_meet_a_range_are_all_found_in_order() {
    let mut seed = 0x9E37_79B9;
    for count in 0..70 {
        let mut random_range = || {
            let mut draw = |bound| u32_from_usize(xorshift(&mut seed, bound));
            let (row, column) = (draw(30), draw(8));
            CellRange {
                sheet: SheetHandle::from_raw(draw(2)),
                row_start: row,
                col_start: column,
                row_end: row + draw(6),
                col_end: column + draw(3),
            }
        };

        let entries: Vec<_> = (0..count).map(|value| (random_range(), value)).collect();
        let rectangles = Rectangles::new(entries.clone());
        for _ in 0..20 {
            let cells = random_range();
            let mut found: Vec<_> = rectangles.all_meeting(cells).collect();
            found.sort_unstable();
            let meets = |range: CellRange| {
                let rows = range.row_start.max(cells.row_start)..=range.row_end.min(cells.row_end);
                let columns =
                    range.col_start.max(cells.col_start)..=range.col_end.min(cells.col_end);
                range.sheet == cells.sheet && !rows.is_empty() && !columns.is_empty()
            };

            let expected: Vec<_> = entries
                .iter()
                .filter(|(range, _)| meets(*range))
                .map(|&(_, value)| value)
                .collect();
            assert_eq!(found, expected, "{cells:?} among {entries:?}");
        }
    }
}
