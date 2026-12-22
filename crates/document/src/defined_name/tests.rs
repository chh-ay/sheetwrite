use super::{NameTarget, NameText};
use crate::document::recorded_edits::{edit, empty_document, objects};
use crate::document::DocumentChanges;
use crate::formula::Formula;
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::on_demand_object::OnDemandObject;
use crate::record::from_json;
use crate::tabs::TabChange;

/// Recorded in Excel 16.0 (build 20625).
#[test]
fn a_name_is_what_excel_takes() {
    let longest = "n".repeat(255);
    let taken = [
        "Rate",
        "rate",
        "XFE1",
        "a.b",
        "_a",
        "\\",
        "a\\b",
        "a?b",
        "a?",
        "SUM",
        "Print_Area",
        "é",
        "日",
        &longest,
    ];
    for name in taken {
        assert!(NameText::new(name).is_some(), "{name}");
    }

    let too_long = "n".repeat(256);
    let refused = [
        "A1", "XFD1", "R1C1", "R", "c", "RC", "R2", "TRUE", "true", "a b", "1a", ".a", "\\a", "?a",
        "a'b", "a-b", "a!b", "_xlnm.x", "", &too_long,
    ];
    for name in refused {
        assert_eq!(NameText::new(name), None, "{name}");
    }
}

/// Recorded in Excel: a name follows its cells, and is broken when they go. Its
/// formula is written for A1, also when rows above the cells that use it go.
#[test]
fn a_name_follows_its_cells() {
    let cells = r#"{"cells":{"sheetId":"s1","area":"B2:B6"}}"#;
    let cases = [
        (
            cells,
            "insert rows 3:4",
            Some(r#"{"cells":{"sheetId":"s1","area":"B2:B8"}}"#),
        ),
        (
            cells,
            "cut B2:B6 to Other!D1",
            Some(r#"{"cells":{"sheetId":"Other","area":"D1:D5"}}"#),
        ),
        (cells, "delete rows 1:9", Some(r##"{"formula":"=#REF!"}"##)),
        (cells, "Other: delete rows 1:9", None),
        (
            r#"{"formula":"=SUM(s1!$B$2:$B$6)*2"}"#,
            "delete rows 3:3",
            Some(r#"{"formula":"=SUM(s1!$B$2:$B$5)*2"}"#),
        ),
        (
            r#"{"formula":"=SUM(s1!$B$2:$B$6)*2"}"#,
            "delete rows 1:9",
            Some(r##"{"formula":"=SUM(#REF!)*2"}"##),
        ),
        (r#"{"formula":"=LAMBDA(x,x*1.2)"}"#, "delete rows 1:9", None),
    ];

    for (target, words, expected) in cases {
        let name = |target: &str| {
            let json =
                format!(r#"[{{"type":"name","put":{{"id":"n","name":"Net","target":{target}}}}}]"#);
            from_json::<ObjectChanges>(&json).unwrap()
        };
        let mut document = empty_document();
        document.change(name(target).into()).unwrap();
        edit(&mut document, words).unwrap();

        let mut expected_document = empty_document();
        expected_document
            .change(name(expected.unwrap_or(target)).into())
            .unwrap();
        assert_eq!(
            objects(&document),
            objects(&expected_document),
            "{words} of {target}"
        );
    }
}

/// Excel keeps the name and shows `#REF!`.
#[test]
fn a_name_outlives_the_sheet_it_points_to() {
    let name = r#"[{"type":"name","put":{"id":"n","name":"Net","target":{"cells":{"sheetId":"Other","area":"B2:B6"}}}}]"#;
    let mut document = empty_document();
    document
        .change(from_json::<ObjectChanges>(name).unwrap().into())
        .unwrap();
    let before = document.clone();

    let undo = document
        .change(DocumentChanges {
            tabs: vec![TabChange::Remove {
                sheet_id: SheetId::new("Other").unwrap(),
            }],
            ..DocumentChanges::default()
        })
        .unwrap();
    let left = objects(&document);
    assert_eq!(left.len(), 1);
    assert!(matches!(
        left[0].1.on_demand(),
        Some(OnDemandObject::DefinedName(defined))
            if defined.target == NameTarget::Formula(Formula::new("=#REF!").unwrap())
    ));

    document.change(undo).unwrap();
    assert_eq!(document, before);
}
