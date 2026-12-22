use crate::area::{Area, Axis, CellPos, Col, Row, Span, LAST_LINE};
use crate::shift::{Carried, Cut, LineMove, LineShift, Lines, Shift};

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
    let (rows, columns) = (area.span(Axis::Row), area.span(Axis::Column));
    (rows.first..=rows.last)
        .flat_map(move |row| (columns.first..=columns.last).map(move |col| cell(row, col)))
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
            let lines = moved.lines();
            let block = lines.first()..lines.first() + lines.count();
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
        line_after(shift, at.along(axis)).map(|line| on_line(at, axis, line))
    };
    match shift {
        Shift::Lines(edit) => carried(edit),
        Shift::Part {
            shift: edit,
            across,
        } => {
            let beside = at.along(edit.axis().other());
            if (across.first..=across.last).contains(&beside) {
                carried(edit)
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
    let (Shift::Lines(LineShift::Insert(added))
    | Shift::Part {
        shift: LineShift::Insert(added),
        ..
    }) = shift
    else {
        return Vec::new();
    };
    let axis = added.axis();
    if area.span(axis).first == added.first() {
        return Vec::new();
    }
    let new_lines = added.span();
    cells(area)
        .filter(|&at| at.along(axis) == added.first() && cell_after(shift, at) != Some(at))
        .flat_map(|at| (new_lines.first..=new_lines.last).map(move |line| on_line(at, axis, line)))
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
        [(0, 0), (1, 3), (2, 5), (0, 5)].map(|(first, last)| Shift::Part {
            shift,
            across: Span::new(first, last).unwrap(),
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
    let lines = moved.lines();
    if lines.span().covers(area.span(lines.axis())) {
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

#[test]
fn lines_past_the_last_one_are_refused() {
    let row = Axis::Row;
    assert!(Lines::new(row, 0, 0).is_none());
    assert!(Lines::new(row, LAST_LINE, 1).is_some());
    assert!(Lines::new(row, LAST_LINE, 2).is_none());
    assert!(Lines::new(row, u32::MAX, 1).is_none());
    assert!(Lines::new(row, 0, u32::MAX).is_some());
    assert!(Lines::new(row, 1, u32::MAX).is_none());

    assert!(Span::new(0, LAST_LINE).is_some());
    assert!(Span::new(0, u32::MAX).is_none());
    assert!(Span::new(3, 2).is_none());

    let two = lines(row, 0, 2);
    assert!(LineMove::new(two, LAST_LINE - 1).is_some());
    assert!(LineMove::new(two, LAST_LINE).is_none());

    let block = Area::new(cell(0, 0), cell(1, 2));
    assert!(Cut::new(block, cell(LAST_LINE - 1, LAST_LINE - 2)).is_some());
    assert!(Cut::new(block, cell(LAST_LINE, 0)).is_none());
    assert!(Cut::new(block, cell(0, LAST_LINE - 1)).is_none());
}

#[test]
fn the_last_lines_there_can_be_move_and_come_back() {
    let span = |first, last| Span::new(first, last).unwrap();
    let last_two = span(LAST_LINE - 1, LAST_LINE);
    let whole = span(0, LAST_LINE);

    let to_the_end = LineShift::Move(moved(Axis::Row, (0, 2, LAST_LINE - 1)));
    assert_eq!(to_the_end.carry(span(0, 1)), Some(last_two));
    assert_eq!(to_the_end.reversed().carry(last_two), Some(span(0, 1)));
    assert_eq!(
        to_the_end.carry(last_two),
        Some(span(LAST_LINE - 3, LAST_LINE - 2))
    );

    let insert = LineShift::Insert(lines(Axis::Row, 0, LAST_LINE - 1));
    assert_eq!(insert.carry(span(0, 1)), Some(last_two));
    assert_eq!(insert.reversed().carry(last_two), Some(span(0, 1)));

    let everything = LineShift::Remove(lines(Axis::Row, 0, u32::MAX));
    assert_eq!(everything.carry(whole), None);
    let all_but_one = LineShift::Remove(lines(Axis::Row, 1, LAST_LINE));
    assert_eq!(all_but_one.carry(whole), Some(span(0, 0)));

    let block = Area::new(cell(0, 0), cell(1, 1));
    let corner = cell(LAST_LINE - 1, LAST_LINE - 1);
    let cut = Shift::Cut(Cut::new(block, corner).unwrap());
    let landed = Area::new(corner, cell(LAST_LINE, LAST_LINE));
    assert_eq!(cut.carry(block), Carried::At(landed));
    assert_eq!(cut.reversed().carry(landed), Carried::At(block));
}
