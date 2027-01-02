use sheetwrite_base::{Axis, LineShift, Lines, Shift};

use crate::formula::a1_text::A1Text;
use crate::ids::SheetId;
use crate::moved_cells::MovedCells;
use crate::object::change::ObjectChanges;
use crate::object::DocumentObject;
use crate::Document;

/// An undo looks there for formulas that leave out the table's name.
#[test]
fn a_table_that_an_inserted_row_moves_is_in_its_new_place() {
    let mut document = Document::with_sheets(&["s1"]);
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t","name":"Sales","area":"A2:A4","columns":[{"id":"a","name":"Item"}]}}]"#;
    document.change_from_json(table).unwrap();
    let first_row = |document: &Document| {
        let saved = document.objects().saved_names();
        let rows = saved.iter().filter_map(|(_, object)| {
            let DocumentObject::Table(own) = object else {
                return None;
            };
            Some(own.area.first().row.index())
        });
        rows.collect::<Vec<_>>()
    };
    assert_eq!(first_row(&document), [1]);

    let sheet_id = SheetId::new("s1").unwrap();
    let top = Lines::between(Axis::Row, 0, 0).unwrap();
    let moved = MovedCells::on_sheet(&sheet_id, Shift::Lines(LineShift::Insert(top)));
    document
        .move_objects(&moved, ObjectChanges::default(), &A1Text)
        .unwrap();

    assert_eq!(first_row(&document), [2]);
}

/// Otherwise every typed number would copy the list.
#[test]
fn only_a_changed_name_or_table_makes_a_new_list() {
    let mut document = Document::with_sheets(&["s1"]);
    let mut change = |json: &str| {
        let before = document.objects().saved_names();
        document.change_from_json(json).unwrap();
        let after = document.objects().saved_names();
        (before.is_same_list(&after), after.iter().count())
    };
    let name = |target: &str| {
        format!(
            r#"[{{"type":"name","put":{{"id":"n","name":"Rate","target":{{"formula":"{target}"}}}}}}]"#
        )
    };

    assert_eq!(change(&name("=1")), (false, 1));
    let note = r#"[{"type":"note","sheetId":"s1","put":{"id":"o","cell":"B2","text":"New"}}]"#;
    assert_eq!(change(note), (true, 1));
    assert_eq!(change(&name("=2")), (false, 1));
    assert_eq!(change(r#"[{"type":"name","remove":"n"}]"#), (false, 0));
}
