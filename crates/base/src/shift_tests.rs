use crate::area::{Area, CellPos, Col, Row};
use crate::lines::{Axis, Lines};
use crate::shift::{Carried, Cut, LineMove, LineShift, PartShift, Shift};

const SIZE: u32 = 6;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn lines(axis: Axis, first: u32, count: u32) -> Lines {
    Lines::new(axis, first, count).unwrap()
}

fn moved(axis: Axis, (first, count, to): (u32, u32, u32)) -> LineMove {
    LineMove::new(lines(axis, first, count), to).unwrap()
}

fn areas(size: u32) -> impl Iterator<Item = Area> {
    let corners = move || (0..size).flat_map(move |row| (0..size).map(move |col| cell(row, col)));
    corners().flat_map(move |first| {
        corners()
            .filter(move |last| first.row <= last.row && first.col <= last.col)
            .map(move |last| Area::new(first, last))
    })
}

fn cells(area: Area) -> impl Iterator<Item = CellPos> {
    let (rows, columns) = (area.lines(Axis::Row), area.lines(Axis::Column));
    (rows.first..=rows.last)
        .flat_map(move |row| (columns.first..=columns.last).map(move |col| cell(row, col)))
}

const fn along(at: CellPos, axis: Axis) -> u32 {
    match axis {
        Axis::Row => at.row.index(),
        Axis::Column => at.col.index(),
    }
}

fn on_line(at: CellPos, axis: Axis, line: u32) -> CellPos {
    match axis {
        Axis::Row => cell(line, at.col.index()),
        Axis::Column => cell(at.row.index(), line),
    }
}

/// Where one line goes, worked out from what each edit means.
fn line_after(shift: LineShift, line: u32) -> Option<u32> {
    match shift {
        LineShift::Insert(lines) if line >= lines.first() => Some(line + lines.count()),
        LineShift::Remove(lines) if line >= lines.first() => {
            let left = line - lines.first();
            (left >= lines.count()).then(|| line - lines.count())
        }
        LineShift::Insert(_) | LineShift::Remove(_) => Some(line),
        LineShift::Move(moved) => {
            let block = moved.from().first()..=moved.from().last();
            let others = (0..4 * SIZE).filter(|other| !block.contains(other));
            let mut order: Vec<u32> = others.collect();
            let place = usize::try_from(moved.landing().first()).unwrap();
            order.splice(place..place, block);
            (0..)
                .zip(order)
                .find_map(|(index, now_here)| (now_here == line).then_some(index))
        }
    }
}

/// Where one cell goes, worked out from what each edit means.
fn cell_after(shift: Shift, at: CellPos) -> Option<CellPos> {
    let carried = |shift: LineShift| {
        let axis = shift.axis();
        line_after(shift, along(at, axis)).map(|line| on_line(at, axis, line))
    };
    match shift {
        Shift::Lines(edit) => carried(edit),
        Shift::Part(part) => {
            let across = part.across();
            if (across.first()..=across.last()).contains(&along(at, across.axis())) {
                carried(part.shift())
            } else {
                Some(at)
            }
        }
        Shift::Cut(cut) => {
            let (from, to) = (cut.source(), cut.target().first());
            if from.contains(at) {
                return Some(cell(
                    at.row.index() - from.first().row.index() + to.row.index(),
                    at.col.index() - from.first().col.index() + to.col.index(),
                ));
            }
            (!cut.target().contains(at)).then_some(at)
        }
    }
}

fn covered(areas: &[Area]) -> Vec<CellPos> {
    let mut all: Vec<_> = areas.iter().copied().flat_map(cells).collect();
    all.sort_unstable();
    all
}

/// The cells of new lines inside `area`, which belong to it.
fn added_inside(shift: Shift, area: Area) -> Vec<CellPos> {
    let edit = match shift {
        Shift::Lines(edit) => edit,
        Shift::Part(part) => part.shift(),
        Shift::Cut(_) => return Vec::new(),
    };
    let LineShift::Insert(added) = edit else {
        return Vec::new();
    };
    let axis = added.axis();
    if area.lines(axis).first() == added.first() {
        return Vec::new();
    }
    cells(area)
        .filter(|&at| along(at, axis) == added.first() && cell_after(shift, at) != Some(at))
        .flat_map(|at| (added.first()..=added.last()).map(move |line| on_line(at, axis, line)))
        .collect()
}

#[test]
fn pieces_cover_exactly_the_cells_that_are_left() {
    for_each_edit_and_area(|shift, area| {
        let mut expected = added_inside(shift, area);
        expected.extend(cells(area).filter_map(|at| cell_after(shift, at)));
        expected.sort_unstable();
        assert_eq!(covered(&shift.pieces(area)), expected, "{shift:?} {area:?}");
    });
}

#[test]
fn a_cut_takes_its_part_of_an_area_along() {
    let area = |first, last| Area::new(first, last);
    let cut = Shift::Cut(Cut::new(area(cell(2, 2), cell(3, 3)), cell(8, 5)).unwrap());
    assert_eq!(
        cut.pieces(area(cell(2, 2), cell(5, 3))),
        [area(cell(4, 2), cell(5, 3)), area(cell(8, 5), cell(9, 6))],
        "C3:D6 becomes C5:D6 and F9:G10, as in Excel"
    );
}

#[test]
fn rows_that_leave_an_area_tear_it() {
    let area = Area::new(cell(2, 2), cell(5, 3));
    let pieces = |rows| Shift::Lines(LineShift::Move(moved(Axis::Row, rows))).pieces(area);
    assert_eq!(pieces((2, 2, 8)).len(), 2);
    assert_eq!(pieces((2, 2, 4)), [area]);
    assert_eq!(pieces((7, 2, 3)).len(), 2);
}

fn bounds(mut places: impl Iterator<Item = CellPos>) -> Option<Area> {
    let first = places.next()?;
    Some(places.fold(Area::new(first, first), |area, at| {
        let (from, to) = (area.first(), area.last());
        Area::new(
            cell(
                from.row.index().min(at.row.index()),
                from.col.index().min(at.col.index()),
            ),
            cell(
                to.row.index().max(at.row.index()),
                to.col.index().max(at.col.index()),
            ),
        )
    }))
}

fn moves() -> impl Iterator<Item = LineMove> {
    let cases = [(0, 1, 4), (1, 2, 3), (3, 2, 0), (4, 1, 1), (2, 3, 1)];
    [Axis::Row, Axis::Column]
        .into_iter()
        .flat_map(move |axis| cases.map(|case| moved(axis, case)))
}

fn shifts() -> Vec<Shift> {
    let edited = [Axis::Row, Axis::Column].into_iter().flat_map(|axis| {
        (0..SIZE).flat_map(move |first| (1..=3).map(move |count| lines(axis, first, count)))
    });
    let edits: Vec<_> = edited
        .flat_map(|lines| [LineShift::Insert(lines), LineShift::Remove(lines)])
        .collect();
    let parts = edits.iter().flat_map(|&shift| {
        [(0, 0), (1, 3), (2, 5), (0, 5)].map(|(first, last)| {
            let across = Lines::between(shift.axis().other(), first, last).unwrap();
            Shift::Part(PartShift::new(shift, across).unwrap())
        })
    });
    let cuts = areas(3).flat_map(|from| {
        [cell(0, 0), cell(1, 2), cell(3, 1), cell(4, 4)]
            .map(|to| Shift::Cut(Cut::new(from, to).unwrap()))
    });
    let whole = edits
        .iter()
        .copied()
        .chain(moves().map(LineShift::Move))
        .map(Shift::Lines);
    whole.chain(parts).chain(cuts).collect()
}

fn for_each_edit_and_area(check: impl Fn(Shift, Area)) {
    for shift in shifts() {
        areas(SIZE).for_each(|area| check(shift, area));
    }
}

#[test]
fn an_area_goes_where_its_cells_go() {
    for_each_edit_and_area(|shift, area| {
        // A range follows moved lines by Excel's rule, tested below.
        if matches!(shift, Shift::Lines(LineShift::Move(_))) {
            return;
        }
        let places: Vec<_> = cells(area).map(|at| (at, cell_after(shift, at))).collect();
        let left = bounds(places.iter().filter_map(|&(_, after)| after));
        let all_stay = places.iter().all(|&(at, after)| after == Some(at));
        let carried = shift.carry(area);
        assert_eq!(carried == Carried::Same, all_stay, "{shift:?} {area:?}");
        if carried == Carried::Split {
            assert!(left.is_some(), "{shift:?} {area:?}");
        } else {
            assert_eq!(place(carried, area), left, "{shift:?} {area:?}");
        }
    });
}

/// Excel's Insert Cut Cells: an area inside the moved lines goes along, any
/// other changes as if they were removed and inserted again.
fn after_move(moved: LineMove, area: Area) -> Option<Area> {
    let lines = moved.from();
    if lines.covers(area.lines(lines.axis())) {
        let shift = Shift::Lines(LineShift::Move(moved));
        return bounds(cells(area).filter_map(|at| cell_after(shift, at)));
    }
    let removal = Shift::Lines(LineShift::Remove(lines));
    let closed = place(removal.carry(area), area)?;
    let insertion = Shift::Lines(LineShift::Insert(moved.landing()));
    place(insertion.carry(closed), closed)
}

#[test]
fn moved_lines_change_a_span_as_a_removal_and_an_insertion() {
    for moved in moves() {
        let shift = Shift::Lines(LineShift::Move(moved));
        for area in areas(SIZE) {
            let after = place(shift.carry(area), area);
            assert_eq!(after, after_move(moved, area), "{shift:?} {area:?}");
        }
    }
}

fn place(carried: Carried, before: Area) -> Option<Area> {
    match carried {
        Carried::Same => Some(before),
        Carried::At(after) => Some(after),
        Carried::Gone | Carried::Split => None,
    }
}

#[test]
fn the_reversed_edit_brings_every_cell_back() {
    for shift in shifts() {
        cells(Area::new(cell(0, 0), cell(SIZE, SIZE)))
            .filter_map(|at| Some((at, cell_after(shift, at)?)))
            .for_each(|(at, after)| {
                assert_eq!(cell_after(shift.reversed(), after), Some(at), "{shift:?}");
            });
    }
}

/// The numbers that `lines` have on the sheet after `edit`, worked out on the
/// list of all lines. A line inserted between two of them belongs to them.
fn after_on_whole_sheet(edit: LineShift, lines: Lines) -> Option<Lines> {
    #[derive(Clone, Copy, PartialEq)]
    enum Place {
        Outside,
        Inside,
    }
    let axis = edit.axis();
    let length = usize::try_from(axis.length()).unwrap();
    let place = |line| {
        if (lines.first()..=lines.last()).contains(&line) {
            Place::Inside
        } else {
            Place::Outside
        }
    };
    let mut sheet: Vec<Place> = (0..axis.length()).map(place).collect();
    let range = |some: Lines| {
        let first = usize::try_from(some.first()).unwrap();
        first..first + usize::try_from(some.count()).unwrap()
    };
    let insert = |sheet: &mut Vec<Place>, added: Lines| {
        let at = range(added).start;
        let is_between = at > 0 && sheet[at - 1] == Place::Inside && sheet[at] == Place::Inside;
        let new_line = if is_between {
            Place::Inside
        } else {
            Place::Outside
        };
        sheet.splice(at..at, range(added).map(|_| new_line));
    };
    // The sheet gets new last lines, and an area that reached its end takes them.
    let remove = |sheet: &mut Vec<Place>, removed: Lines| {
        let reached_the_end = lines.count() > 1 && sheet[length - 1] == Place::Inside;
        sheet.drain(range(removed));
        let is_left = sheet.contains(&Place::Inside);
        let new_line = if reached_the_end && is_left {
            Place::Inside
        } else {
            Place::Outside
        };
        sheet.resize(length, new_line);
    };
    match edit {
        LineShift::Insert(added) => insert(&mut sheet, added),
        LineShift::Remove(removed) => remove(&mut sheet, removed),
        LineShift::Move(moved) if moved.from().covers(lines) => {
            let block: Vec<_> = sheet.drain(range(moved.from())).collect();
            let at = range(moved.landing()).start;
            sheet.splice(at..at, block);
        }
        LineShift::Move(moved) => {
            remove(&mut sheet, moved.from());
            insert(&mut sheet, moved.landing());
        }
    }
    sheet.truncate(length);
    let first = sheet.iter().position(|&line| line == Place::Inside)?;
    let last = sheet.iter().rposition(|&line| line == Place::Inside)?;
    Lines::between(
        axis,
        u32::try_from(first).unwrap(),
        u32::try_from(last).unwrap(),
    )
}

#[test]
fn lines_at_the_end_of_the_sheet_go_where_the_sheet_puts_them() {
    let axis = Axis::Column;
    let end = axis.length() - 1;
    let places = [0, 1, 4, end - 5, end - 2, end - 1, end];
    let some = |first: u32| (1..=3).filter_map(move |count| Lines::new(axis, first, count));
    let edited: Vec<_> = places.into_iter().flat_map(some).collect();
    let moves = edited
        .iter()
        .flat_map(|&from| places.map(|to| LineMove::new(from, to)));
    let edits: Vec<_> = edited
        .iter()
        .flat_map(|&lines| [LineShift::Insert(lines), LineShift::Remove(lines)])
        .chain(moves.flatten().map(LineShift::Move))
        .collect();
    let areas: Vec<_> = places
        .into_iter()
        .flat_map(|first| places.map(|last| Lines::between(axis, first, last)))
        .flatten()
        .filter(|lines| !lines.is_whole_sheet())
        .collect();

    for edit in edits {
        for &lines in &areas {
            let expected = after_on_whole_sheet(edit, lines);
            assert_eq!(edit.carry(lines), expected, "{edit:?} {lines:?}");
        }
    }
}

/// What Excel 16 made of references and names, before and after one edit.
#[test]
fn areas_at_the_end_of_the_sheet_change_as_in_excel() {
    let rows = |(first, last): (u32, u32)| Lines::between(Axis::Row, first - 1, last - 1).unwrap();
    let insert = |first, count| LineShift::Insert(lines(Axis::Row, first - 1, count));
    let remove = |first, count| LineShift::Remove(lines(Axis::Row, first - 1, count));
    let (last, whole) = (1_048_576, (1, 1_048_576));
    let cases = [
        (insert(1, 1), (5, last), Some((6, last))),
        (insert(1, 1), (last, last), None),
        (insert(1, 1), (last - 6, last), Some((last - 5, last))),
        (insert(1, 1), (5, last - 1), Some((6, last))),
        (insert(1, 1), whole, Some(whole)),
        (insert(1, 3), (5, last - 1), Some((8, last))),
        (insert(last - 2, 2), (5, last - 1), Some((5, last))),
        (remove(1, 1), (5, last), Some((4, last))),
        (remove(1, 1), (last, last), Some((last - 1, last - 1))),
        (remove(1, 1), (last - 6, last), Some((last - 7, last))),
        (remove(1, 1), (5, last - 1), Some((4, last - 2))),
        (remove(1, 1), (2, last), Some(whole)),
        (remove(1, 1), whole, Some(whole)),
        (remove(last - 1, 2), (5, last), Some((5, last))),
        (remove(last - 1, 2), (5, last - 1), Some((5, last - 2))),
        (remove(last - 1, 2), (last, last), None),
    ];
    for (edit, before, after) in cases {
        assert_eq!(
            edit.carry(rows(before)),
            after.map(rows),
            "{edit:?} {before:?}"
        );
    }
}

#[test]
fn all_columns_stay_all_columns_and_rows_stay_beside_them() {
    let all = Lines::between(Axis::Column, 0, Axis::Column.length() - 1).unwrap();
    let rows = lines(Axis::Row, 3, 2);
    let edits = [
        LineShift::Insert(lines(Axis::Column, 0, 2)),
        LineShift::Remove(lines(Axis::Column, 5, 1)),
        LineShift::Move(moved(Axis::Column, (0, 1, 7))),
    ];
    for edit in edits {
        assert_eq!(edit.carry(all), Some(all), "{edit:?}");
        assert_eq!(edit.carry(rows), Some(rows), "{edit:?}");
    }
}

#[test]
fn lines_past_the_end_of_the_sheet_cannot_be_made() {
    for axis in [Axis::Row, Axis::Column] {
        let length = axis.length();
        assert!(Lines::new(axis, 0, 0).is_none());
        assert!(Lines::new(axis, 0, length).is_some());
        assert!(Lines::new(axis, 0, length + 1).is_none());
        assert!(Lines::new(axis, length - 1, 1).is_some());
        assert!(Lines::new(axis, length - 1, 2).is_none());
        assert!(Lines::new(axis, length, 1).is_none());
        assert!(Lines::new(axis, u32::MAX, u32::MAX).is_none());
        assert!(Lines::between(axis, 0, length - 1).is_some());
        assert!(Lines::between(axis, 0, length).is_none());
        assert!(Lines::between(axis, 3, 2).is_none());
    }
}

#[test]
fn edits_that_dont_fit_on_the_sheet_cannot_be_made() {
    for axis in [Axis::Row, Axis::Column] {
        let (length, two) = (axis.length(), lines(axis, 0, 2));
        assert!(LineMove::new(two, length - 2).is_some());
        assert!(LineMove::new(two, length - 1).is_none());
        assert!(LineMove::new(two, u32::MAX).is_none());
        assert!(PartShift::new(LineShift::Insert(two), two).is_none());
    }

    let block = Area::new(cell(0, 0), cell(1, 2));
    let (last_row, last_column) = (Axis::Row.length() - 1, Axis::Column.length() - 1);
    assert!(Cut::new(block, cell(last_row - 1, last_column - 2)).is_some());
    assert!(Cut::new(block, cell(last_row, 0)).is_none());
    assert!(Cut::new(block, cell(0, last_column - 1)).is_none());
}

#[test]
fn the_largest_edits_there_can_be() {
    for axis in [Axis::Row, Axis::Column] {
        let length = axis.length();
        let (first_two, last_two) = (lines(axis, 0, 2), lines(axis, length - 2, 2));

        let to_the_end = LineShift::Move(moved(axis, (0, 2, length - 2)));
        assert_eq!(to_the_end.carry(first_two), Some(last_two));
        assert_eq!(to_the_end.reversed().carry(last_two), Some(first_two));

        let insert = LineShift::Insert(lines(axis, 0, length - 3));
        let near_the_end = lines(axis, length - 3, 2);
        assert_eq!(insert.carry(first_two), Some(near_the_end));
        assert_eq!(insert.reversed().carry(near_the_end), Some(first_two));
        assert_eq!(insert.carry(lines(axis, 1, 2)), Some(last_two));
        assert_eq!(insert.carry(lines(axis, 3, 1)), None);

        let all = LineShift::Insert(lines(axis, 0, length));
        assert_eq!(all.carry(first_two), None);
        let all_but_one = LineShift::Remove(lines(axis, 1, length - 1));
        assert_eq!(
            all_but_one.carry(lines(axis, 0, 5)),
            Some(lines(axis, 0, 1))
        );
    }
}
