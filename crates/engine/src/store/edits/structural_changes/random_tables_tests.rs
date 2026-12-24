//! Random edits of a workbook with four tables, all taken back and made again. Each
//! table and each cell must come back as it was.

use sheetwrite_base::{Area, Cut, Shift};
use sheetwrite_document::{from_json, Change, ObjectChanges, SheetId, Undo};

use super::tests::{everything, random_line_shift, random_sort_or_cut, shift_on};
use crate::store::edits::made_changes::tests::{at, Random};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

const STORIES: u64 = 800;
const EDITS: usize = 5;
const ROWS: usize = 14;
const COLUMNS: usize = 9;
/// Side by side, one below the other, with totals and without a header.
const TABLES: [(&str, &str, &str); 4] = [
    ("t1", "s1", r#""area":"A2:B5""#),
    ("t2", "s1", r#""area":"D2:E6","totals":true"#),
    ("t3", "s1", r#""area":"A8:B11""#),
    ("t4", "s2", r#""area":"B3:C7","hideHeader":true"#),
];

fn put_table((id, sheet_id, fields): (&str, &str, &str)) -> String {
    format!(
        r#"{{"type":"table","sheetId":"{sheet_id}","put":{{"id":"{id}","name":"Name_{id}",{fields},"columns":[{{"id":"c1","name":"One"}},{{"id":"c2","name":"Two"}}]}}}}"#
    )
}

fn with_four_tables() -> CellStore {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(COLUMNS, ROWS);
        store.set_sheet_name(sheet, id, name);
    }

    store.begin_mutation();
    for (sheet, row, column) in (0..2)
        .flat_map(|sheet| (0..ROWS * COLUMNS).map(move |at| (sheet, at / COLUMNS, at % COLUMNS)))
    {
        store.set_string(sheet, row, column, &format!("{sheet} {row} {column}"), 0);
    }
    store.set_formula(0, 12, 7, "=A3&D4&Other!B4", 0);
    store.commit_sources();

    let tables = TABLES.map(put_table).join(",");
    let changed = store.change_objects(&format!("[{tables}]"));
    assert!(changed.starts_with(r#"{"changed""#), "{changed}");
    store
}

fn tables(store: &CellStore) -> Vec<String> {
    [0, 1]
        .map(|sheet| format!("{:?}", store.sheet_objects(sheet, "table")))
        .to_vec()
}

fn seen(store: &CellStore) -> Vec<String> {
    everything(store).into_iter().chain(tables(store)).collect()
}

fn document_change(changes: &str) -> Change {
    Change::Document(from_json::<ObjectChanges>(changes).unwrap().into())
}

/// A whole table, often onto another one.
fn table_cut(random: &mut Random) -> Change {
    let (first, last) = [((1, 0), (4, 1)), ((1, 3), (5, 4)), ((7, 0), (10, 1))][random.below(3)];
    let from = Area::new(at(first.0, first.1), at(last.0, last.1));
    let to = at(random.below(8), random.below(7));
    let cut = Cut::new(from, to).unwrap();
    let [source, target] = ["s1", "s2"].map(|id| SheetId::new(id).unwrap());

    if random.below(3) == 0 {
        Change::CutToSheet {
            source,
            target,
            cut,
        }
    } else {
        Change::Shift {
            sheet: source,
            shift: Shift::Cut(cut),
        }
    }
}

/// What a move can bring along: a table that goes, or one that comes to another place.
fn table_behind(random: &mut Random) -> Change {
    let table @ (id, sheet_id, _) = TABLES[random.below(TABLES.len())];
    if random.below(3) > 0 {
        return document_change(&format!(
            r#"[{{"type":"table","sheetId":"{sheet_id}","remove":"{id}"}}]"#
        ));
    }

    let row = 1 + random.below(9);
    let area = format!(r#""area":"F{row}:G{}""#, row + 3);
    document_change(&format!("[{}]", put_table((table.0, table.1, &area))))
}

const KINDS: [&str; 4] = ["lines", "sort or cut", "table cut", "table alone"];

fn random_edit(random: &mut Random, store: &CellStore) -> (usize, Vec<Change>) {
    let kind = random.below(KINDS.len());
    let first = match kind {
        0 => shift_on("s1", random_line_shift(random, store, 0)),
        1 => random_sort_or_cut(random, store),
        2 => table_cut(random),
        _ => return (kind, vec![table_behind(random)]),
    };

    let mut edit = vec![first];
    if random.below(3) == 0 {
        edit.push(table_behind(random));
    }
    (kind, edit)
}

#[test]
fn every_edit_with_tables_is_undone_and_redone_exactly() {
    // Of each kind: made with a change to the tables, and refused.
    let mut counts = [[0_u32; 2]; KINDS.len()];
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut store = with_four_tables();
        let mut states = vec![seen(&store)];
        let mut undos: Vec<Undo> = Vec::new();

        for _ in 0..EDITS {
            let (kind, edit) = random_edit(&mut random, &store);
            let (whole, tables_before) = (whole_store(&store), tables(&store));
            if let Ok(made) = store.make_changes(&edit) {
                undos.push(made.undo);
                states.push(seen(&store));
                counts[kind][0] += u32::from(tables(&store) != tables_before);
            } else {
                counts[kind][1] += 1;
                assert_eq!(whole_store(&store), whole, "{edit:?} refused in {seed}");
            }
        }

        // Back, forth, and back again: the second undo is made of the redo.
        for way in 0..3 {
            let mut backwards = Vec::new();
            states.reverse();
            for (step, expected) in undos.iter().rev().zip(&states[1..]) {
                let made = store.make_undo(step);
                let undo = made.unwrap_or_else(|why| panic!("way {way} in {seed}: {why:?}"));
                backwards.push(undo.undo);
                assert_eq!(&seen(&store), expected, "way {way} in story {seed}");
            }
            undos = backwards;
        }
    }

    for (kind, [with_tables, refused]) in KINDS.iter().zip(counts) {
        assert!(with_tables > 100, "{kind}: {with_tables} changed a table");
        assert!(refused > 0, "{kind}: none refused");
    }
}
