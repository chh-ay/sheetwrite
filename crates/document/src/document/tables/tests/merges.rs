//! Tables, merges and notes that want the same cells.

use sheetwrite_base::{Axis, LineMove, LineShift, Lines, Shift};

use super::{area, described, edit, objects, sheet, table, with};
use crate::document::{Document, DocumentRefusal};
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectId, ObjectScope};
use crate::merge::{Merge, MergeArea};
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;

fn merge(at: &str) -> ObjectChange {
    ObjectChange::Put {
        scope: ObjectScope::Sheet(sheet("s1")),
        object: DocumentObject::Merge(Merge {
            id: ObjectId::new("m").unwrap(),
            area: MergeArea::new(area(at)).unwrap(),
        }),
    }
}

#[test]
fn tables_overlap_neither_each_other_nor_a_merge() {
    let mut document = with(vec![table("T", "s1 B3:D7 H1,H2,H3"), merge("G4:H4")]);

    let mut refused = |at: &str| {
        let change = ObjectChanges::new(vec![table("U", at)]).unwrap();
        document.change_as_this_person(change.into()).err()
    };
    assert!(matches!(
        refused("s1 D7:E9 a,b"),
        Some(DocumentRefusal::Object(ObjectRefusal::OverlapsTable(_)))
    ));
    assert!(matches!(
        refused("s1 G3:H7 a,b"),
        Some(DocumentRefusal::Object(ObjectRefusal::OverlapsMerge(_)))
    ));
    assert!(matches!(
        refused("s1 L3:M7 a"),
        Some(DocumentRefusal::Object(
            ObjectRefusal::TableDoesntFitItsArea(_)
        ))
    ));
    assert!(matches!(
        refused("s1 L3:M3 a,b"),
        Some(DocumentRefusal::Object(
            ObjectRefusal::TableDoesntFitItsArea(_)
        ))
    ));
    assert_eq!(refused("s1 E3:F7 a,b"), None);
}

/// Excel lets the table that was cut vanish without a word. We refuse the edit.
#[test]
fn a_table_or_a_merge_is_not_put_onto_a_table() {
    let mut document = with(vec![
        table("T", "s1 B3:D7 H1,H2,H3"),
        table("U", "s1 G3:H7 a,b"),
        merge("K1:L1"),
    ]);
    let before = objects(&document);

    for words in ["cut B3:D7 to F5", "cut K1:L1 to C5"] {
        let refusal = edit(&mut document, words).unwrap_err();
        assert!(
            matches!(refusal, ObjectRefusal::OverlapsTable(_)),
            "{words}"
        );
    }

    let onto_table = ObjectChanges::new(vec![merge("D7:E7")]).unwrap();
    let refusal = document
        .change_as_this_person(onto_table.into())
        .unwrap_err();
    assert!(matches!(
        refusal,
        DocumentRefusal::Object(ObjectRefusal::OverlapsTable(_))
    ));
    assert_eq!(objects(&document), before);
}

#[test]
fn a_merge_goes_where_it_meets_a_table_that_somebody_else_made() {
    let the_table = || table("T", "s1 B3:D7 H1,H2,H3");
    let alone = objects(&with(vec![the_table()]));

    for made_by in [MadeBy::Undo, MadeBy::Peer] {
        for (there, arriving) in [(the_table(), merge("D7:E7")), (merge("D7:E7"), the_table())] {
            let mut document = with(vec![there]);
            let before = objects(&document);

            let arrived = ObjectChanges::new(vec![arriving]).unwrap();
            let changed = document.change_tabs_and_objects(Vec::new(), arrived, made_by);
            assert_eq!(objects(&document), alone, "{made_by:?}");

            let (_, undo) = changed.unwrap();
            document.change_as_this_person(undo.into()).unwrap();
            assert_eq!(objects(&document), before, "{made_by:?}");
        }
    }
}

#[test]
fn what_was_there_first_stays_when_somebody_else_puts_another_one_there() {
    let put = |kind: &str, object: &str| {
        let change = format!(r#"{{"type":"{kind}","sheetId":"s1","put":{object}}}"#);
        crate::from_json::<ObjectChange>(&change).unwrap()
    };
    let note = |id: &str, cell: &str| {
        let object = format!(r#"{{"id":"{id}","cell":"{cell}","text":"{id}"}}"#);
        put("note", &object)
    };
    let merged = |id: &str, area: &str| {
        let object = format!(r#"{{"id":"{id}","area":"{area}"}}"#);
        put("merge", &object)
    };

    for (there, arriving, staying) in [
        (
            note("n2", "B2"),
            vec![note("n1", "B2"), note("n3", "C3")],
            vec![note("n2", "B2"), note("n3", "C3")],
        ),
        (
            merged("m2", "B2:C3"),
            vec![merged("m1", "C3:D4")],
            vec![merged("m2", "B2:C3")],
        ),
        // The second gives way to the first, so the third has room.
        (
            note("n", "A1"),
            vec![
                merged("m1", "B2:C3"),
                merged("m2", "C3:D4"),
                merged("m3", "D4:E5"),
            ],
            vec![
                note("n", "A1"),
                merged("m1", "B2:C3"),
                merged("m3", "D4:E5"),
            ],
        ),
    ] {
        let mut document = with(vec![there]);
        let arrived = ObjectChanges::new(arriving).unwrap();
        document
            .change_tabs_and_objects(Vec::new(), arrived, MadeBy::Peer)
            .unwrap();
        assert_eq!(objects(&document), objects(&with(staying)));
    }
}

/// The merge only moves along with its row, so nothing but the undo knows where it was.
#[test]
fn a_merge_in_a_row_that_a_peer_moves_into_a_table_comes_back_with_the_undo() {
    let mut document = with(vec![table("T", "s1 B3:D7 H1,H2,H3"), merge("B10:C10")]);
    let before = objects(&document);
    let sheet_id = sheet("s1");
    let row = Lines::new(Axis::Row, 9, 1).unwrap();
    let into_table = Shift::Lines(LineShift::Move(LineMove::new(row, 4).unwrap()));
    let moved = MovedCells::on_sheet(&sheet_id, into_table).made_by(MadeBy::Peer);
    let make = |document: &mut Document| {
        let nothing_else = ObjectChanges::default();
        document.move_objects(&moved, nothing_else, &A1Text)
    };

    let outcome = make(&mut document).unwrap();
    assert_eq!(described(&document), "s1 B3:D8 H1,H2,H3");
    assert_eq!(objects(&document).len(), 1);
    document.take_back_objects(outcome);
    assert_eq!(objects(&document), before);

    let lost = make(&mut document).unwrap().not_restored_by_moving_back;
    let back = moved.reversed().made_by(MadeBy::Undo);
    document.move_objects(&back, lost, &A1Text).unwrap();
    assert_eq!(objects(&document), before);
}
