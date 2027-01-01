//! Two workbooks: what one of them makes arrives at the other one as bytes.

use sheetwrite_document::{to_json, ConfirmedEdit, OnDemandCode, StyleId};

use super::undo::put_on_sheet;
use super::*;

const OBJECT_TYPES: [&str; 6] = [
    "merge",
    "conditionalFormat",
    "validationRule",
    "protectedRange",
    "note",
    "table",
];

struct TwoWorkbooks {
    maker: Workbook,
    receiver: Workbook,
    /// The last local revision of the maker that has arrived.
    heard: u32,
}

/// "Data" and "Other" with a number in each cell of A1:F12, and an object on "Data".
fn workbook_with(object: Option<(&str, &str)>) -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(8, 16);
        store.set_sheet_name(sheet, id, name);
    }
    let mut workbook = Workbook::new(store);
    let rows = (0..12).map(|row| {
        let cells = (1..7).map(|column| (row * 10 + column).to_string());
        format!("[{}]", cells.collect::<Vec<_>>().join(","))
    });
    let values = format!("[{}]", rows.collect::<Vec<_>>().join(","));
    write(&mut workbook, "Data!A1:F12", &values);
    write(&mut workbook, "Other!A1:F12", &values);
    if let Some((object_type, json)) = object {
        put_on_sheet(&mut workbook, "s1", object_type, json);
    }
    workbook
}

/// What a person sees and what the next edit meets. The number of a style means nothing in
/// another workbook.
fn meaning(workbook: &Workbook) -> Vec<String> {
    let store = workbook.store();
    let mut all = Vec::new();
    for sheet in [0, 1] {
        let objects =
            OBJECT_TYPES.map(|own| format!("{own}: {:?}", store.sheet_objects(sheet, own)));
        all.extend(objects);
        for (row, column) in (0..20).flat_map(|row| (0..10).map(move |column| (row, column))) {
            let cell = store.get_cell(sheet, row, column);
            let style = store.styles.get(StyleId::from_number(cell.style()));
            all.push(format!(
                "{sheet} {row} {column}: {:?} {} {:?} {:?}",
                store.formula_source(sheet, row, column),
                cell.num(),
                cell.string(),
                style.map(to_json),
            ));
        }
    }
    all
}

impl TwoWorkbooks {
    fn with(object: Option<(&str, &str)>) -> Self {
        let mut receiver = workbook_with(object);
        // So that its numbers of styles are others.
        let style =
            r#"{"action":"setCellStyle","target":"Other!H16","style":{"font":{"italic":true}}}"#;
        make(&mut receiver, style);
        receiver.undo(&UndoOptions::default());

        let mut maker = workbook_with(object);
        maker.keep_edits();
        let heard = maker.store().local_revision();
        Self {
            maker,
            receiver,
            heard,
        }
    }

    fn arrive(&mut self, context: &str) {
        let sent = self.maker.edits_after(self.heard);
        assert_eq!(sent.len(), 1, "{context}");
        for own in sent {
            self.heard = own.local_revision;
            let edit = ConfirmedEdit::from_bytes(&own.bytes, OnDemandCode::Loaded).unwrap();
            let made = self.receiver.make_confirmed_edit(edit);
            assert!(made.is_ok(), "{context}: {made:?}");
        }
        let (here, there) = (meaning(&self.maker), meaning(&self.receiver));
        let differs = here.iter().zip(&there).find(|(one, other)| one != other);
        assert_eq!(differs, None, "{context}");
    }
}

#[test]
fn each_edit_undo_and_redo_is_made_elsewhere_as_its_maker_made_it() {
    let rule = |areas: &str, formula: &str| {
        format!(
            r#"{{"id":"o1","areas":["{areas}"],"priority":1,"condition":{{"formula":"{formula}"}}}}"#
        )
    };
    let (beside, split) = (rule("C3:D5", "=$A$1>0"), rule("B2:D5", "=$A1>3"));
    let pasted_over = rule("D7:E7", "=A1>3");
    let table = r#"{"id":"o1","name":"T1","area":"A2:B6","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;

    for (object, edit) in [
        // 48 cells with one formula, and a style that the receiver doesn't have.
        (
            None,
            r#"{"action":"writeCells","target":"Data!A1:F8","values":{"formula":"=1+1"}}"#,
        ),
        (
            None,
            r#"{"action":"enterText","target":"Data!B2","text":"5%"}"#,
        ),
        (
            None,
            r#"{"action":"copyCells","source":"Data!A1:B3","target":"Other!C4"}"#,
        ),
        (None, r#"{"action":"clearCells","target":"Data!A1:B3"}"#),
        (
            None,
            r#"{"action":"moveCells","source":"Data!A1:B3","startCell":"Other!C4"}"#,
        ),
        (
            None,
            r#"{"action":"insertCells","target":"Data!B2:C3","shift":"down"}"#,
        ),
        (
            None,
            r#"{"action":"sortRows","target":"Data!A1:C6","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
        ),
        // An inserted line beside a rule makes it longer, and one that comes back doesn't.
        (
            Some(("conditionalFormat", beside.as_str())),
            r#"{"action":"deleteCells","target":"Data!E:E"}"#,
        ),
        // The cut makes two equal rules of one. An edit would join them, an undo doesn't.
        (
            Some(("conditionalFormat", split.as_str())),
            r#"{"action":"moveCells","source":"Data!A1:B3","startCell":"Data!B2"}"#,
        ),
        // The redo's move takes half of the rule away, so that isn't sent a second time.
        (
            Some(("conditionalFormat", pasted_over.as_str())),
            r#"{"action":"moveCells","source":"Other!D2:F5","startCell":"Data!B4"}"#,
        ),
        // The undo takes a row out of a table again.
        (
            Some(("table", table)),
            r#"{"action":"moveCells","source":"Data!11:11","startCell":"Data!A4","destinationMode":"insert"}"#,
        ),
    ] {
        let mut both = TwoWorkbooks::with(object);
        let options = UndoOptions::default();

        make(&mut both.maker, edit);
        both.arrive(edit);
        for step in ["undo", "redo", "second undo"] {
            let result = if step == "redo" {
                both.maker.redo(&options)
            } else {
                both.maker.undo(&options)
            };
            let context = format!("{step} of {edit}");
            assert_eq!(result.status, EditStatus::Changed, "{context}: {result:?}");
            both.arrive(&context);
        }
    }
}

#[test]
fn a_workbook_keeps_only_what_it_made_and_only_when_asked() {
    let mut workbook = workbook_with(None);
    write(&mut workbook, "Data!A1", "[[7]]");
    assert!(workbook.edits_after(0).is_empty());

    workbook.keep_edits();
    let first = write(&mut workbook, "Data!A1", "[[2]]").local_revision;
    // The second edit of the list is refused, so the first one isn't made either.
    let refused = r#"[{"action":"writeCells","target":"Data!A2","values":[[3]]},{"action":"deleteCells","target":"Nowhere!1:1"}]"#;
    let result = workbook.edit(edits_from_json(refused).unwrap(), &EditOptions::default());
    assert_eq!(result.status, EditStatus::Refused);
    workbook.check(
        edits_from_json(&format!("[{INSERT_ROW_1}]")).unwrap(),
        &EditOptions::default(),
    );
    let second = write(&mut workbook, "Data!A3", "[[4]]").local_revision;

    let revisions = |workbook: &Workbook, after| {
        let sent = workbook.edits_after(after).into_iter();
        sent.map(|own| own.local_revision).collect::<Vec<_>>()
    };
    assert_eq!(revisions(&workbook, 0), [first, second]);
    assert_eq!(revisions(&workbook, first), [second]);
    workbook.forget_edits(first);
    assert_eq!(revisions(&workbook, 0), [second]);
}

/// Nobody knows what was in the deleted cells of column D, so nobody could be told. What comes
/// later still gets through.
#[test]
fn an_undo_that_can_not_be_sent_is_not_made() {
    let mut workbook = undo::paged();
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    workbook.keep_edits();
    let before = workbook.store().local_revision();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused);
    assert_eq!(codes(&undone), [ProblemCode::EditNotSupported]);
    assert_eq!(workbook.store().local_revision(), before);
    assert!(!workbook.can_undo());
    write(&mut workbook, "Data!A1", "[[1]]");
    assert_eq!(workbook.edits_after(0).len(), 1);
}
