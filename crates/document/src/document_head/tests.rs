use super::*;
use crate::document::Document;
use crate::record::to_json;

const ORDERS: &str = r##"{"version":1,"settings":{"protection":{"locksSheets":true},"calculation":{"iterates":true,"maxIterations":50,"maxChange":0.01}},"styles":[{},{"font":{"bold":true}}],"sheets":[{"sheetId":"s1","name":"Orders","filledCells":1500000,"cells":["A1","A50002"],"rowsToCome":[{"firstIndex":200,"lastIndex":89999},{"firstIndex":90200,"lastIndex":250000}],"settings":{"frozen":{"rowCount":1}},"objects":[{"type":"note","object":{"id":"n1","cell":"B2","text":"Paid"}}]},{"sheetId":"s2","name":"Rates","visibility":"hidden","kind":"dashboard","tabColor":"#00b050"}],"objectPieces":2,"optional":["sheetwrite/undo"]}"##;

fn read(text: &str) -> Result<DocumentHead, Box<Problem>> {
    DocumentHead::from_json(text, OnDemandCode::Loaded)
}

/// A workbook with one sheet that has these fields, too.
fn with_sheet(fields: &str) -> String {
    format!(r#"{{"version":1,"sheets":[{{"sheetId":"s1","name":"Data",{fields}}}]}}"#)
}

#[test]
fn a_head_is_written_as_it_was_read() {
    assert_eq!(to_json(&read(ORDERS).unwrap()), ORDERS);

    let empty = r#"{"version":1}"#;
    assert_eq!(to_json(&read(empty).unwrap()), empty);
}

#[test]
fn an_empty_document_takes_all_that_a_head_says() {
    let said = read(ORDERS).unwrap();
    let mut document = Document::default();
    let changes = said.clone().take_changes();
    document.change_as_this_person(changes).unwrap();

    let [orders, rates] = document.tabs().as_slice() else {
        panic!("two sheets");
    };
    assert_eq!(
        (orders.name.as_str(), rates.name.as_str()),
        ("Orders", "Rates")
    );
    let shown = [orders, rates].map(|tab| tab.visibility);
    assert_eq!(shown, [SheetVisibility::Visible, SheetVisibility::Hidden]);
    assert_eq!(
        [orders, rates].map(|tab| (tab.kind, tab.color.is_some())),
        [(SheetKind::Worksheet, false), (SheetKind::Dashboard, true)]
    );

    let [sheet, _] = said.sheets.0.as_slice() else {
        panic!("two sheets");
    };
    assert_eq!(document.settings(&orders.sheet_id), Some(&sheet.settings));
    let StatedObject(note) = &sheet.objects.0[0];
    let key = ObjectKey::of(note, &ObjectScope::Sheet(orders.sheet_id.clone()));
    assert_eq!(document.objects().object(&key), Some(note));
}

#[test]
fn a_wrong_head_is_refused_with_its_place() {
    let note = r#"{"type":"note","object":{"id":"n1","cell":"B2","text":"Paid"}}"#;
    let cases = [
        ("{".to_owned(), "The text is not JSON."),
        (
            r#"{"sheets":[]}"#.to_owned(),
            "document.version is missing.",
        ),
        (
            r#"{"version":0}"#.to_owned(),
            "document.version has to be 1 or more.",
        ),
        (
            with_sheet(r#""color":1"#),
            "document.sheets[0].color doesn't exist.",
        ),
        (
            with_sheet(r#""cells":["A1","XFE1"]"#),
            "document.sheets[0].cells[1] has a value that isn't allowed there, or is there twice.",
        ),
        (
            with_sheet(r#""cells":["A1","B2","A1"]"#),
            "document.sheets[0].cells: A1 is there twice.",
        ),
        (
            with_sheet(r#""kind":"dashboard","cells":["A1"]"#),
            "document.sheets[0].cells: a dashboard has none.",
        ),
        (
            with_sheet(
                r#""rowsToCome":[{"firstIndex":1,"lastIndex":4},{"firstIndex":4,"lastIndex":5}]"#,
            ),
            "document.sheets[0].rowsToCome has ranges that overlap or aren't in order.",
        ),
        (
            with_sheet(r#""rowsToCome":[{"firstIndex":5,"lastIndex":4}]"#),
            "document.sheets[0].rowsToCome has ranges that overlap or aren't in order.",
        ),
        (
            with_sheet(r#""rowsToCome":[{"firstIndex":1,"lastIndex":1048576}]"#),
            "document.sheets[0].rowsToCome has rows that no sheet has.",
        ),
        (
            with_sheet(&format!(r#""objects":[{note},{note}]"#)),
            "document.sheets[0].objects[1]: the note \"n1\" is there twice.",
        ),
        (
            format!(r#"{{"version":1,"objects":[{note}]}}"#),
            "document.objects[0]: a note can't be there.",
        ),
    ];
    for (text, message) in cases {
        assert_eq!(read(&text).unwrap_err().message, message, "{text}");
    }
}

/// The table holds equal styles once, so those behind them have other numbers than places.
#[test]
fn each_cell_keeps_its_look_when_styles_of_the_list_are_equal() {
    let size = |points: u32| format!(r#"{{"font":{{"size":{points}}}}}"#);
    let list = [size(10), size(12), size(12), size(10), size(14)].join(",");
    let mut head = read(&format!(r#"{{"version":1,"styles":[{list}]}}"#)).unwrap();
    let said = head.styles.0.clone();

    let (table, ids) = head.take_styles();

    assert_eq!(ids[0], StyleId::NOT_LISTED);
    assert_eq!(ids.len(), said.len() + 1);
    for (style, &id) in said.iter().zip(&ids[1..]) {
        assert_eq!(table.get(id).unwrap().font.size, style.font.size);
    }
    assert_eq!([ids[1], ids[4]], [StyleId::PLAIN; 2]);
}

#[test]
fn objects_that_come_apart_join_those_of_their_sheet() {
    let note = |id: &str, cell: &str| {
        format!(r#"{{"type":"note","object":{{"id":"{id}","cell":"{cell}","text":"Paid"}}}}"#)
    };
    let on = |sheet: &str, object: &str| format!(r#"[{{{sheet}"object":{object}}}]"#);
    let head = || read(ORDERS).unwrap();
    let add = |saved: &mut DocumentHead, text: &str| {
        let added = saved.add_objects(text, 1, OnDemandCode::Loaded);
        let checked = added.and_then(|()| saved.check_objects());
        checked.map_err(|problem| problem.message)
    };

    let mut saved = head();
    let rate = r#"{"type":"name","object":{"id":"n","name":"Rate","target":{"formula":"=2"}}}"#;
    add(&mut saved, &on(r#""sheetId":"s2","#, &note("n1", "A1"))).unwrap();
    add(&mut saved, &on(r#""sheetId":"s1","#, &note("n2", "C3"))).unwrap();
    add(&mut saved, &on("", rate)).unwrap();
    let counts = [
        &saved.sheets.0[0].objects,
        &saved.sheets.0[1].objects,
        &saved.objects,
    ];
    assert_eq!(counts.map(|own| own.0.len()), [2, 1, 1]);

    let cases = [
        (
            on(r#""sheetId":"s9","#, &note("n1", "A1")),
            "objects 1: the document has no sheet \"s9\".",
        ),
        (
            on(r#""sheetId":"s1","#, &note("n1", "A1")),
            "document.sheets[0].objects[1]: the note \"n1\" is there twice.",
        ),
        (
            on("", &note("n1", "A1")),
            "document.objects[0]: a note can't be there.",
        ),
    ];
    for (text, message) in cases {
        assert_eq!(add(&mut head(), &text).unwrap_err(), message);
    }
    let unread = add(&mut head(), r#"[{"object":{"type":"note"}}]"#).unwrap_err();
    assert!(unread.starts_with("objects 1[0].object"), "{unread}");
}

#[test]
fn a_sheet_says_which_cells_its_settings_and_objects_name() {
    let text = r#"{"version":1,"sheets":[{"sheetId":"s1","name":"A","settings":{
        "rows":[{"firstIndex":4999,"lastIndex":4999,"settings":{"isHidden":true}}],
        "columns":[{"firstIndex":2,"lastIndex":16383,"settings":{"isHidden":true}}]},
        "objects":[{"type":"note","object":{"id":"n1","cell":"F3","text":"Paid"}}]}]}"#;

    let head = read(text).unwrap();

    let sheet = &head.sheets.0[0];
    let last = sheet.last_named_cell();
    assert_eq!((last.row.index(), last.col.index()), (4999, 5));
    assert!(!sheet.has_active_filter());
}

#[test]
fn sheets_that_do_not_fit_together_are_refused() {
    let sheets = |list: &str| read(&format!(r#"{{"version":1,"sheets":[{list}]}}"#));
    let cases = [
        (
            r#"{"sheetId":"s1","name":"A"},{"sheetId":"s1","name":"B"}"#,
            "document.sheets: two sheets have the id \"s1\".",
        ),
        (
            r#"{"sheetId":"s1","name":"Data"},{"sheetId":"s2","name":"DATA"}"#,
            "document.sheets: another sheet has the name of the sheet with the id \"s1\".",
        ),
        (
            r#"{"sheetId":"s1","name":"A","visibility":"hidden"}"#,
            "document.sheets: at least one sheet has to be visible.",
        ),
    ];
    for (list, message) in cases {
        assert_eq!(sheets(list).unwrap_err().message, message);
    }
    assert!(sheets("").is_ok());
}

/// An older app says so, whatever else it doesn't know in the document.
#[test]
fn a_newer_document_is_refused_by_its_version_alone() {
    let text = r#"{"future":{"a":[1]},"version":2,"sheets":"none"}"#;
    assert_eq!(read(text).unwrap_err().code, ProblemCode::NewerDocument);
}
