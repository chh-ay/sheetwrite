//! Everything together in one story: names, a table that moves can tear apart, notes and
//! merges, typed values under and beside spills, circular formulas and random numbers.

use sheetwrite_document::{
    Change, DocumentObject, MadeBy, ObjectChange, ObjectChanges, ObjectScope, SheetId,
};

use sheetwrite_document::from_json;

use super::tests::{
    random_line_shift, random_sort_or_cut, shift_on, with_a_pivot, with_names_and_a_table,
};
use crate::store::edits::made_changes::tests::{block, cells, Content, Random, COLUMNS, ROWS};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

const STORIES: u64 = 600;

/// Names, a table, notes and merges; typed values under and beside spills; circular formulas,
/// random numbers, and formulas on the other sheet that read all of it.
fn with_everything() -> CellStore {
    let mut store = with_names_and_a_table();
    store.begin_mutation();
    store.set_formula(0, 5, 0, "=SEQUENCE(2,2)*A1", 0);
    store.set_formula(0, 8, 3, "=E9+1", 0);
    store.set_formula(0, 8, 4, "=D9+1", 0);
    store.set_formula(0, 0, 4, "=RAND()+A1", 0);
    store.set_formula(1, 7, 1, "=SUM(Data!A6#)", 0);
    store.set_formula(1, 8, 1, "=Data!E1+Rate", 0);
    store.set_formula(1, 0, 3, "=SEQUENCE(3,2)+Data!A1", 0);
    store.commit_sources();
    store
}

const NEAR: [Content; 12] = [
    Content::Blank,
    Content::Blank,
    Content::Number(1.0),
    Content::Number(2.0),
    Content::Text("typed"),
    Content::Formula("=SEQUENCE(2,2)*A1"),
    Content::Formula("=SEQUENCE(1,3)+A1"),
    Content::Formula("=IF(A1>1,SEQUENCE(3,2),A1)"),
    Content::Formula("=Rate+Twice"),
    Content::Formula("=SUM(Sales[Amount])"),
    Content::Formula("=B2+C3"),
    Content::Formula("=RAND()"),
];

fn random_cells(random: &mut Random) -> Change {
    let place = match random.below(4) {
        0 => (0, 0),
        _ => (random.below(ROWS), random.below(COLUMNS)),
    };
    let (rows, columns) = (
        1 + random.below(2.min(ROWS - place.0)),
        1 + random.below(2.min(COLUMNS - place.1)),
    );

    let contents: Vec<_> = (0..rows * columns)
        .map(|_| NEAR[random.below(NEAR.len())])
        .collect();
    let style = (random.below(3) == 0).then_some(2);
    cells(place, block(rows, columns, &contents, style))
}

fn random_note(random: &mut Random) -> Change {
    let number = random.below(1_000);
    let row = 1 + random.below(ROWS);
    let json = format!(r#"{{"id":"x{number}","cell":"B{row}","text":"new"}}"#);

    let put = ObjectChange::Put {
        scope: ObjectScope::Sheet(SheetId::new("s1").unwrap()),
        object: DocumentObject::Note(from_json(&json).unwrap()),
    };
    Change::Document(ObjectChanges::new(vec![put]).unwrap().into())
}

fn random_step(random: &mut Random, store: &CellStore) -> Change {
    match random.below(5) {
        0 | 1 => random_cells(random),
        2 => random_note(random),
        // They need a few rows and columns.
        3 if store
            .sheets
            .iter()
            .all(|data| data.cells.row_count() >= 5 && data.cells.n_cols() >= 4) =>
        {
            random_sort_or_cut(random, store)
        }
        _ => {
            let (sheet, id) = [(0, "s1"), (0, "s1"), (1, "s2")][random.below(3)];
            shift_on(id, random_line_shift(random, store, sheet))
        }
    }
}

#[test]
fn everything_together_is_taken_back_whole_and_goes_on_the_same() {
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let (mut tried, mut untouched) = (with_everything(), with_everything());
        // Both have an edit behind them, so that the start isn't always the same.
        let first = [random_step(&mut random, &tried)];
        let is_made = [&mut tried, &mut untouched].map(|each| each.make_changes(&first).is_ok());
        assert_eq!(is_made[0], is_made[1]);
        let before = whole_store(&tried);

        let mut steps = tried.changes_in_steps(MadeBy::Peer);
        for _ in 0..=random.below(5) {
            let list: Vec<_> = (0..=random.below(2))
                .map(|_| random_step(&mut random, steps.store()))
                .collect();
            let _is_refused = steps.make(&list).is_err();
            if random.below(3) > 0 {
                let _calculated = steps.calculated_store();
            }
        }
        steps.take_back();
        assert_eq!(whole_store(&tried), before, "taken back in story {seed}");

        for number in 1..=3 {
            let next = [random_step(&mut random, &tried)];
            let made = [&mut tried, &mut untouched].map(|each| each.make_changes(&next).is_ok());
            assert_eq!(made[0], made[1], "both make it or both refuse it");
            let (after, expected) = (whole_store(&tried), whole_store(&untouched));
            assert_eq!(after, expected, "edit {number} after story {seed}");
        }
    }
}

#[test]
fn a_pivot_answers_the_same_after_a_check() {
    let mut store = with_a_pivot();
    let before = whole_store(&store);
    let number = |row, column| {
        let content = block(1, 1, &[Content::Number(1_000.0)], None);
        cells((row, column), content)
    };

    let mut steps = store.changes_in_steps(MadeBy::Peer);
    steps.make(&[number(2, 2)]).unwrap();
    let _calculated = steps.calculated_store();
    steps.take_back();
    assert_eq!(whole_store(&store), before);

    // The next edit of its source gives the same as without the check.
    let mut untouched = with_a_pivot();
    store.make_changes(&[number(3, 2)]).unwrap();
    untouched.make_changes(&[number(3, 2)]).unwrap();
    assert_eq!(whole_store(&store), whole_store(&untouched));
}
