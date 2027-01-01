use super::{DefinedName, NameTarget, NameText};
use crate::document::recorded_edits::{edit, empty_document, objects};
use crate::document::DocumentChanges;
use crate::formula::Formula;
use crate::ids::{ObjectId, SheetId};
use crate::moved_cells::OwnFormulas;
use crate::object::change::ObjectChanges;
use crate::object::DocumentObject;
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
        "តម្លៃ",
        "मूल्य",
        "ខ្មែរ",
        "ក១២",
        "ที่",
        "سِعْر",
        "gia\u{301}",
        "क\u{94D}\u{200D}ष",
        "😀",
        "a€b",
        "\u{E35}a",
        "→",
        "½",
        &longest,
    ];
    for name in taken {
        assert!(NameText::new(name).is_some(), "{name}");
    }

    let too_long = "n".repeat(256);
    let refused = [
        "A1",
        "XFD1",
        "R1C1",
        "R",
        "c",
        "RC",
        "R2",
        "TRUE",
        "true",
        "a b",
        "1a",
        ".a",
        "\\a",
        "?a",
        "a'b",
        "a-b",
        "a!b",
        "_xlnm.x",
        "",
        "€",
        "\u{301}a",
        "\u{200D}a",
        "១a",
        &too_long,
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
        document.change_as_this_person(name(target).into()).unwrap();
        edit(&mut document, words).unwrap();

        let mut expected_document = empty_document();
        expected_document
            .change_as_this_person(name(expected.unwrap_or(target)).into())
            .unwrap();
        assert_eq!(
            objects(&document),
            objects(&expected_document),
            "{words} of {target}"
        );
    }
}

/// The code that reads formulas is loaded when it is first needed, and cells of a name can go
/// before that.
#[test]
fn a_broken_name_moves_without_reading_its_formula() {
    let broken = DefinedName {
        id: ObjectId::new("n").unwrap(),
        name: NameText::new("Net").unwrap(),
        target: NameTarget::broken().unwrap(),
        comment: None,
        is_hidden: false,
    };

    let moved = broken.with_formulas(None, &mut |_| panic!("nothing is read"));

    assert_eq!(moved, None);
}

/// Each step is one change of `id=name`, or of `id` alone to remove it.
#[test]
fn a_name_is_free_once_nothing_in_its_scope_has_it() {
    let cases = [
        ("a=Rate; b=rate", false),
        ("a=Rate; a=RATE; b=Rate", false),
        ("a=Rate; a=Net; b=Rate", true),
        ("a=Rate; a; b=Rate", true),
        ("a=Rate b=Net; a=Net b=Rate", true),
        ("a=Rate b=Net; a=Net", false),
        ("a=Rate b=Net c=Tax; b=Tax c=Net; a=Tax", false),
        ("a=Rate b=Net c=Tax; b=Tax c=Net; a=Gross b=Rate", true),
    ];

    for (steps, is_taken) in cases {
        let mut document = empty_document();
        let outcomes: Vec<_> = steps
            .split("; ")
            .map(|step| document.change_as_this_person(names(step).into()).is_ok())
            .collect();

        let (last, before) = outcomes.split_last().unwrap();
        assert!(before.iter().all(|is_made| *is_made), "{steps}");
        assert_eq!(*last, is_taken, "{steps}");
    }
}

fn names(step: &str) -> ObjectChanges {
    let changes: Vec<_> = step
        .split(' ')
        .map(|change| match change.split_once('=') {
            Some((id, name)) => format!(
                r#"{{"type":"name","put":{{"id":"{id}","name":"{name}","target":{{"formula":"=1"}}}}}}"#
            ),
            None => format!(r#"{{"type":"name","remove":"{change}"}}"#),
        })
        .collect();

    from_json(&format!("[{}]", changes.join(","))).unwrap()
}

/// Excel keeps the name and shows `#REF!`.
#[test]
fn a_name_outlives_the_sheet_it_points_to() {
    let name = r#"[{"type":"name","put":{"id":"n","name":"Net","target":{"cells":{"sheetId":"Other","area":"B2:B6"}}}}]"#;
    let mut document = empty_document();
    document
        .change_as_this_person(from_json::<ObjectChanges>(name).unwrap().into())
        .unwrap();
    let before = document.clone();

    let undo = document
        .change_as_this_person(DocumentChanges {
            tabs: vec![TabChange::Remove {
                sheet_id: SheetId::new("Other").unwrap(),
            }],
            ..DocumentChanges::default()
        })
        .unwrap();
    let left = objects(&document);
    assert_eq!(left.len(), 1);
    assert!(matches!(
        &left[0].1,
        DocumentObject::DefinedName(defined)
            if defined.target == NameTarget::Formula(Formula::new("=#REF!").unwrap())
    ));

    document.change_as_this_person(undo).unwrap();
    assert_eq!(document, before);
}
