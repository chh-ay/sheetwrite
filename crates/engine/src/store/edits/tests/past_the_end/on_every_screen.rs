//! Somebody makes an edit, and everybody else hears of its changes. How many cells a screen
//! stores must not show in what it holds afterwards.

use sheetwrite_document::{cells_lost, A1Reference, LostContent};

use super::*;
use crate::sheet_handle::SheetHandle;
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::edits::made_changes::tests::{block, cells, Content};

const TABLE_ON_LAST_ROWS: &str = r#"{"id":"t1","name":"Sales","area":"K1048572:L1048576",
    "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}"#;

/// Also the last cells of the sheet, which [`held`] leaves out.
pub(super) fn held_to_the_end(store: &CellStore) -> String {
    let last_rows = (1_048_568..1_048_576).flat_map(|row| (0..20).map(move |column| (row, column)));
    let last_columns = (0..45).flat_map(|row| (16_376..16_384).map(move |column| (row, column)));
    let mut all = held(store);
    for (row, column) in last_rows.chain(last_columns) {
        let cell = store.get_cell(0, row, column);
        let formula = store.formula_source(0, row, column);
        let style = store.cell_style_id(0, row, column);
        all += &format!("{}/{}/{formula:?}/{style} ", cell.kind(), cell.num());
    }
    all
}

pub(super) fn screen(size: Size, objects: Objects<'_>, is_in_pages: bool) -> CellStore {
    let mut store = sheet_of(size);
    if is_in_pages {
        store.convert_sheet_to_local_paged(SheetHandle::from_raw(0));
    }
    put(&mut store, objects);
    store.recompute(0);
    store
}

/// What the others get for an edit and for its undo, and what the sender holds after the
/// edit, after its undo and after its redo. `None` for an edit that changes nothing.
fn sent(mut sender: CellStore, edit: &str) -> Option<([Vec<Change>; 2], [String; 3])> {
    let made = apply(&mut sender, &format!("[{edit}]")).1?;
    let edited = held_to_the_end(&sender);
    let undo = made.changes.undo;
    let redo = sender.make_undo(&undo).unwrap().undo;
    sender.recompute(0);
    let undone = held_to_the_end(&sender);
    sender.make_undo(&redo).unwrap();
    sender.recompute(0);
    let redone = held_to_the_end(&sender);
    Some((
        [changes_of(&redo), changes_of(&undo)],
        [edited, undone, redone],
    ))
}

fn heard(mut other: CellStore, [edit, undo]: &[Vec<Change>; 2]) -> Result<[String; 3], String> {
    let mut hear = |changes: &[Change]| {
        let made = other.make_confirmed(changes);
        made.map_err(|refusal| format!("{refusal:?}"))?;
        other.recompute(0);
        Ok::<_, String>(held_to_the_end(&other))
    };
    Ok([hear(edit)?, hear(undo)?, hear(edit)?])
}

#[test]
fn an_edit_ends_the_same_on_every_screen_that_hears_of_it() {
    let near: Objects<'_> = &[
        ("conditionalFormat", FORMAT),
        ("validationRule", RULE),
        ("merge", r#"{"id":"m","area":"H11:I14"}"#),
        ("note", NOTE),
    ];
    let on_the_last_lines: Objects<'_> = &[
        ("note", NOTE_ON_LAST_ROW),
        ("note", NOTE_ON_LAST_COLUMN),
        ("merge", MERGE_ON_LAST_ROWS),
    ];
    let screens = [
        (near, SMALL, LARGE),
        (near, LARGE, SMALL),
        (on_the_last_lines, SMALL, ALL_ROWS),
        (on_the_last_lines, ALL_ROWS, SMALL),
        (on_the_last_lines, SMALL, ALL_COLUMNS),
        (on_the_last_lines, ALL_COLUMNS, SMALL),
    ];

    let mut wrong = Vec::new();
    let mut compared_count = 0;
    for edit in EDITS {
        for (objects, from, to) in screens {
            let Some((changes, own)) = sent(screen(from, objects, false), edit) else {
                continue;
            };
            compared_count += 1;
            let other = heard(screen(to, objects, false), &changes);
            // No sheet can store all columns down to Excel's last row.
            let is_too_large = to == ALL_COLUMNS && other == Err("NoRoom(FarCell)".to_owned());
            if other.as_ref() != Ok(&own) && !is_too_large {
                wrong.push(format!(
                    "{edit} from {from:?} to {to:?}:\n  {own:?}\n  {other:?}"
                ));
            }
        }
    }
    println!("{compared_count} edits compared");
    assert!(compared_count > 100, "{compared_count}");
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// From one line to nearly the whole sheet, on dense sheets and on sheets in pages. When an
/// object refuses the insert, it does so on every screen.
#[test]
fn an_insert_of_any_size_does_the_same_on_every_screen() {
    let on_the_end: [Objects<'_>; 3] = [
        &[("merge", MERGE_ON_LAST_ROWS), ("validationRule", RULE)],
        &[("table", TABLE_ON_LAST_ROWS)],
        &[("note", NOTE), ("conditionalFormat", FORMAT)],
    ];
    let some_lines = [
        (Axis::Row, 3, 2, ALL_ROWS),
        (Axis::Row, 1_048_570, 5, ALL_ROWS),
        (Axis::Column, 3, 2, ALL_COLUMNS),
    ];
    let nearly_all = [
        (Axis::Row, 2, 1_048_570, (30, 9)),
        (Axis::Row, 0, 1_048_576, (30, 9)),
        (Axis::Column, 2, 16_380, (13, 40)),
        (Axis::Column, 0, 16_384, (13, 40)),
    ];
    let mut wrong = Vec::new();
    let mut made_count = 0;
    for (index, objects) in on_the_end.into_iter().enumerate() {
        let large = nearly_all.into_iter().filter(|_| index == 0);
        for (axis, first, count, other_size) in some_lines.into_iter().chain(large) {
            let insert = insert_of(Lines::new(axis, first, count).unwrap());
            let after = |size, is_in_pages| {
                let mut store = screen(size, objects, is_in_pages);
                let undo = store.make_confirmed(std::slice::from_ref(&insert))?.undo;
                store.recompute(0);
                let edited = held_to_the_end(&store);
                // A table on the last rows refuses this, and then on every screen.
                let undone = store.make_undo(&undo).map(drop);
                store.recompute(0);
                Ok::<_, ChangeRefusal>((edited, undone, held_to_the_end(&store)))
            };
            let small = after(SMALL, false);
            made_count += usize::from(small.is_ok());
            for (size, is_in_pages) in [(SMALL, true), (other_size, false), (other_size, true)] {
                let other = after(size, is_in_pages);
                if other != small {
                    wrong.push(format!(
                        "{insert:?} with {objects:?}, {size:?}, pages {is_in_pages}:\n  {small:?}\n  {other:?}"
                    ));
                }
            }
        }
    }
    assert_eq!(made_count, 13);
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn last_rows(store: &CellStore) -> [f64; 2] {
    [1_048_574, 1_048_575].map(|row| store.get_cell(0, row, 1).num())
}

/// Each insert pushes one of the two filled rows off.
#[test]
fn two_inserts_in_one_edit_or_in_two_name_what_each_pushes_off() {
    let number = |row, own| cells((row, 1), block(1, 1, &[Content::Number(own)], None));
    let filled = [number(1_048_574, 6.0), number(1_048_575, 7.0)];
    let inserts = [2, 5].map(|row| insert_of(Lines::new(Axis::Row, row, 1).unwrap()));
    let lost = cells_lost(
        A1Reference::new(
            Some("Data"),
            Area::new(at(1_048_575, 0), at(1_048_575, 16_383)),
        ),
        LostContent::Known,
    );

    for is_in_pages in [false, true] {
        let mut store = screen(SMALL, &[], is_in_pages);
        store.make_confirmed(&filled).unwrap();
        let before = held_to_the_end(&store);

        let together = store.make_confirmed(&inserts).unwrap();
        assert_eq!(together.losses, [lost.clone(), lost.clone()]);
        assert_eq!(last_rows(&store), [0.0, 0.0]);
        store.recompute(0);
        let after = held_to_the_end(&store);
        store.make_undo(&together.undo).unwrap();
        assert_eq!(last_rows(&store), [6.0, 7.0]);
        store.recompute(0);
        assert_eq!(held_to_the_end(&store), before);

        for insert in &inserts {
            let one = store.make_confirmed(std::slice::from_ref(insert)).unwrap();
            assert_eq!(one.losses, std::slice::from_ref(&lost));
        }
        store.recompute(0);
        assert_eq!(held_to_the_end(&store), after);
    }
}

#[test]
fn cells_that_are_not_loaded_fall_off_and_come_back_not_loaded() {
    let gone = MoveChange::Shift {
        sheet: SheetId::new("gone").unwrap(),
        shift: Shift::Lines(LineShift::Insert(Lines::new(Axis::Row, 2, 1).unwrap())),
    };
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(2, 1_048_576, 256, 1 << 20, 100);
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    store.set_number(sheet, 1_048_575, 1, 7.0, 0);
    store.commit_sources();
    let is_loaded = |store: &CellStore| {
        let cells = &store.sheets[SheetHandle::from_raw(sheet)].cells;
        [0, 1].map(|column| cells.is_loaded(1_048_575, column))
    };
    assert_eq!(is_loaded(&store), [false, true]);

    let insert = insert_of(Lines::new(Axis::Row, 2, 1).unwrap());
    let before = whole_store(&store);
    let refused = store.make_confirmed(&[insert.clone(), gone.into()]);
    assert!(refused.is_err());
    assert_eq!(whole_store(&store), before);

    let made = store.make_confirmed(&[insert]).unwrap();
    let last_row = Area::new(at(1_048_575, 0), at(1_048_575, 1));
    let lost = cells_lost(
        A1Reference::new(Some("Data"), last_row),
        LostContent::NotLoaded,
    );
    assert_eq!(made.losses, [lost]);

    store.make_undo(&made.undo).unwrap();
    assert_eq!(is_loaded(&store), [false, true]);
    assert_eq!(store.get_cell(sheet, 1_048_575, 1).num(), 7.0);
}
