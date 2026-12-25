//! Notes, links and merges as edits of the store.

use sheetwrite_document::{EditStatus, ProblemCode};

use super::{apply, check, codes, put, store, write};
use crate::store::CellStore;

const NOTE: &str = r#"{"id":"o1","cell":"B2","text":"Old"}"#;

fn store_with_objects() -> CellStore {
    let mut store = store();
    put(
        &mut store,
        &[
            (
                "protectedRange",
                r#"{"id":"r1","areas":["C1:C3"],"permission":"finance"}"#,
            ),
            ("note", NOTE),
            (
                "link",
                r#"{"id":"o2","areas":["C2"],"target":{"web":"https://example.com/"}}"#,
            ),
        ],
    );
    store
}

fn add_object(object_type: &str, object: &str) -> String {
    format!(
        r#"[{{"action":"setObject","sheetName":"Data","type":"{object_type}","object":{object}}}]"#
    )
}

fn change_object(object_type: &str, id: &str, object: &str) -> String {
    format!(
        r#"[{{"action":"setObject","sheetName":"Data","type":"{object_type}","id":"{id}","object":{object}}}]"#
    )
}

fn remove_object(object_type: &str, id: &str) -> String {
    format!(
        r#"[{{"action":"removeObject","sheetName":"Data","type":"{object_type}","id":"{id}"}}]"#
    )
}

#[test]
fn a_note_is_added_changed_and_removed() {
    let added = r#"{"id":"n0000000000000001-0000000001","cell":"C1","text":"New"}"#;

    for (edits, announced_id, expected) in [
        (
            add_object("note", r#"{"cell":"C1","text":"New"}"#),
            "n0000000000000001-0000000001",
            format!("[{added},{NOTE}]"),
        ),
        (
            change_object("note", "o1", r#"{"shown":true}"#),
            "o1",
            r#"[{"id":"o1","cell":"B2","text":"Old","shown":true}]"#.to_owned(),
        ),
        (remove_object("note", "o1"), "o1", "[]".to_owned()),
    ] {
        let mut store = store_with_objects();

        let (result, _) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{edits}");
        let changed = result.effects.changed_objects.iter();
        let ids: Vec<_> = changed.map(|(key, _)| key.id.as_str()).collect();
        assert_eq!(ids, [announced_id], "{edits}");
        assert_eq!(store.sheet_objects(0, "note"), Some(expected), "{edits}");
    }
}

#[test]
fn a_refused_edit_of_an_object_says_why_and_changes_nothing() {
    for (edits, code) in [
        (
            change_object("note", "o1", r#"{"text":"Old"}"#),
            ProblemCode::NoChange,
        ),
        (remove_object("note", "gone"), ProblemCode::ObjectNotFound),
        (
            add_object("note", r#"{"cell":"B2","text":"New"}"#),
            ProblemCode::CellHasNote,
        ),
        (
            add_object("note", r#"{"cell":"B2"}"#),
            ProblemCode::InvalidEdit,
        ),
        (
            change_object("note", "o1", r#"{"text":null}"#),
            ProblemCode::InvalidEdit,
        ),
        (
            add_object("note", r#"{"cell":"B99","text":"New"}"#),
            ProblemCode::OutsideSheet,
        ),
        (
            r#"[{"action":"setObject","type":"note","object":{"cell":"B3","text":"New"}}]"#
                .to_owned(),
            ProblemCode::InvalidEdit,
        ),
        (
            change_object("link", "o2", r#"{"areas":["D4"]}"#),
            ProblemCode::Protected,
        ),
        (
            remove_object("protectedRange", "r1"),
            ProblemCode::Protected,
        ),
    ] {
        let mut store = store_with_objects();
        let objects = |store: &CellStore| {
            ["note", "link", "protectedRange"].map(|kind| store.sheet_objects(0, kind))
        };
        let before = objects(&store);

        let checked = check(&mut store, &edits);
        let (applied, _) = apply(&mut store, &edits);

        for result in [checked, applied] {
            let found: Vec<_> = codes(&result).into_iter().map(|(code, _)| code).collect();
            assert_eq!(found, [code], "{edits}");
        }
        assert_eq!(objects(&store), before, "{edits}");
    }
}

fn merge(target: &str) -> String {
    format!(r#"[{{"action":"mergeCells","target":"{target}"}}]"#)
}

struct RecordedMerge {
    /// Written before.
    cells: &'static [(&'static str, &'static str)],
    objects: &'static [(&'static str, &'static str)],
    target: &'static str,
    merged: &'static str,
    /// What the cells hold afterwards.
    left: &'static [(&'static str, &'static str)],
    left_objects: [(&'static str, &'static str); 2],
}

const LINK: &str = r#"{"id":"l","areas":["C3"],"target":{"web":"https://example.com/"}}"#;
const LINK_IN_CORNER: &str =
    r#"[{"id":"l","areas":["B2"],"target":{"web":"https://example.com/"}}]"#;
const NOTE_IN_C3: &str = r#"{"id":"o","cell":"C3","text":"Mine"}"#;

/// Recorded in Excel 16.0 build 20625.
const RECORDED_MERGES: &[RecordedMerge] = &[
    RecordedMerge {
        cells: &[("Data!C3", r#""x""#)],
        objects: &[("link", LINK)],
        target: "Data!B2:D4",
        merged: "B2:D4",
        left: &[(
            "Data!B2:D4",
            r#"[["x",null,null],[null,null,null],[null,null,null]]"#,
        )],
        left_objects: [("link", LINK_IN_CORNER), ("note", "[]")],
    },
    RecordedMerge {
        cells: &[("Data!B2", r#""stays""#), ("Data!C3", r#""x""#)],
        objects: &[("link", LINK), ("note", NOTE_IN_C3)],
        target: "Data!B2:D4",
        merged: "B2:D4",
        left: &[("Data!B2:C3", r#"[["stays",null],[null,null]]"#)],
        left_objects: [("link", "[]"), ("note", "[]")],
    },
    RecordedMerge {
        cells: &[
            ("Data!C3", r#"{"formula":"=1+1"}"#),
            ("Data!D4", "7"),
            ("Data!E9", r#"{"formula":"=C3*10"}"#),
        ],
        objects: &[],
        target: "Data!B2:D4",
        merged: "B2:D4",
        left: &[
            ("Data!B2:C3", r#"[[{"formula":"=1+1"},null],[null,null]]"#),
            ("Data!D4", "null"),
            ("Data!E9", r#"{"formula":"=B2*10"}"#),
        ],
        left_objects: [("link", "[]"), ("note", "[]")],
    },
    RecordedMerge {
        cells: &[
            ("Data!B2", "1"),
            ("Data!C3", "2"),
            ("Data!E9", r#"{"formula":"=C3*10"}"#),
        ],
        objects: &[("merge", r#"{"id":"m","area":"C3:E3"}"#)],
        target: "Data!B2:D4",
        merged: "B2:E4",
        left: &[
            ("Data!B2:C3", "[[1,null],[null,null]]"),
            ("Data!E9", r#"{"formula":"=C3*10"}"#),
        ],
        left_objects: [("link", "[]"), ("note", "[]")],
    },
];

#[test]
fn a_merge_leaves_what_excel_leaves() {
    for case in RECORDED_MERGES {
        let mut store = store();
        for (target, values) in case.cells {
            let (written, _) = apply(&mut store, &write(target, values));
            assert_eq!(codes(&written), [], "{target}");
        }
        put(&mut store, case.objects);

        let (result, _) = apply(&mut store, &merge(case.target));

        assert_eq!(codes(&result), [], "{:?}", case.cells);
        let merges = store.sheet_objects(0, "merge").unwrap();
        let area = format!(r#""area":"{}"}}]"#, case.merged);
        assert!(merges.ends_with(&area), "{merges}");
        assert_eq!(merges.matches("area").count(), 1, "{merges}");
        for (target, values) in case.left {
            let again = check(&mut store, &write(target, values));
            assert_eq!(
                again.status,
                EditStatus::Unchanged,
                "{:?} {target}",
                case.cells
            );
        }
        for (object_type, objects) in case.left_objects {
            let left = store
                .sheet_objects(0, object_type)
                .unwrap_or_else(|| "[]".to_owned());
            assert_eq!(left, objects, "{:?}", case.cells);
        }
    }
}

#[test]
fn a_merge_inside_a_spill_stops_it() {
    let mut store = store();
    store.set_formula(0, 1, 1, "=SEQUENCE(3)", 0);

    let (result, _) = apply(&mut store, &merge("Data!B3:C3"));

    assert_eq!(codes(&result), []);
    let formula = check(
        &mut store,
        &write(
            "Data!B2:B4",
            r#"[[{"formula":"=SEQUENCE(3)"}],[null],[null]]"#,
        ),
    );
    assert_eq!(formula.status, EditStatus::Unchanged);
    assert_eq!(store.get_cell(0, 1, 1).string().as_deref(), Some("#SPILL!"));
}

#[test]
fn a_refused_merge_changes_nothing() {
    let table = r#"{"id":"t","name":"Sales","area":"C3:D5","columns":[{"id":"1","name":"a"},{"id":"2","name":"b"}]}"#;
    let locked = r#"{"id":"r1","areas":["C3"],"permission":"finance"}"#;
    let merged = r#"{"id":"m","area":"B2:D4"}"#;

    for (object, edits, code) in [
        (
            ("table", table),
            merge("Data!B2:D4"),
            ProblemCode::OverlapsTable,
        ),
        (
            ("protectedRange", locked),
            merge("Data!B2:D4"),
            ProblemCode::Protected,
        ),
        (("merge", merged), merge("Data!C3"), ProblemCode::NoChange),
        (
            ("merge", merged),
            merge("Data!B2:B99"),
            ProblemCode::OutsideSheet,
        ),
        (
            ("merge", merged),
            add_object("merge", r#"{"area":"F2:G3"}"#),
            ProblemCode::InvalidEdit,
        ),
    ] {
        let mut store = store();
        store.set_number(0, 2, 2, 5.0, 0);
        put(&mut store, &[object]);
        let before = store.sheet_objects(0, "merge");

        let (result, _) = apply(&mut store, &edits);

        let found: Vec<_> = codes(&result).into_iter().map(|(found, _)| found).collect();
        assert_eq!(found, [code], "{edits}");
        assert_eq!(store.sheet_objects(0, "merge"), before, "{edits}");
        let kept = check(&mut store, &write("Data!C3", "5"));
        assert_ne!(kept.status, EditStatus::Changed, "{edits}");
    }
}

/// Nobody asked for the mark, so whoever shows the workbook hears of it only here.
#[test]
fn an_edit_also_announces_the_marks_of_its_spills() {
    let mut store = store();
    let formula = |text: &str| format!(r#"{{"formula":"{text}"}}"#);
    apply(&mut store, &write("Data!A2", &formula("=SEQUENCE(1,3)")));

    let (result, _) = apply(&mut store, &write("Data!B1", &formula("=SEQUENCE(3)")));

    let marks = store.sheet_objects(0, "spillHolder").unwrap();
    let announced: Vec<_> = result.effects.changed_objects.iter().collect();
    assert!(!announced.is_empty(), "{marks}");
    for (key, _) in announced {
        assert!(marks.contains(key.id.as_str()), "{key:?} in {marks}");
    }
}
