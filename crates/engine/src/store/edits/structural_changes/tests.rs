use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, PartShift, Shift};
use sheetwrite_document::{
    Change, ChangeRefusal, MadeBy, RowOrder, RowSort, SheetArea, SheetId, Undo,
};

use crate::sheet_handle::SheetHandle;
use crate::store::edits::made_changes::tests::{
    at, index, random_change, store, Random, COLUMNS, ROWS,
};
use crate::store::edits::whole_store::whole_store;
use crate::store::pivot_tests::{fixture, install, SUM};
use crate::store::CellStore;
use crate::tests::support::set_header_table;

const STORIES: u64 = 600;
const LINES_MAX: u32 = 3;
const OBJECTS: &str = r#"[
    {"type":"note","sheetId":"s1","put":{"id":"n1","cell":"A3","text":"first"}},
    {"type":"note","sheetId":"s1","put":{"id":"n2","cell":"C5","text":"second"}},
    {"type":"merge","sheetId":"s1","put":{"id":"m1","area":"B7:C8"}},
    {"type":"merge","sheetId":"s1","put":{"id":"m2","area":"D8:E8"}},
    {"type":"protectedRange","sheetId":"s1","put":{"id":"p1","areas":["A2:B4","D6:E9"]}}
]"#;

/// A sheet with the formulas that a move changes, and another one that reads it.
pub(super) fn two_sheets() -> CellStore {
    let mut store = store(None);
    let other = store.add_sheet(COLUMNS, ROWS);
    store.set_sheet_name(other, "s2", "Other");
    store.begin_mutation();
    store.set_number(0, 2, 0, 7.0, 3);
    store.set_string(0, 4, 1, "text", 0);
    store.set_formula(0, 6, 2, "=SUM(A1:A5)", 1);
    store.set_formula(0, 1, 3, "=A3+C7", 0);
    store.set_formula(0, 3, 4, "=SEQUENCE(2,1)", 0);
    store.set_formula(other, 0, 0, "=Data!A3", 0);
    store.set_formula(other, 1, 0, "=SUM(Data!A2:B5)", 0);
    store.set_formula(other, 2, 0, "=RAND()", 0);
    store.commit_sources();
    let changed = store.change_objects(OBJECTS);
    assert!(changed.starts_with(r#"{"changed""#), "{changed}");
    store
}

/// [`two_sheets`] with a table and names that a removal can cut, and formulas that
/// read them. The undo of an edit leaves these to their owner.
pub(super) fn with_names_and_a_table() -> CellStore {
    let mut store = two_sheets();
    let columns = [("c1", "Item"), ("c2", "Amount")];
    assert!(set_header_table(
        &mut store,
        ("t1", "Sales"),
        0,
        [1, 0, 4, 1],
        &columns
    ));
    assert!(store.set_named_range("Rate", -1, 0, 2, 0, 2, 0));
    assert!(store.set_named_range("Block", 0, 0, 2, 0, 5, 2));
    assert!(store.set_named_formula("Twice", -1, "=Data!$A$3*2"));

    store.begin_mutation();
    let formulas = [
        "=SUM(Sales[Amount])",
        "=Rate*2",
        "=Twice+1",
        "=SUM(Data!Block)",
    ];
    for (row, formula) in (3..).zip(formulas) {
        store.set_formula(1, row, 0, formula, 0);
    }
    store.commit_sources();
    store
}

/// A pivot on the second sheet that reads the first one.
pub(super) fn with_a_pivot() -> CellStore {
    const SOURCE_ROWS: usize = 12;
    let (mut store, source, output) = fixture(SOURCE_ROWS);
    store.set_sheet_name(source, "s1", "Data");
    store.set_sheet_name(output, "s2", "Pivot");
    install(&mut store, source, output, SOURCE_ROWS, &[SUM]);
    store
}

/// All cells of all sheets, however many they are now, and the objects.
pub(super) fn everything(store: &CellStore) -> Vec<String> {
    let objects = ["note", "merge", "protectedRange"]
        .map(|object_type| format!("{:?}", store.sheet_objects(0, object_type)));
    let sheets = store.sheets.iter().zip(0..);
    sheets
        .flat_map(|(data, sheet)| {
            let (rows, columns) = (data.cells.row_count(), data.cells.n_cols());
            let places =
                (0..rows).flat_map(move |row| (0..columns).map(move |column| (row, column)));
            let cells = places.map(move |(row, column)| {
                let cell = store.get_cell(sheet, row, column);
                format!(
                    "{sheet} {row},{column} of {rows},{columns}: {:?} {} {} {:?} style {}",
                    store.formula_source(sheet, row, column),
                    cell.kind(),
                    cell.num(),
                    cell.string(),
                    cell.style()
                )
            });

            cells.collect::<Vec<_>>()
        })
        .chain(objects)
        .collect()
}

/// Without the random number, which every edit changes.
fn repeatable(store: &CellStore) -> Vec<String> {
    let mut cells = everything(store);
    for cell in &mut cells {
        if let Some(formula) = cell.find("=RAND()") {
            cell.truncate(formula);
        }
    }
    cells
}

fn shift_of(shift: LineShift) -> Change {
    shift_on("s1", shift)
}

pub(super) fn shift_on(sheet: &str, shift: LineShift) -> Change {
    Change::Shift {
        sheet: SheetId::new(sheet).unwrap(),
        shift: Shift::Lines(shift),
    }
}

/// Lines that the sheet has, inserted, removed or moved.
pub(super) fn random_line_shift(random: &mut Random, store: &CellStore, sheet: u32) -> LineShift {
    let cells = &store.sheets[SheetHandle::from_raw(sheet)].cells;
    let (axis, line_count) = if random.below(2) == 0 {
        (Axis::Row, cells.row_count())
    } else {
        (Axis::Column, cells.n_cols())
    };
    let length = u32::try_from(line_count).unwrap();
    let below = |random: &mut Random, end: u32| {
        u32::try_from(random.below(usize::try_from(end).unwrap())).unwrap()
    };

    if length <= LINES_MAX {
        // A sheet keeps at least one line.
        return LineShift::Insert(Lines::new(axis, 0, LINES_MAX).unwrap());
    }

    let count = 1 + below(random, LINES_MAX);
    let first = below(random, length - count + 1);
    let lines = Lines::new(axis, first, count).unwrap();
    match random.below(3) {
        0 => LineShift::Insert(lines),
        1 => LineShift::Remove(lines),
        _ => {
            let to = below(random, length - count + 1);
            LineShift::Move(LineMove::new(lines, to).unwrap())
        }
    }
}

/// The same edit through the engine's own functions, which `undo_tests` prove.
fn shift_directly(store: &mut CellStore, shift: LineShift) {
    let place = |lines: Lines| {
        let whole = |number: u32| usize::try_from(number).unwrap();
        (whole(lines.first()), whole(lines.count()))
    };
    let sheet = store.tabs.with_id(&SheetId::new("s1").unwrap()).unwrap();

    store.begin_mutation();
    match shift {
        LineShift::Insert(lines) => {
            let (first, count) = place(lines);
            store
                .insert_lines(sheet, lines.axis(), first, count)
                .unwrap();
        }
        LineShift::Remove(lines) => {
            let (first, count) = place(lines);
            store
                .remove_lines(sheet, lines.axis(), first, count)
                .unwrap();
        }
        LineShift::Move(moved) => {
            let (first, count) = place(moved.from());
            let (to, _) = place(moved.landing());
            let made_by = MadeBy::Peer;
            match moved.from().axis() {
                Axis::Row => store.move_rows(0, first, count, to, made_by),
                Axis::Column => store.move_cols(0, first, count, to, made_by),
            };
        }
    }
    store.commit_sources();
}

#[test]
fn lines_move_like_before_and_undo_and_redo_lead_back_and_forth() {
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let (mut by_change, mut directly) = (two_sheets(), two_sheets());
        let mut states = vec![repeatable(&by_change)];
        let mut undos: Vec<Undo> = Vec::new();
        for _ in 0..3 {
            let shift = random_line_shift(&mut random, &by_change, 0);
            undos.push(by_change.make_confirmed(&[shift_of(shift)]).unwrap().undo);
            shift_directly(&mut directly, shift);
            assert_eq!(
                repeatable(&by_change),
                repeatable(&directly),
                "{shift:?}, story {seed}"
            );
            states.push(repeatable(&by_change));
        }

        let mut redos = Vec::new();
        for (undo, before) in undos.iter().zip(&states).rev() {
            redos.push(by_change.make_undo(undo).unwrap().undo);
            assert_eq!(&repeatable(&by_change), before, "undo in story {seed}");
        }
        for (redo, after) in redos.iter().rev().zip(&states[1..]) {
            by_change.make_undo(redo).unwrap();
            assert_eq!(&repeatable(&by_change), after, "redo in story {seed}");
        }
    }
}

#[test]
fn an_edit_of_cells_and_moves_is_undone_as_one_and_taken_back_whole() {
    let mut took_back_after_refusal = 0;
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut by_cell = store(None);
        let mut store = two_sheets();
        let (before, random_number) = (repeatable(&store), everything(&store));

        let mut steps = store.changes_in_steps();
        let mut is_refused = false;
        for _ in 0..3 {
            let shift = random_line_shift(&mut random, steps.store(), 0);
            let list = [
                random_change(&mut random, &mut by_cell),
                shift_of(shift),
                random_change(&mut random, &mut by_cell),
            ];
            let made_before = repeatable(steps.calculated_store());
            if steps.make_confirmed(&list).is_err() {
                is_refused = true;
                // The sheet got too small for a part of the list.
                assert_eq!(
                    repeatable(steps.calculated_store()),
                    made_before,
                    "story {seed}"
                );
            }
        }
        took_back_after_refusal += u32::from(is_refused);

        if seed.is_multiple_of(2) {
            steps.take_back();
            assert_eq!(
                everything(&store),
                random_number,
                "taken back in story {seed}"
            );
        } else {
            let made = steps.finish().unwrap();
            let after = repeatable(&store);
            let redo = store.make_undo(&made.undo).unwrap().undo;
            assert_eq!(repeatable(&store), before, "undo of story {seed}");
            store.make_undo(&redo).unwrap();
            assert_eq!(repeatable(&store), after, "redo of story {seed}");
        }
    }
    assert!(
        took_back_after_refusal > 0,
        "some lists are refused halfway"
    );
}

/// Rows in another order, or cells cut to another place, perhaps on the other sheet.
pub(super) fn random_sort_or_cut(random: &mut Random, store: &CellStore) -> Change {
    let sheet_ids = ["s1", "s2"].map(|id| SheetId::new(id).unwrap());
    let from = random.below(2);
    let cells = &store.sheets[from].cells;
    let size = (cells.row_count(), cells.n_cols());
    let (row, column) = (random.below(size.0), random.below(size.1));
    let rows = 1 + random.below((size.0 - row).min(4));
    let columns = 1 + random.below((size.1 - column).min(3));
    let area = Area::new(at(row, column), at(row + rows - 1, column + columns - 1));

    if random.below(3) == 0 && rows > 1 {
        let mut order: Vec<_> = (0..index(rows)).collect();
        for last in (1..rows).rev() {
            order.swap(last, random.below(last + 1));
        }
        // Rows that all stay are no sort.
        if order.is_sorted() {
            order.rotate_left(1);
        }
        let sorted = SheetArea {
            sheet_id: sheet_ids[from].clone(),
            area,
        };
        let row_order = RowOrder::from_permutation(order).unwrap();
        return Change::Permute(RowSort::new(&sorted, row_order).unwrap());
    }

    let to = random.below(2);
    let target = &store.sheets[to].cells;
    let first = at(
        random.below(target.row_count().saturating_sub(rows) + 1),
        random.below(target.n_cols().saturating_sub(columns) + 1),
    );
    let cut = Cut::new(area, first).unwrap();
    if from == to {
        Change::Shift {
            sheet: sheet_ids[from].clone(),
            shift: Shift::Cut(cut),
        }
    } else {
        Change::CutToSheet {
            source: sheet_ids[from].clone(),
            target: sheet_ids[to].clone(),
            cut,
        }
    }
}

/// As [`random_sort_or_cut`], or cells that push others aside or let them move up.
fn random_rearrangement(random: &mut Random, store: &CellStore) -> Change {
    if random.below(3) != 0 {
        return random_sort_or_cut(random, store);
    }

    let from = random.below(2);
    let cells = &store.sheets[from].cells;
    let lines = |random: &mut Random, axis: Axis, line_count: usize| {
        let first = random.below(line_count);
        let count = 1 + random.below((line_count - first).min(3));
        Lines::new(axis, index(first), index(count)).unwrap()
    };
    let rows = lines(random, Axis::Row, cells.row_count());
    let columns = lines(random, Axis::Column, cells.n_cols());
    let (along, across) = if random.below(2) == 0 {
        (rows, columns)
    } else {
        (columns, rows)
    };
    let shift = if random.below(2) == 0 {
        LineShift::Insert(along)
    } else {
        LineShift::Remove(along)
    };
    Change::Shift {
        sheet: SheetId::new(["s1", "s2"][from]).unwrap(),
        shift: Shift::Part(PartShift::new(shift, across).unwrap()),
    }
}

#[test]
fn undo_and_redo_of_sorts_cuts_and_pushed_cells_lead_back_and_forth() {
    let mut made_count = 0;
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut store = two_sheets();
        // Cuts take the random number into ranges that others read.
        store.set_number(1, 2, 0, 1.0, 0);
        let mut states = vec![repeatable(&store)];
        let mut undos: Vec<Undo> = Vec::new();
        for _ in 0..4 {
            let change = random_rearrangement(&mut random, &store);
            let before = whole_store(&store);
            match store.make_confirmed(std::slice::from_ref(&change)) {
                Ok(made) => {
                    undos.push(made.undo);
                    states.push(repeatable(&store));
                }
                // It would tear a merge apart, for example.
                Err(_) => assert_eq!(whole_store(&store), before, "{change:?} in {seed}"),
            }
        }
        made_count += undos.len();

        let mut redos = Vec::new();
        for (undo, before) in undos.iter().zip(&states).rev() {
            redos.push(store.make_undo(undo).unwrap().undo);
            assert_eq!(&repeatable(&store), before, "undo in story {seed}");
        }
        for (redo, after) in redos.iter().rev().zip(&states[1..]) {
            store.make_undo(redo).unwrap();
            assert_eq!(&repeatable(&store), after, "redo in story {seed}");
        }
    }
    assert!(made_count > 1_000, "most of them are made: {made_count}");
}

#[test]
fn sorts_cuts_and_pushed_cells_that_are_taken_back_leave_everything_as_it_was() {
    for seed in 1..=STORIES {
        take_sorts_and_cuts_back(two_sheets(), seed);
        take_sorts_and_cuts_back(with_names_and_a_table(), seed);
        take_sorts_and_cuts_back(with_a_pivot(), seed);
    }
}

fn take_sorts_and_cuts_back(mut store: CellStore, seed: u64) {
    let mut random = Random(seed);
    let before = whole_store(&store);

    let mut steps = store.changes_in_steps();
    for _ in 0..3 {
        let change = random_rearrangement(&mut random, steps.store());
        let _is_refused = steps.make_confirmed(&[change]).is_err();
        if random.below(2) == 0 {
            let _calculated = steps.calculated_store();
        }
    }
    steps.take_back();
    assert_eq!(whole_store(&store), before, "story {seed}");
}

#[test]
fn moves_that_are_taken_back_leave_names_tables_and_pivots_as_they_were() {
    for seed in 1..=STORIES {
        take_moves_back("cells", two_sheets, seed);
        take_moves_back("names", with_names_and_a_table, seed);
        take_moves_back("pivot", with_a_pivot, seed);
    }
}

fn take_moves_back(name: &str, start: fn() -> CellStore, seed: u64) {
    let mut random = Random(seed);
    let (mut tried, mut untouched) = (start(), start());
    let before = whole_store(&tried);

    let mut steps = tried.changes_in_steps();
    for _ in 0..=random.below(3) {
        let (sheet, sheet_id) = [(0, "s1"), (1, "s2")][random.below(2)];
        let shift = random_line_shift(&mut random, steps.store(), sheet);
        // It would tear the table, for example.
        let _is_refused = steps.make_confirmed(&[shift_on(sheet_id, shift)]).is_err();
        if random.below(2) == 0 {
            let _calculated = steps.calculated_store();
        }
    }
    steps.take_back();
    assert_eq!(whole_store(&tried), before, "{name}, story {seed}");

    // What is left behind unseen shows in what comes after.
    let next = [shift_of(random_line_shift(&mut random, &tried, 0))];
    let refusals = [&mut tried, &mut untouched].map(|store| store.make_confirmed(&next).err());
    assert_eq!(refusals[0], refusals[1], "{name}, story {seed}");
    let (after, expected) = (whole_store(&tried), whole_store(&untouched));
    assert_eq!(after, expected, "{name}, next edit after story {seed}");
}

#[test]
fn lines_that_the_sheet_does_not_have_are_refused() {
    let mut store = two_sheets();
    let before = everything(&store);
    let row_count = u32::try_from(ROWS).unwrap();
    let past_the_end = Lines::new(Axis::Row, row_count, 1).unwrap();

    let refused = store.make_confirmed(&[shift_of(LineShift::Remove(past_the_end))]);
    assert!(matches!(refused, Err(ChangeRefusal::OutsideSheet(_))));
    assert_eq!(everything(&store), before);

    // Right behind the last row is a place for new ones.
    store
        .make_confirmed(&[shift_of(LineShift::Insert(past_the_end))])
        .unwrap();
}
