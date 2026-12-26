use super::*;
use crate::test_blocks::{block, Input};
use sheetwrite_base::{LineMove, Lines};
use sheetwrite_document::cells::CellBlock;

fn rows(first: u32, count: u32) -> Lines {
    Lines::new(Axis::Row, first, count).unwrap()
}

fn insert(first: u32, count: u32) -> LineShift {
    LineShift::Insert(rows(first, count))
}

fn remove(first: u32, count: u32) -> LineShift {
    LineShift::Remove(rows(first, count))
}

fn move_rows(first: u32, count: u32, to: u32) -> LineShift {
    LineShift::Move(LineMove::new(rows(first, count), to).unwrap())
}

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn area(top: u32, left: u32, bottom: u32, right: u32) -> Area {
    Area::new(cell(top, left), cell(bottom, right))
}

fn piece(cells: &CellBlock, area: Area, first: (u32, u32)) -> Piece<'_> {
    Piece {
        area,
        window: Window::new(cells, &[]).unwrap(),
        first: CellOffset {
            row: first.0,
            column: first.1,
        },
    }
}

const fn run(first: u32, count: u32, earlier_first: Option<u32>) -> KeptLines {
    KeptLines {
        first,
        count,
        earlier_first,
    }
}

#[test]
fn every_other_row_keeps_its_earlier_position() {
    let mut sheet = Sheet::of_both(6, 1);
    sheet.shift(insert(2, 2));
    assert_eq!(
        sheet.kept_lines(Axis::Row),
        [run(0, 2, Some(0)), run(2, 2, None), run(4, 4, Some(2))]
    );
    sheet.shift(remove(3, 3));
    assert_eq!(
        sheet.kept_lines(Axis::Row),
        [run(0, 2, Some(0)), run(2, 1, None), run(3, 2, Some(4))]
    );

    let mut other = Sheet::of_both(5, 1);
    other.shift(move_rows(0, 2, 3));
    assert_eq!(
        other.kept_lines(Axis::Row),
        [run(0, 3, Some(2)), run(3, 2, Some(0))]
    );
    other.shift(move_rows(3, 2, 0));
    assert_eq!(other.kept_lines(Axis::Row), [run(0, 5, Some(0))]);
}

#[test]
fn a_shift_outside_the_sheet_changes_nothing() {
    let mut sheet = Sheet::of_both(3, 1);
    sheet.note_write(area(0, 0, 2, 0), Writer(7));
    let mut full = Sheet::of_both(Axis::Row.length(), 1);

    sheet.shift(remove(2, 2));
    sheet.shift(insert(4, 1));
    sheet.shift(move_rows(0, 2, 2));
    full.shift(insert(0, 1));

    assert_eq!(sheet.kept_lines(Axis::Row), [run(0, 3, Some(0))]);
    assert_eq!(
        full.kept_lines(Axis::Row),
        [run(0, Axis::Row.length(), Some(0))]
    );
    for row in 0..3 {
        assert_eq!(sheet.writers_of(cell(row, 0)), [Writer(7)]);
    }
}

#[test]
fn a_write_follows_its_cells() {
    let bottom = Axis::Row.length() - 1;

    for (shift, first, last, expected) in [
        (insert(3, 2), 1, 4, &[1, 2, 5, 6][..]),
        (insert(0, 2), bottom - 1, bottom, &[]),
        (remove(2, 3), 1, 6, &[1, 2, 3]),
        (remove(2, 3), 2, 4, &[]),
        (move_rows(0, 2, 3), 1, 2, &[0, 4]),
    ] {
        let mut sheet = Sheet::of_both(100, 1);
        sheet.note_write(area(first, 0, last, 0), Writer(7));
        sheet.shift(shift);

        let written: Vec<u32> = (0..100)
            .filter(|&row| !sheet.writers_of(cell(row, 0)).is_empty())
            .collect();
        assert_eq!(written, expected, "{shift:?}");
    }
}

/// `rows` × `columns` numbers, of which every `stride`-th differs from the earlier ones.
fn changed_every(rows: u32, columns: u32, stride: u32) -> (CellBlock, CellBlock) {
    let numbers = |added: f64| -> Vec<Input> {
        (0..rows * columns)
            .map(|index| {
                let is_changed = index.is_multiple_of(stride);
                Input::Number(f64::from(index) + if is_changed { added } else { 0.0 })
            })
            .collect()
    };

    (
        block(rows, columns, &numbers(0.5)),
        block(rows, columns, &numbers(0.0)),
    )
}

#[test]
fn last_writers_match_a_lookup_per_cell() {
    let (row_count, column_count) = (40, 5);
    let (later, earlier) = changed_every(row_count, column_count, 3);
    let mut sheet = Sheet::of_both(row_count, column_count);
    // Areas that overlap, in the order of the log; the later ones win.
    let writes: Vec<(Area, Writer)> = (0..60)
        .map(|index| {
            let (top, left) = ((index * 7) % row_count, (index * 3) % column_count);
            let bottom = (top + index % 4).min(row_count - 1);
            let right = (left + index % 2).min(column_count - 1);
            (area(top, left, bottom, right), Writer(index % 5))
        })
        .collect();
    for &(written, writer) in &writes {
        sheet.note_write(written, writer);
    }

    let all = area(0, 0, row_count - 1, column_count - 1);
    let window = Window::new(&earlier, &[]).unwrap();
    let changes = sheet
        .compare(&piece(&later, all, (0, 0)), Some(&window), 0, 1_000)
        .unwrap();

    assert_eq!(changes.list.len(), 67);
    for change in changes.list {
        let newest = writes
            .iter()
            .rev()
            .find(|(written, _)| written.contains(change.cell));
        assert_eq!(change.last_writer, newest.map(|&(_, writer)| writer));
    }
}

#[test]
fn a_full_list_says_where_to_go_on() {
    let sheet = Sheet::added(1, 3);
    let cells = block(
        1,
        3,
        &[Input::Number(1.0), Input::Empty, Input::Number(3.0)],
    );
    let piece = piece(&cells, area(0, 0, 0, 2), (0, 0));

    let first = sheet.compare(&piece, None, 0, 1).unwrap();
    assert_eq!((first.list[0].cell, first.next), (cell(0, 0), 1));

    let second = sheet.compare(&piece, None, first.next, 1).unwrap();
    assert_eq!((second.list[0].cell, second.next), (cell(0, 2), 3));
    assert_eq!(second.list[0].last_writer, None);
}

#[test]
fn cells_outside_a_window_are_not_compared() {
    let sheet = Sheet::of_both(2, 2);
    let cells = [Input::Number(1.0); 4];
    let (later, one_cell) = (block(2, 2, &cells), block(1, 1, &cells[..1]));
    let too_small = Window::new(&one_cell, &[]).unwrap();

    for (earlier, area, first) in [
        (None, area(0, 0, 2, 0), (0, 0)),
        (None, area(0, 0, 0, 1), (1, 1)),
        (None, area(0, 0, 1, 0), (u32::MAX, 0)),
        (Some(&too_small), area(0, 0, 1, 0), (0, 0)),
    ] {
        let piece = piece(&later, area, first);
        assert!(sheet.compare(&piece, earlier, 0, 10).is_none());
    }
}
