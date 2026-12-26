use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::CellReference;
use crate::document::ids::SheetId;
use crate::document::Document;
use crate::edit::moved_cells::MovedCells;
use crate::record::{from_json, to_json};

const TWO_AREAS: &str = concat!(
    r#"{"areas":["#,
    r#"{"sheetId":"data","area":"A1:A3"},"#,
    r#"{"sheetId":"data","area":"A5"}"#,
    r"]}"
);

fn without_row(reference: &str, sheet: &str, row_index: u32) -> String {
    let sheet_id = SheetId::new(sheet).unwrap();
    let removed = Lines::new(Axis::Row, row_index, 1).unwrap();
    let moved = MovedCells::on_sheet(&sheet_id, Shift::Lines(LineShift::Remove(removed)));
    let before: CellReference = from_json(reference).unwrap();

    to_json(&before.after_move(&moved))
}

#[test]
fn each_area_follows_its_cells_on_its_own() {
    let after = without_row(TWO_AREAS, "data", 4);

    assert_eq!(
        after,
        concat!(
            r#"{"areas":["#,
            r#"{"sheetId":"data","area":"A1:A3"},"#,
            r"null]}"
        )
    );
    // What is gone stays gone.
    assert_eq!(without_row(&after, "data", 9), after);
}

#[test]
fn an_area_after_a_deleted_one_is_read_again() {
    let after = without_row(TWO_AREAS, "data", 9).replacen(
        r#"{"sheetId":"data","area":"A1:A3"}"#,
        "null",
        1,
    );
    let read: CellReference = from_json(&after).unwrap();

    assert_eq!(to_json(&read), after);
    assert!(after.contains(r#"null,{"sheetId""#), "{after}");
}

#[test]
fn other_sheets_and_names_leave_it_as_it_is() {
    let name = r#"{"name":"Totals"}"#;

    assert_eq!(without_row(TWO_AREAS, "other", 0), TWO_AREAS);
    assert_eq!(without_row(name, "data", 0), name);
}

#[test]
fn refuses_what_is_no_reference() {
    for text in [
        "{}",
        r#"{"areas":[]}"#,
        r#"{"name":""}"#,
        r#"{"areas":[null],"name":"Totals"}"#,
    ] {
        assert!(from_json::<CellReference>(text).is_err(), "{text}");
    }
}

#[test]
fn an_area_on_a_missing_sheet_is_gone() {
    let reference =
        r#"{"areas":[{"sheetId":"data","area":"A1"},{"sheetId":"other","area":"B2:C3"}]}"#;
    let read: CellReference = from_json(reference).unwrap();
    let left = |sheets: &[&str]| {
        let document = Document::with_sheets(sheets);
        to_json(&read.without_missing_sheets(document.tabs()))
    };

    assert_eq!(left(&["data", "other"]), reference);
    let without_first = r#"{"areas":[null,{"sheetId":"other","area":"B2:C3"}]}"#;
    assert_eq!(left(&["other"]), without_first);

    // Read again, it still has the second area.
    let again: CellReference = from_json(without_first).unwrap();
    assert_eq!(to_json(&again), without_first);
}
