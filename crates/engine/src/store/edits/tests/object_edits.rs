//! Notes, links and merges as edits of the store.

use sheetwrite_document::{
    from_json, Change, DocumentChanges, EditStatus, ProblemCode, SettingsChange, SheetId,
};

use super::{apply, check, clear, codes, paged_store, put, store, write};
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

pub(super) fn add_object(object_type: &str, object: &str) -> String {
    format!(
        r#"[{{"action":"setObject","sheetName":"Data","type":"{object_type}","object":{object}}}]"#
    )
}

pub(super) fn change_object(object_type: &str, id: &str, object: &str) -> String {
    format!(
        r#"[{{"action":"setObject","sheetName":"Data","type":"{object_type}","id":"{id}","object":{object}}}]"#
    )
}

pub(super) fn remove_object(object_type: &str, id: &str) -> String {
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
        let changed = result.changed_objects.iter();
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
const NOTE_LEFT: &str = r#"[{"id":"o1","cell":"B2","text":"Old"}]"#;
const LINK_ON_ALL: &str = r#"{"id":"l","areas":["B2:D4"],"target":{"web":"https://example.com/"}}"#;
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
    RecordedMerge {
        cells: &[("Data!C3", "5")],
        objects: &[("note", NOTE)],
        target: "Data!B2:D4",
        merged: "B2:D4",
        left: &[("Data!B2:C3", "[[null,null],[null,null]]")],
        left_objects: [("link", "[]"), ("note", NOTE_LEFT)],
    },
    RecordedMerge {
        cells: &[("Data!C3", "5")],
        objects: &[("note", NOTE_IN_C3)],
        target: "Data!B2:D4",
        merged: "B2:D4",
        left: &[("Data!B2:C3", "[[5,null],[null,null]]")],
        left_objects: [("link", "[]"), ("note", "[]")],
    },
    RecordedMerge {
        cells: &[("Data!B2", r#""stays""#)],
        objects: &[("link", LINK_ON_ALL)],
        target: "Data!B2:D4",
        merged: "B2:D4",
        left: &[("Data!B2", r#""stays""#)],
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

/// B2 and B3 are both covered afterwards, because there is a value in A2 and in A3.
#[test]
fn two_merges_in_one_edit_take_the_objects_from_both() {
    let condition = r#""condition":{"formula":"=FALSE"}"#;
    for (object_type, areas, fields, left) in [
        (
            "validationRule",
            r#"["B2:B6"]"#,
            format!(r#"{condition},"alert":{{"style":"stop"}}"#),
            r#""areas":["B4:B6"]"#,
        ),
        (
            "conditionalFormat",
            r#"["B2:B6"]"#,
            format!(r#"{condition},"priority":1"#),
            r#""areas":["B4:B6"]"#,
        ),
        (
            "link",
            r#"["B2:B3","D9"]"#,
            r#""target":{"web":"https://example.com/"}"#.to_owned(),
            r#""areas":["D9"]"#,
        ),
    ] {
        let mut store = store();
        apply(&mut store, &write("Data!A2:B3", "[[5,1],[7,2]]"));
        let object = format!(r#"{{"id":"o","areas":{areas},{fields}}}"#);
        put(&mut store, &[(object_type, &object)]);

        let (result, _) = apply(&mut store, &merge("Data!A2:B2,A3:B3"));

        assert_eq!(codes(&result), [], "{object_type}");
        let objects = store.sheet_objects(0, object_type).unwrap();
        assert!(objects.contains(left), "{objects}");
        assert_eq!(objects.matches("areas").count(), 1, "{objects}");
        let kept = check(&mut store, &write("Data!A2:B3", "[[5,null],[7,null]]"));
        assert_eq!(kept.status, EditStatus::Unchanged, "{object_type}");
    }
}

#[test]
fn whole_rows_and_columns_are_merged_past_the_stored_cells() {
    for (target, content, note, merged) in [
        ("Data!6:7", (6, 1), "Z7", "6:7"),
        ("Data!B:C", (6, 2), "C99", "B:C"),
    ] {
        let mut store = store();
        store.set_number(0, content.0, content.1, 5.0, 0);
        let far_note = format!(r#"{{"id":"n","cell":"{note}","text":"Far"}}"#);
        put(&mut store, &[("note", &far_note)]);

        let (result, _) = apply(&mut store, &merge(target));

        assert_eq!(result.status, EditStatus::Changed, "{target}: {result:?}");
        let corner = if merged == "6:7" { (5, 0) } else { (0, 1) };
        let shown = store.get_cell(0, corner.0, corner.1).num();
        assert_eq!(shown.to_bits(), 5.0f64.to_bits(), "{target}");
        assert_eq!(store.sheet_objects(0, "note").unwrap(), "[]", "{target}");
        let merges = store.sheet_objects(0, "merge").unwrap();
        assert!(
            merges.contains(&format!(r#""area":"{merged}""#)),
            "{merges}"
        );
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

/// Rows that a data source counts aren't there before it has them.
#[test]
fn objects_go_below_the_stored_rows_where_the_sheet_can_grow() {
    for edits in [
        add_object("note", r#"{"cell":"B99","text":"New"}"#),
        merge("Data!B2:B99"),
    ] {
        let (grown, _) = apply(&mut store(), &edits);
        assert_eq!(grown.status, EditStatus::Changed, "{edits}: {grown:?}");

        let (refused, _) = apply(&mut paged_store(100, |_| {}), &edits);
        let found: Vec<_> = codes(&refused).into_iter().map(|(code, _)| code).collect();
        assert_eq!(found, [ProblemCode::OutsideSheet], "{edits}");
    }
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
    let announced: Vec<_> = result.changed_objects.iter().collect();
    assert!(!announced.is_empty(), "{marks}");
    for (key, _) in announced {
        assert!(marks.contains(key.id.as_str()), "{key:?} in {marks}");
    }
}

/// On B2:B10, or on B4 alone.
const OBJECTS_ON_B4: [(&str, &str); 4] = [
    (
        "validationRule",
        r#"{"id":"v","areas":["B2:B10"],"condition":{"formula":"=$A2>1"},"alert":{"style":"stop"}}"#,
    ),
    (
        "conditionalFormat",
        r#"{"id":"c","areas":["B2:B10"],"priority":1,"condition":{"formula":"=$A2>1"},"style":{}}"#,
    ),
    ("note", r#"{"id":"o","cell":"B4","text":"Old"}"#),
    (
        "link",
        r#"{"id":"l","areas":["B4"],"target":{"web":"https://example.com/"}}"#,
    ),
];

fn clear_parts(target: &str, parts: &str) -> String {
    format!(r#"[{{"action":"clearCells","target":"{target}","parts":[{parts}]}}]"#)
}

/// Recorded in Excel 16.0 build 20625. What each object is on afterwards, `""` when it is gone.
#[test]
fn clearing_takes_from_objects_what_excel_takes() {
    const WHOLE: &str = r#""areas":["B2:B10"]"#;
    const WITHOUT_B4: &str = r#""areas":["B2:B3","B5:B10"]"#;
    const NOTE_THERE: &str = r#""cell":"B4""#;
    const LINK_THERE: &str = r#""areas":["B4"]"#;

    let all = r#""content","styles","notes","links","validationRules""#;
    for (edits, expected) in [
        (clear("Data!B4"), [WHOLE, WHOLE, NOTE_THERE, ""]),
        (
            clear_parts("Data!B4", r#""styles""#),
            [WHOLE, WITHOUT_B4, NOTE_THERE, LINK_THERE],
        ),
        (
            clear_parts("Data!B4", r#""notes""#),
            [WHOLE, WHOLE, "", LINK_THERE],
        ),
        (
            clear_parts("Data!B4", r#""links""#),
            [WHOLE, WHOLE, NOTE_THERE, ""],
        ),
        (
            clear_parts("Data!B4", all),
            [WITHOUT_B4, WITHOUT_B4, "", ""],
        ),
        (merge("Data!B3:B4"), [WITHOUT_B4, WITHOUT_B4, "", ""]),
    ] {
        let mut store = store();
        put(&mut store, &OBJECTS_ON_B4);

        let (result, _) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{edits}");
        for ((object_type, _), place) in OBJECTS_ON_B4.iter().zip(expected) {
            let left = store.sheet_objects(0, object_type).unwrap();
            assert!(left.contains(place), "{edits}: {left}");
            assert_eq!(left == "[]", place.is_empty(), "{edits}: {left}");
        }

        let (again, _) = apply(&mut store, &edits);
        assert_eq!(again.status, EditStatus::Unchanged, "{edits}");
    }
}

/// Recorded in Excel 16.0 build 20625. The formula is written for the first cell that is left.
#[test]
fn a_second_validation_rule_takes_its_cells_from_the_first() {
    for (areas, left, formula) in [
        (r#"["B4:B5"]"#, r#"["B2:B3","B6:B10"]"#, "=$A2>1"),
        (r#"["B2:B5"]"#, r#"["B6:B10"]"#, "=$A6>1"),
    ] {
        let mut store = store();
        put(&mut store, &OBJECTS_ON_B4);
        let second = format!(
            r#"{{"areas":{areas},"condition":{{"formula":"=TRUE"}},"alert":{{"style":"stop"}}}}"#
        );

        let (result, _) = apply(&mut store, &add_object("validationRule", &second));

        assert_eq!(codes(&result), []);
        let rules = store.sheet_objects(0, "validationRule").unwrap();
        let first = format!(r#"{{"id":"v","areas":{left},"condition":{{"formula":"{formula}"}}"#);
        assert!(rules.contains(&first), "{rules}");
        assert_eq!(rules.matches("areas").count(), 2, "{rules}");

        let formats = store.sheet_objects(0, "conditionalFormat").unwrap();
        assert!(formats.contains(r#""areas":["B2:B10"]"#), "{formats}");
    }
}

/// B9 stays as it is, so its lock has nothing to say.
#[test]
fn a_locked_cell_of_the_first_rule_doesnt_stop_a_second_one_beside_it() {
    let mut store = store();
    put(&mut store, &OBJECTS_ON_B4);
    put(
        &mut store,
        &[(
            "protectedRange",
            r#"{"id":"r","areas":["B9"],"permission":"finance"}"#,
        )],
    );
    let rule = |areas: &str| {
        let object = format!(
            r#"{{"areas":["{areas}"],"condition":{{"formula":"=TRUE"}},"alert":{{"style":"stop"}}}}"#
        );
        add_object("validationRule", &object)
    };

    let (beside, _) = apply(&mut store, &rule("B4:B5"));
    assert_eq!(codes(&beside), []);
    let (onto, _) = apply(&mut store, &rule("B8:B9"));
    assert_eq!(onto.status, EditStatus::Refused);
}

/// `session-protected-things`, `session-undo-of-objects` for notes and
/// `session-remove-by-hand`: whether Excel makes the edit on a locked cell and on an open one.
#[expect(clippy::too_many_lines, reason = "one table of recorded edits")]
#[test]
fn a_protected_sheet_allows_the_edits_of_objects_that_excel_allows() {
    const CELL_FORMATS: &str = "allowsFormattingCells";
    const LINKS: &str = "allowsInsertingLinks";
    const OBJECTS: &str = "allowsEditingObjects";
    let on_both = |object_type: &str, objects: [&str; 2]| {
        objects.map(|object| add_object(object_type, object))
    };
    let removed = |object_type: &str| ["locked", "open"].map(|id| remove_object(object_type, id));

    let link = [
        r#"{"areas":["D8"],"target":{"web":"https://example.com/"}}"#,
        r#"{"areas":["B4"],"target":{"web":"https://example.com/"}}"#,
    ];
    let rule = [
        r#"{"areas":["D8"],"condition":{"formula":"=D8>1"},"alert":{"style":"stop"}}"#,
        r#"{"areas":["B4"],"condition":{"formula":"=B4>1"},"alert":{"style":"stop"}}"#,
    ];
    let format = [
        r#"{"areas":["D8"],"priority":1,"condition":{"formula":"=D8>1"},"style":{}}"#,
        r#"{"areas":["B4"],"priority":1,"condition":{"formula":"=B4>1"},"style":{}}"#,
    ];
    let note = [
        r#"{"cell":"D8","text":"New"}"#,
        r#"{"cell":"B4","text":"New"}"#,
    ];
    let table = [
        r#"{"name":"One","area":"D7:D8","columns":[{"id":"a","name":"H"}]}"#,
        r#"{"name":"Two","area":"B4:B5","columns":[{"id":"a","name":"H"}]}"#,
    ];
    let name = [
        r#"{"name":"Rate","target":{"formula":"=D8"}}"#,
        r#"{"name":"Tax","target":{"formula":"=B4"}}"#,
    ];
    let renamed = |object_type: &str| {
        ["locked", "open"].map(|id| {
            let other = format!(r#"{{"name":"Other_{id}"}}"#);
            change_object(object_type, id, &other)
        })
    };

    // The objects that are there already, the edits, what the sheet allows, who can do it.
    for (held, edits, allowed, expected) in [
        (
            None,
            ["Data!D7:D8", "Data!B4:B5"].map(merge),
            "",
            [false; 2],
        ),
        (
            None,
            ["Data!D7:D8", "Data!B4:B5"].map(merge),
            CELL_FORMATS,
            [false; 2],
        ),
        // It asks as clearing formats does, not as merging.
        (
            Some(("merge", [r#"{"area":"D7:D8"}"#, r#"{"area":"B4:B5"}"#])),
            ["Data!D7:D8", "Data!B4:B5"].map(|cells| clear_parts(cells, r#""styles""#)),
            CELL_FORMATS,
            [false, true],
        ),
        (None, on_both("link", link), "", [false; 2]),
        (None, on_both("link", link), LINKS, [false, true]),
        (Some(("link", link)), removed("link"), "", [false; 2]),
        (Some(("link", link)), removed("link"), LINKS, [false, true]),
        // The Delete key: the link goes with the content.
        (
            Some(("link", link)),
            ["Data!D8", "Data!B4"].map(clear_all_content),
            "",
            [false, true],
        ),
        (
            None,
            on_both("validationRule", rule),
            CELL_FORMATS,
            [false; 2],
        ),
        (
            Some(("validationRule", rule)),
            removed("validationRule"),
            CELL_FORMATS,
            [false; 2],
        ),
        (None, on_both("conditionalFormat", format), "", [false; 2]),
        (
            None,
            on_both("conditionalFormat", format),
            CELL_FORMATS,
            [true; 2],
        ),
        (
            Some(("conditionalFormat", format)),
            removed("conditionalFormat"),
            "",
            [false; 2],
        ),
        (
            Some(("conditionalFormat", format)),
            removed("conditionalFormat"),
            CELL_FORMATS,
            [true; 2],
        ),
        (None, on_both("note", note), CELL_FORMATS, [false; 2]),
        (None, on_both("note", note), OBJECTS, [true; 2]),
        (
            Some(("note", note)),
            ["locked", "open"].map(|id| change_object("note", id, r#"{"text":"Other"}"#)),
            CELL_FORMATS,
            [false; 2],
        ),
        (
            Some(("note", note)),
            ["locked", "open"].map(|id| change_object("note", id, r#"{"text":"Other"}"#)),
            OBJECTS,
            [true; 2],
        ),
        (Some(("note", note)), removed("note"), "", [false; 2]),
        (Some(("note", note)), removed("note"), OBJECTS, [true; 2]),
        (Some(("table", table)), renamed("table"), "", [false; 2]),
        (
            Some(("table", table)),
            renamed("table"),
            OBJECTS,
            [false; 2],
        ),
        (None, on_both("name", name), "", [true; 2]),
        (Some(("name", name)), renamed("name"), "", [true; 2]),
        (Some(("name", name)), removed("name"), "", [true; 2]),
    ] {
        let mut store = store();
        let open_cells = r#"[{"action":"setCellStyle","target":"Data!B4:B5","style":{"protection":{"locked":false}}}]"#;
        apply(&mut store, open_cells);
        if let Some((object_type, objects)) = held {
            for (id, object) in ["locked", "open"].into_iter().zip(objects) {
                let with_id = object.replacen('{', &format!(r#"{{"id":"{id}","#), 1);
                put(&mut store, &[(object_type, &with_id)]);
            }
        }
        protect(&mut store, allowed);

        let made = edits
            .each_ref()
            .map(|edit| check(&mut store, edit).status == EditStatus::Changed);

        assert_eq!(made, expected, "{edits:?} with {allowed:?}");
    }
}

fn clear_all_content(target: &str) -> String {
    format!(r#"[{{"action":"clearCells","target":"{target}"}}]"#)
}

/// `allowed` is a field of the protection, or nothing.
fn protect(store: &mut CellStore, allowed: &str) {
    let fields = if allowed.is_empty() {
        "{}".to_owned()
    } else {
        format!(r#"{{"{allowed}":true}}"#)
    };
    let protection = SettingsChange::Protection(Some(from_json(&fields).unwrap()));
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), protection)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
}
