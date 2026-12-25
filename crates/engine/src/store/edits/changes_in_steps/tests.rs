use std::cell::Cell;
use std::rc::Rc;

use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    from_json, Change, DocumentObject, ObjectChange, ObjectChanges, ObjectId, ObjectKey,
    ObjectScope, ObjectType, SheetId, Undo,
};

use crate::eval::custom::CustomFunction;
use crate::store::edits::made_changes::tests::{
    area, block, cells, load_all, random_change, seen, store, Content, Random, COLUMNS, ROWS,
};
use crate::store::edits::whole_store::whole_store;
use crate::store::pivot_tests::{fixture, install, SUM};
use crate::store::CellStore;
use crate::types::Value;

const STORIES: u64 = 400;
const UNSAVED_MAX: usize = 1_000;

/// How often the store has called the function of the host.
type CallCount = Rc<Cell<u32>>;

fn random_list(random: &mut Random, by_cell: &mut CellStore) -> Vec<Change> {
    let count = 1 + random.below(3);
    (0..count).map(|_| random_change(random, by_cell)).collect()
}

/// One without a data source, one with all cells loaded, and one with none.
fn store_of_story(seed: u64) -> CellStore {
    let unsaved_max = (!seed.is_multiple_of(3)).then_some(UNSAVED_MAX);
    let mut store = store(unsaved_max);
    if seed % 3 == 1 {
        load_all(&mut store);
    }
    store
}

/// A store with formulas whose results can't be calculated again.
fn store_with_kept_results(seed: u64) -> (CellStore, CallCount) {
    let mut store = store_of_story(seed);
    let calls = Rc::new(Cell::new(0));
    let counted = Rc::clone(&calls);
    store.install_custom_function(
        "COUNTED",
        CustomFunction {
            implementation: Rc::new(move |_, _| {
                counted.set(counted.get() + 1);
                Value::Number(f64::from(counted.get()))
            }),
            volatile: false,
        },
    );
    store.begin_mutation();
    store.set_formula(0, ROWS - 1, 0, "=RAND()+A1", 0);
    store.set_formula(0, ROWS - 1, 1, "=COUNTED(A1)", 0);
    store.set_formula(0, ROWS - 1, 2, "=C9+A1", 0);
    // The second one spills only once a step writes a number.
    let spilling = ["=SEQUENCE(3,2)+A1", "=IF(ISNUMBER(A1),SEQUENCE(3,2),1)"];
    store.set_formula(0, 4, 3, spilling[usize::from(seed % 2 == 1)], 0);
    store.commit_sources();
    (store, calls)
}

#[test]
fn steps_end_like_one_edit_after_the_other_and_have_one_undo() {
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut by_cell = store_of_story(seed);
        let (mut in_steps, mut one_by_one) = (store_of_story(seed), store_of_story(seed));
        let before = seen(&in_steps);

        let mut steps = in_steps.changes_in_steps();
        for _ in 0..3 {
            let changes = random_list(&mut random, &mut by_cell);
            steps.make_confirmed(&changes).unwrap();
            one_by_one.make_confirmed(&changes).unwrap();
            if random.below(2) == 0 {
                let _calculated = steps.calculated_store();
            }
        }
        let made = steps.finish().unwrap();
        assert_eq!(seen(&in_steps), seen(&one_by_one), "story {seed}");

        let redo = in_steps.make_confirmed(made.undo.changes()).unwrap().undo;
        assert_eq!(seen(&in_steps), before, "undo of story {seed}");
        in_steps.make_confirmed(redo.changes()).unwrap();
        assert_eq!(seen(&in_steps), seen(&one_by_one), "redo of story {seed}");
    }
}

#[test]
fn steps_that_are_taken_back_leave_nothing_behind() {
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut by_cell = store_of_story(seed);
        let (mut tried, calls) = store_with_kept_results(seed);
        let (before, calls_before) = (whole_store(&tried), calls.get());

        let mut steps = tried.changes_in_steps();
        for _ in 0..=random.below(3) {
            steps
                .make_confirmed(&random_list(&mut random, &mut by_cell))
                .unwrap();
            if random.below(3) > 0 {
                let _calculated = steps.calculated_store();
            }
        }
        let calls_in_steps = calls.get();
        steps.take_back();

        assert_eq!(whole_store(&tried), before, "story {seed}");
        assert_eq!(calls.get(), calls_in_steps, "no call to take back {seed}");

        // Whatever is left behind unseen shows in the next edit.
        let (mut untouched, untouched_calls) = store_with_kept_results(seed);
        assert_eq!(untouched_calls.get(), calls_before);
        let next = random_list(&mut random, &mut by_cell);
        let revisions =
            [&mut tried, &mut untouched].map(|each| each.make_confirmed(&next).unwrap().revision);
        assert_eq!(revisions[0], revisions[1], "revision after story {seed}");
        // The steps called the function more often, so its next result differs.
        let without_counted = |store: &CellStore| {
            let counted = format!("{},1:", ROWS - 1);
            let mut cells = seen(store);
            cells.retain(|cell| !cell.starts_with(&counted));
            cells
        };
        assert_eq!(
            without_counted(&tried),
            without_counted(&untouched),
            "next edit after story {seed}"
        );
    }
}

/// One cell, whose content makes a spill, moves it, or stands in its way.
fn change_near_spills(random: &mut Random) -> Change {
    const CONTENTS: [Content; 7] = [
        Content::Blank,
        Content::Number(1.0),
        Content::Number(2.0),
        Content::Formula("=SEQUENCE(2,2)*A1"),
        Content::Formula("=SEQUENCE(1,3)+A1"),
        Content::Formula("=SEQUENCE(3,1)"),
        Content::Formula("=IF(A1>1,SEQUENCE(3,2),A1)"),
    ];
    // Often the cell that the formulas read, so that results change in between.
    let place = match random.below(4) {
        0 => (0, 0),
        _ => (random.below(5), random.below(COLUMNS)),
    };
    let content = CONTENTS[random.below(CONTENTS.len())];
    cells(place, block(1, 1, &[content], None))
}

#[test]
fn typed_values_and_spills_over_them_are_the_same_after_taking_back() {
    for seed in 1..=STORIES * 5 {
        let start = || {
            let mut random = Random(seed);
            let mut store = store_of_story(seed);
            for _ in 0..8 {
                let change = change_near_spills(&mut random);
                store.make_confirmed(&[change]).unwrap();
            }
            (store, random)
        };
        let (mut tried, mut random) = start();
        let (mut untouched, _) = start();
        let before = whole_store(&tried);
        assert_eq!(whole_store(&untouched), before, "same start in {seed}");

        let mut steps = tried.changes_in_steps();
        for _ in 0..=random.below(6) {
            steps
                .make_confirmed(&[change_near_spills(&mut random)])
                .unwrap();
            let _calculated = steps.calculated_store();
        }
        steps.take_back();
        assert_eq!(whole_store(&tried), before, "story {seed}");

        // What is left behind unseen shows in what comes after.
        for _ in 0..3 {
            let next = [change_near_spills(&mut random)];
            tried.make_confirmed(&next).unwrap();
            untouched.make_confirmed(&next).unwrap();
            let (after, expected) = (whole_store(&tried), whole_store(&untouched));
            assert_eq!(after, expected, "next edit after story {seed}");
        }
    }
}

/// A merge that comes or goes among the spills, or rows that move both.
fn change_of_merges_near_spills(random: &mut Random) -> Change {
    let id = format!("m{}", random.below(3));
    let scope = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let change = match random.below(6) {
        0..=2 => return change_near_spills(random),
        3 => {
            let first = u32::try_from(random.below(5)).unwrap();
            let lines = Lines::new(Axis::Row, first, 1).unwrap();
            let shift = [LineShift::Insert(lines), LineShift::Remove(lines)][random.below(2)];
            return Change::Shift {
                sheet: SheetId::new("s1").unwrap(),
                shift: Shift::Lines(shift),
            };
        }
        4 => ObjectChange::Remove(ObjectKey {
            scope,
            object_type: ObjectType::Merge,
            id: ObjectId::new(&id).unwrap(),
        }),
        _ => {
            let (row, column) = (1 + random.below(5), random.below(COLUMNS - 1));
            let [left, right] = [column, column + 1].map(|at| ["A", "B", "C", "D", "E", "F"][at]);
            let json = format!(r#"{{"id":"{id}","area":"{left}{row}:{right}{row}"}}"#);
            ObjectChange::Put {
                scope,
                object: DocumentObject::Merge(from_json(&json).unwrap()),
            }
        }
    };

    Change::Document(ObjectChanges::new(vec![change]).unwrap().into())
}

fn with_merges_and_spills(seed: u64) -> (CellStore, Random) {
    let mut random = Random(seed);
    let mut store = store_of_story(seed);
    store.set_sheet_name(0, "s1", "Data");
    for _ in 0..8 {
        let change = change_of_merges_near_spills(&mut random);
        let _is_refused = store.make_confirmed(&[change]).is_err();
    }

    // A merge that the spills there haven't met yet: nothing is calculated.
    if seed.is_multiple_of(2) {
        let area = ["A2:B2", "B2:C2", "C3:D3"][random.below(3)];
        let put = format!(r#"{{"id":"waiting","area":"{area}"}}"#);
        let change = format!(r#"[{{"type":"merge","sheetId":"s1","put":{put}}}]"#);
        let _answer = store.change_objects(&change);
    }

    (store, random)
}

fn blocked_count(store: &CellStore) -> usize {
    let shown = seen(store);
    shown.iter().filter(|cell| cell.contains("#SPILL!")).count()
}

#[track_caller]
fn check_undo_and_redo(store: &mut CellStore, undo: &Undo, shown_before: &[String]) {
    let shown = seen(store);
    let redo = store.make_confirmed(undo.changes()).unwrap().undo;
    assert_eq!(seen(store), shown_before, "undo");
    store.make_confirmed(redo.changes()).unwrap();
    assert_eq!(seen(store), shown, "redo");
}

#[test]
fn merges_that_stop_spills_are_the_same_after_taking_back_and_after_undo() {
    let (mut stopped, mut freed) = (0, 0);

    for seed in 1..=STORIES * 10 {
        let (mut tried, mut random) = with_merges_and_spills(seed);
        let (mut untouched, _) = with_merges_and_spills(seed);
        let before = whole_store(&tried);
        assert_eq!(whole_store(&untouched), before, "same start in {seed}");

        let mut steps = tried.changes_in_steps();
        for _ in 0..=random.below(6) {
            let blocked_before = blocked_count(steps.calculated_store());
            let change = change_of_merges_near_spills(&mut random);
            let is_of_merges = matches!(change, Change::Document(_));
            let is_made = steps.make_confirmed(&[change]).is_ok();
            let blocked_after = blocked_count(steps.calculated_store());
            if is_made && is_of_merges {
                stopped += usize::from(blocked_after > blocked_before);
                freed += usize::from(blocked_after < blocked_before);
            }
        }
        steps.take_back();
        assert_eq!(whole_store(&tried), before, "taken back in story {seed}");

        for each in [&mut tried, &mut untouched] {
            each.recompute_changed();
        }
        let (after, expected) = (whole_store(&tried), whole_store(&untouched));
        assert_eq!(after, expected, "the waiting merge in story {seed}");

        for number in 1..=3 {
            let next = [change_of_merges_near_spills(&mut random)];
            let shown_before = seen(&tried);
            let both = [&mut tried, &mut untouched].map(|each| each.make_confirmed(&next).ok());
            let (after, expected) = (whole_store(&tried), whole_store(&untouched));
            assert_eq!(after, expected, "edit {number} after story {seed}");

            if let [Some(made), _] = both {
                check_undo_and_redo(&mut tried, &made.undo, &shown_before);
                // From here on, the revisions of the two differ.
                break;
            }
        }
    }

    assert!(stopped > 100, "merges stop spills: {stopped}");
    assert!(freed > 50, "and let them go again: {freed}");
}

#[test]
fn an_edit_notes_only_the_spills_that_it_changes() {
    for spill_count in [100, 200, 400] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, spill_count * 2);
        store.set_sheet_name(sheet, "s1", "Data");
        store.begin_mutation();
        for spill in 0..spill_count {
            store.set_formula(sheet, spill * 2, 1, "=SEQUENCE(2,1)", 0);
        }
        store.set_formula(sheet, 0, 1, "=SEQUENCE(2,1)*A1", 0);
        store.commit_sources();
        let before = whole_store(&store);

        let mut steps = store.changes_in_steps();
        let number = block(1, 1, &[Content::Number(3.0)], None);
        // Nothing reads the first cell. The second is read by one spill.
        for (place, noted_count) in [((5, 3), 0), ((0, 0), 1)] {
            steps
                .make_confirmed(&[cells(place, number.clone())])
                .unwrap();
            let noted = steps.calculated_store().sheets[0].spill.noted_count();
            assert_eq!(noted, noted_count, "beside {spill_count} spills");
        }
        steps.take_back();
        assert_eq!(whole_store(&store), before);
    }
}

#[test]
fn a_cell_that_waited_for_a_calculation_still_does_after_taking_back() {
    let mut store = store(None);
    store.begin_mutation();
    store.set_formula(0, 0, 1, "=A1*2", 0);
    store.commit_sources();
    store.set_number(0, 0, 0, 21.0, 0);

    let mut random = Random(1);
    let mut by_cell = self::store(None);
    let mut steps = store.changes_in_steps();
    steps
        .make_confirmed(&[random_change(&mut random, &mut by_cell)])
        .unwrap();
    let _calculated = steps.calculated_store();
    steps.take_back();

    store.commit_sources();
    assert_eq!(store.get_cell(0, 0, 1).num().to_bits(), 42.0_f64.to_bits());
}

#[test]
fn a_refused_step_leaves_the_ones_before_it() {
    let mut store = store(None);
    let mut random = Random(3);
    let mut by_cell = self::store(None);
    let good = random_change(&mut random, &mut by_cell);
    let outside = Change::ClearCells(area((ROWS, 0), (ROWS, 0)));

    let mut alone = self::store(None);
    alone.make_confirmed(std::slice::from_ref(&good)).unwrap();

    let mut steps = store.changes_in_steps();
    steps.make_confirmed(&[good]).unwrap();
    assert!(steps.make_confirmed(&[outside]).is_err());
    steps.finish().unwrap();
    assert_eq!(seen(&store), seen(&alone));
}

#[test]
fn the_limit_of_unsaved_cells_counts_for_the_whole_edit() {
    const LIMIT: usize = 3;
    let too_many = cells(
        (0, 0),
        block(LIMIT + 1, 1, &[Content::Number(1.0); LIMIT + 1], None),
    );
    let mut store = store(Some(LIMIT));
    let before = whole_store(&store);

    let mut unlimited = self::store(Some(UNSAVED_MAX));
    let taking_away = unlimited
        .make_confirmed(std::slice::from_ref(&too_many))
        .unwrap()
        .undo;

    let mut steps = store.changes_in_steps();
    steps
        .make_confirmed(std::slice::from_ref(&too_many))
        .unwrap();
    assert!(steps.finish().is_err());
    assert_eq!(whole_store(&store), before);

    let mut steps = store.changes_in_steps();
    steps.make_confirmed(&[too_many]).unwrap();
    steps.make_confirmed(taking_away.changes()).unwrap();
    steps.finish().unwrap();
    assert_eq!(store.sheets[0].cells.unsaved_places().count(), 0);
}

#[test]
fn a_pivot_shows_and_calculates_the_same_after_taking_back() {
    const SOURCE_ROWS: usize = 12;
    let with_pivot = || {
        let (mut store, source, output) = fixture(SOURCE_ROWS);
        store.set_sheet_name(source, "s1", "Data");
        install(&mut store, source, output, SOURCE_ROWS, &[SUM]);
        (store, output)
    };
    let shown = |store: &CellStore, output: u32| -> Vec<String> {
        let places = (0..8).flat_map(|row| (0..6).map(move |column| (row, column)));
        let texts = places.map(|(row, column)| {
            let cell = store.get_cell(output, row, column);
            format!("{} {} {:?}", cell.kind(), cell.num(), cell.string())
        });
        texts.collect()
    };
    let number = |row: usize| cells((row, 2), block(1, 1, &[Content::Number(1_000.0)], None));

    let (mut tried, output) = with_pivot();
    let (mut untouched, _) = with_pivot();
    let (before, whole_before) = (shown(&tried, output), whole_store(&tried));

    let mut steps = tried.changes_in_steps();
    steps.make_confirmed(&[number(2)]).unwrap();
    let in_between = shown(steps.calculated_store(), output);
    assert_ne!(in_between, before, "the pivot reads the cell");
    steps.take_back();
    assert_eq!(whole_store(&tried), whole_before);

    for store in [&mut tried, &mut untouched] {
        store.make_confirmed(&[number(5)]).unwrap();
    }
    assert_eq!(shown(&tried, output), shown(&untouched, output));
}
