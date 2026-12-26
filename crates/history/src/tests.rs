use super::*;
use crate::test_blocks::{block, Input};
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_document::cells::CellBlock;

const ALICE: Writer = Writer(1);
const BOB: Writer = Writer(2);
const ALL: Part = Part {
    from: 0,
    count_max: 1_000,
};

fn lines(axis: Axis, first: u32, count: u32) -> Lines {
    Lines::new(axis, first, count).unwrap()
}

fn insert(first: u32, count: u32) -> LineShift {
    LineShift::Insert(lines(Axis::Row, first, count))
}

fn remove(first: u32, count: u32) -> LineShift {
    LineShift::Remove(lines(Axis::Row, first, count))
}

fn move_rows(first: u32, count: u32, to: u32) -> LineShift {
    LineShift::Move(LineMove::new(lines(Axis::Row, first, count), to).unwrap())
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

fn size(row_count: u32, column_count: u32) -> SheetSize {
    SheetSize::new(row_count, column_count).unwrap()
}

fn window(cells: &CellBlock) -> Window<'_> {
    Window::new(CellPos::A1, cells, &[0]).unwrap()
}

/// The sheet after `shifts` by Alice, from `start` rows to `end` rows of one column.
fn after(start: u32, shifts: &[LineShift], end: u32) -> Sheet {
    let mut log = SheetLog::new(LogStart::Earlier(size(start, 1)));
    for &shift in shifts {
        log.shift(shift, ALICE);
    }
    log.finish(size(end, 1)).unwrap()
}

const fn run(first: u32, count: u32, earlier_first: Option<u32>) -> KeptLines {
    KeptLines {
        first,
        count,
        earlier_first,
    }
}

const fn row_change(kind: LineChangeKind, count: u32, author: Option<Writer>) -> LineChange {
    LineChange {
        axis: Axis::Row,
        kind,
        count,
        author,
    }
}

const fn added_rows(first: u32, count: u32) -> LineChange {
    row_change(LineChangeKind::Added { first }, count, Some(ALICE))
}

const fn removed_rows(earlier_first: u32, count: u32, author: Option<Writer>) -> LineChange {
    row_change(LineChangeKind::Removed { earlier_first }, count, author)
}

const fn moved_rows(first: u32, earlier_first: u32, count: u32) -> LineChange {
    let kind = LineChangeKind::Moved {
        first,
        earlier_first,
    };
    row_change(kind, count, Some(ALICE))
}

#[test]
fn every_other_row_keeps_its_earlier_position() {
    for (shifts, expected) in [
        (
            &[insert(2, 2), remove(3, 3)][..],
            &[run(0, 2, Some(0)), run(2, 1, None), run(3, 2, Some(4))][..],
        ),
        (
            &[move_rows(0, 2, 4)],
            &[run(0, 4, Some(2)), run(4, 2, Some(0))],
        ),
        (
            &[move_rows(0, 2, 4), move_rows(4, 2, 0)],
            &[run(0, 6, Some(0))],
        ),
    ] {
        let end = expected.iter().map(|kept| kept.count).sum();
        assert_eq!(
            after(6, shifts, end).kept_lines(Axis::Row),
            expected,
            "{shifts:?}"
        );
    }
}

#[test]
fn line_changes_name_what_was_added_removed_and_moved() {
    // Back in its place, although a new row stands beside it now.
    let back_again = [move_rows(1, 1, 4), move_rows(4, 1, 1), insert(2, 1)];
    // Two rows moved together, then one of them out of that order.
    let apart = [move_rows(0, 2, 4), move_rows(4, 1, 5)];

    for (shifts, end, expected) in [
        (
            &[remove(2, 1)][..],
            5,
            &[removed_rows(2, 1, Some(ALICE))][..],
        ),
        (
            &[remove(2, 1), insert(5, 1)],
            6,
            &[added_rows(5, 1), removed_rows(2, 1, Some(ALICE))],
        ),
        (&[move_rows(0, 1, 5)], 6, &[moved_rows(5, 0, 1)]),
        (
            &[move_rows(0, 1, 5), remove(5, 1)],
            5,
            &[removed_rows(0, 1, Some(ALICE))],
        ),
        (&[insert(1, 1), remove(1, 1)], 6, &[]),
        (&back_again, 7, &[added_rows(2, 1)]),
        (&apart, 6, &[moved_rows(4, 1, 1), moved_rows(5, 0, 1)]),
    ] {
        assert_eq!(after(6, shifts, end).line_changes(), expected, "{shifts:?}");
    }
}

#[test]
fn each_line_change_has_one_author() {
    let mut log = SheetLog::new(LogStart::Earlier(size(6, 1)));
    log.shift(remove(3, 1), BOB);
    log.shift(remove(2, 1), ALICE);
    let sheet = log.finish(size(4, 1)).unwrap();

    assert_eq!(
        sheet.line_changes(),
        [
            removed_rows(2, 1, Some(ALICE)),
            removed_rows(3, 1, Some(BOB))
        ]
    );
}

#[test]
fn lines_before_the_kept_log_match_by_position() {
    let finish = |start_rows, shift, end| {
        let mut log = SheetLog::new(LogStart::AfterLostPart(size(start_rows, 1)));
        log.shift(shift, ALICE);
        log.finish(size(end, 1)).unwrap()
    };

    // The lost part left 9 rows of 6, and then of 12.
    let grown = finish(6, remove(0, 1), 8);
    assert_eq!(
        grown.kept_lines(Axis::Row),
        [run(0, 5, Some(1)), run(5, 3, None)]
    );
    let kind = LineChangeKind::Added { first: 5 };
    assert_eq!(
        grown.line_changes(),
        [row_change(kind, 3, None), removed_rows(0, 1, Some(ALICE))]
    );

    let shrunk = finish(12, remove(0, 1), 8);
    assert_eq!(
        shrunk.line_changes(),
        [removed_rows(0, 1, Some(ALICE)), removed_rows(9, 3, None)]
    );
}

#[test]
fn a_log_that_does_not_belong_to_the_versions_is_refused() {
    let finish = |start, shift, end| {
        let mut log = SheetLog::new(start);
        log.shift(shift, ALICE);
        log.finish(end).unwrap_err()
    };
    let start = LogStart::Earlier(size(3, 1));

    assert_eq!(
        finish(start, insert(4, 1), size(4, 1)),
        LogMismatch::OutsideSheet(insert(4, 1))
    );
    assert_eq!(
        finish(start, insert(0, 1), size(3, 1)),
        LogMismatch::OtherSize {
            axis: Axis::Row,
            logged: 2,
            expected: Some(3),
        }
    );
    assert!(matches!(
        finish(
            LogStart::AfterLostPart(size(3, 1)),
            insert(0, 5),
            size(4, 1)
        ),
        LogMismatch::OtherSize {
            logged: -1,
            expected: None,
            ..
        }
    ));
}

#[test]
fn a_sheet_replaced_under_its_identity_keeps_no_line() {
    let start = LogStart::Replaced {
        earlier: size(2, 1),
        added: size(3, 1),
    };
    let sheet = SheetLog::new(start).finish(size(3, 1)).unwrap();
    let old = block(2, 1, &[Input::Number(1.0), Input::Empty]);

    assert_eq!(sheet.kept_lines(Axis::Row), [run(0, 3, None)]);
    let found = sheet
        .removed_cells(area(0, 0, 1, 0), &window(&old), ALL)
        .unwrap();
    let gone: Vec<CellPos> = found.list.iter().map(|entry| entry.earlier).collect();
    assert_eq!((gone, found.next), (vec![cell(0, 0)], 2));
}

#[test]
fn a_write_follows_its_cells() {
    for (shift, end, first, last, expected) in [
        (insert(3, 2), 102, 1, 4, &[1, 2, 5, 6][..]),
        (remove(2, 3), 97, 1, 6, &[1, 2, 3]),
        (remove(2, 3), 97, 2, 4, &[]),
        (move_rows(0, 2, 3), 100, 1, 2, &[0, 4]),
    ] {
        let mut log = SheetLog::new(LogStart::Earlier(size(100, 1)));
        log.note_write(area(first, 0, last, 0), BOB);
        log.shift(shift, ALICE);
        let sheet = log.finish(size(end, 1)).unwrap();

        let written: Vec<u32> = (0..end)
            .filter(|&row| !sheet.writers_of(cell(row, 0)).is_empty())
            .collect();
        assert_eq!(written, expected, "{shift:?}");
    }
}

#[test]
fn a_full_list_says_where_to_go_on() {
    let sheet = SheetLog::new(LogStart::AddedInLostPart)
        .finish(size(2, 2))
        .unwrap();
    let cells = block(
        2,
        2,
        &[
            Input::Number(1.0),
            Input::Empty,
            Input::Number(3.0),
            Input::Number(4.0),
        ],
    );
    let found = |from, count_max| {
        let part = Part { from, count_max };
        let changes = sheet
            .compare(area(0, 0, 1, 1), &window(&cells), None, part)
            .unwrap();
        let places: Vec<CellPos> = changes.list.iter().map(|change| change.cell).collect();
        (places, changes.next)
    };

    assert_eq!(found(0, 1), (vec![cell(0, 0)], 1));
    assert_eq!(found(1, 1), (vec![cell(1, 0)], 3));
    assert_eq!(found(3, 1), (vec![cell(1, 1)], 4));
    assert_eq!(sheet.line_changes(), []);
}

#[test]
fn a_cell_that_cannot_be_compared_is_a_fault() {
    let sheet = after(2, &[], 2);
    let number = [Input::Number(1.0); 2];
    let (whole, one_cell) = (block(2, 1, &number), block(1, 1, &number[..1]));
    let not_loaded = block(2, 1, &[Input::Empty, Input::NotLoaded]);
    let compare = |later: &CellBlock, earlier: Option<&CellBlock>, asked: Area| {
        let before = earlier.map(window);
        sheet
            .compare(asked, &window(later), before.as_ref(), ALL)
            .unwrap_err()
    };
    let all = area(0, 0, 1, 0);
    let last = cell(1, 0);

    for (found, expected) in [
        (
            compare(&not_loaded, Some(&whole), all),
            CompareFault::NotLoaded(last),
        ),
        (
            compare(&block(2, 1, &[Input::Empty; 2]), Some(&not_loaded), all),
            CompareFault::NotLoaded(last),
        ),
        (
            compare(&one_cell, Some(&whole), all),
            CompareFault::OutsideWindow(last),
        ),
        (
            compare(&whole, None, all),
            CompareFault::OutsideWindow(cell(0, 0)),
        ),
        (
            compare(&whole, Some(&whole), area(0, 0, 2, 0)),
            CompareFault::OutsideSheet(cell(2, 0)),
        ),
    ] {
        assert_eq!(found, expected);
    }
    assert_eq!(
        Window::new(CellPos::A1, &whole, &[]).unwrap_err(),
        CompareFault::UnknownStyle(0)
    );
}

/// Numbers that a small generator gives, the same ones in every run.
struct Dice(u32);

impl Dice {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % limit
    }
}

struct ModelCell {
    cell: CellPos,
    /// The identities of its row and its column.
    ids: (u32, u32),
    number: Option<u32>,
}

/// A sheet whose lines carry an identity, so the expected changes need no axis maps.
#[derive(Clone)]
struct Model {
    rows: Vec<u32>,
    columns: Vec<u32>,
    /// Row by row; the numbers move with their lines.
    numbers: Vec<Vec<Option<u32>>>,
    next_id: u32,
}

impl Model {
    fn new(row_count: u32, column_count: u32) -> Self {
        let numbers = |row| (0..column_count).map(move |column| Some(row * 10 + column));
        Self {
            rows: (0..row_count).collect(),
            columns: (0..column_count).collect(),
            numbers: (0..row_count).map(|row| numbers(row).collect()).collect(),
            next_id: 1_000,
        }
    }

    fn size(&self) -> SheetSize {
        size(
            u32::try_from(self.rows.len()).unwrap(),
            u32::try_from(self.columns.len()).unwrap(),
        )
    }

    fn shift(&mut self, shift: LineShift) {
        let width = self.columns.len();
        let next_id = &mut self.next_id;
        let mut new_id = || {
            *next_id += 1;
            *next_id
        };
        if shift.axis() == Axis::Row {
            rearrange(&mut self.rows, shift, &mut new_id);
            rearrange(&mut self.numbers, shift, &mut || vec![None; width]);
        } else {
            rearrange(&mut self.columns, shift, &mut new_id);
            for row in &mut self.numbers {
                rearrange(row, shift, &mut || None);
            }
        }
    }

    /// As after a lost part of the log: only the position says what a line was.
    fn forget_identities(&mut self, start: &Self) {
        for (ids, count) in [
            (&mut self.rows, start.rows.len()),
            (&mut self.columns, start.columns.len()),
        ] {
            let known = 0..u32::try_from(count).unwrap();
            let line_count = ids.len();
            *ids = known.chain(2_000..).take(line_count).collect();
        }
        self.next_id = 3_000;
    }

    fn block(&self) -> CellBlock {
        let cells: Vec<Input> = self
            .numbers
            .iter()
            .flatten()
            .map(|number| number.map_or(Input::Empty, |value| Input::Number(f64::from(value))))
            .collect();
        block(
            u32::try_from(self.rows.len()).unwrap(),
            u32::try_from(self.columns.len()).unwrap(),
            &cells,
        )
    }

    /// Row by row.
    fn cells(&self) -> impl Iterator<Item = ModelCell> + '_ {
        (0..).zip(&self.numbers).flat_map(move |(row, numbers)| {
            let row_id = self.rows[usize_from_u32(row)];
            (0..).zip(numbers).map(move |(column, number)| ModelCell {
                cell: cell(row, column),
                ids: (row_id, self.columns[usize_from_u32(column)]),
                number: *number,
            })
        })
    }

    fn number_of(&self, ids: (u32, u32)) -> Option<u32> {
        self.cells().find(|entry| entry.ids == ids)?.number
    }

    fn holds_lines(&self, (row, column): (u32, u32)) -> bool {
        self.rows.contains(&row) && self.columns.contains(&column)
    }
}

fn rearrange<T>(list: &mut Vec<T>, shift: LineShift, new: &mut dyn FnMut() -> T) {
    let span = |lines: Lines| usize_from_u32(lines.first())..usize_from_u32(lines.last() + 1);
    match shift {
        LineShift::Insert(lines) => {
            let added: Vec<T> = span(lines).map(|_| new()).collect();
            let place = usize_from_u32(lines.first());
            list.splice(place..place, added);
        }
        LineShift::Remove(lines) => {
            list.drain(span(lines));
        }
        LineShift::Move(moved) => {
            let taken: Vec<T> = list.drain(span(moved.from())).collect();
            let place = usize_from_u32(moved.landing().first());
            list.splice(place..place, taken);
        }
    }
}

fn random_shift(dice: &mut Dice, model: &Model) -> LineShift {
    let (axis, count) = if dice.below(3) == 0 {
        (Axis::Column, u32::try_from(model.columns.len()).unwrap())
    } else {
        (Axis::Row, u32::try_from(model.rows.len()).unwrap())
    };
    let block_count = 1 + dice.below(2);
    let place = dice.below(count - block_count + 1);
    let picked = lines(axis, place, block_count);

    match dice.below(3) {
        1 if count > 4 => LineShift::Remove(picked),
        2 => {
            let to = dice.below(count - block_count + 1);
            LineShift::Move(LineMove::new(picked, to).unwrap())
        }
        _ => LineShift::Insert(picked),
    }
}

/// Every cell that differs is reported once, and no other one, against a comparison that
/// knows each line by its identity.
#[test]
fn random_logs_give_every_difference_once() {
    for seed in 0..400 {
        let mut dice = Dice(seed);
        let earlier = Model::new(7, 5);
        let mut later = earlier.clone();
        let lost_steps = dice.below(2) * dice.below(6);
        for _ in 0..lost_steps {
            let shift = random_shift(&mut dice, &later);
            later.shift(shift);
        }
        let start = if lost_steps > 0 {
            later.forget_identities(&earlier);
            LogStart::AfterLostPart(earlier.size())
        } else {
            LogStart::Earlier(earlier.size())
        };

        let mut log = SheetLog::new(start);
        for step in 0..dice.below(12) {
            if dice.below(3) == 0 {
                let row = dice.below(u32::try_from(later.rows.len()).unwrap());
                let column = dice.below(u32::try_from(later.columns.len()).unwrap());
                let number = (dice.below(4) > 0).then_some(500 + step);
                later.numbers[usize_from_u32(row)][usize_from_u32(column)] = number;
                log.note_write(area(row, column, row, column), BOB);
            } else {
                let shift = random_shift(&mut dice, &later);
                later.shift(shift);
                log.shift(shift, ALICE);
            }
        }
        let sheet = log.finish(later.size()).unwrap();

        let (before, after) = (earlier.block(), later.block());
        let whole = |model: &Model| {
            let last = model.cells().last().unwrap().cell;
            Area::new(CellPos::A1, last)
        };
        let changes = sheet
            .compare(whole(&later), &window(&after), Some(&window(&before)), ALL)
            .unwrap();
        let changed: Vec<CellPos> = changes.list.iter().map(|change| change.cell).collect();
        let expected: Vec<CellPos> = later
            .cells()
            .filter(|entry| earlier.number_of(entry.ids) != entry.number)
            .map(|entry| entry.cell)
            .collect();
        assert_eq!(changed, expected, "seed {seed}");

        let removed = sheet
            .removed_cells(whole(&earlier), &window(&before), ALL)
            .unwrap();
        let gone: Vec<CellPos> = removed.list.iter().map(|entry| entry.earlier).collect();
        let expected_gone: Vec<CellPos> = earlier
            .cells()
            .filter(|entry| !later.holds_lines(entry.ids))
            .map(|entry| entry.cell)
            .collect();
        assert_eq!(gone, expected_gone, "seed {seed}");
    }
}
