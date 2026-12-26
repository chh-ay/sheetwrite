use sheetwrite_base::place::Col;

use super::{from_json, to_json, write_list, Input, Record, RecordError};
use crate::cells::link::Link;
use crate::cells::merge::Merge;
use crate::cells::note::Note;
use crate::sheet::protected_range::ProtectedRange;

const NOTE: &str = r#"{"id":"n1","cell":"B3","text":"Zoë \"x\"\n\u0001"}"#;

fn note_error(json: &str) -> Option<RecordError> {
    from_json::<Note>(json).err()
}

fn invalid(field: &str) -> Option<RecordError> {
    Some(RecordError::InvalidField(field.to_owned()))
}

/// Of a note.
fn unknown(field: &str) -> RecordError {
    RecordError::UnknownField {
        field: field.to_owned(),
        known: vec!["id", "cell", "text", "shown"],
    }
}

#[test]
fn each_kind_is_written_as_it_was_read() {
    assert_eq!(to_json(&from_json::<Note>(NOTE).unwrap()), NOTE);

    for target in [
        r#"{"web":"https://example.com"}"#,
        r#"{"cells":{"sheetId":"s1","area":"A1:C2"}}"#,
        r#"{"name":"Total"}"#,
        r#"{"broken":true}"#,
    ] {
        let link = format!(r#"{{"id":"l1","areas":["A1:C2"],"target":{target},"label":"Go"}}"#);
        assert_eq!(to_json(&from_json::<Link>(&link).unwrap()), link);
    }

    for areas in [r#""A1:C2","C6","E:G""#, r#""A1:C2","8:9""#] {
        let range = format!(r#"{{"id":"p1","areas":[{areas}],"permission":"admin"}}"#);
        let read: ProtectedRange = from_json(&range).unwrap();
        assert_eq!(to_json(&read), range);
    }

    let merge = r#"{"id":"m1","area":"A1:C2"}"#;
    assert_eq!(to_json(&from_json::<Merge>(merge).unwrap()), merge);
}

#[test]
fn members_may_come_in_any_order_and_left_out_ones_have_their_usual_value() {
    let note = r#" { "text" : "a", "shown": true, "cell": "B3", "id": "n1" } "#;
    assert!(from_json::<Note>(note).unwrap().is_shown);

    let with_null = r#"{"text":"a","shown":null,"cell":"B3","id":"n1"}"#;
    assert!(!from_json::<Note>(with_null).unwrap().is_shown);
}

#[test]
fn a_refusal_names_the_field() {
    let with = |old: &str, new: &str| note_error(&NOTE.replace(old, new));

    assert_eq!(note_error("{\"id\":"), Some(RecordError::NotJson));
    assert_eq!(note_error("[]"), invalid(""));
    assert_eq!(
        with("\"id\":\"n1\",", ""),
        Some(RecordError::MissingField("id".to_owned()))
    );

    assert_eq!(with("\"id\"", "\"text\""), invalid("text"));

    assert_eq!(
        with("\"id\"", "\"visible\":true,\"id\""),
        Some(unknown("visible"))
    );

    for cell in [
        "3",
        "\"b3\"",
        "\"$B$3\"",
        "\"B03\"",
        "\"B3:B3\"",
        "\"B3:C4\"",
        "\"B\"",
        "\"B0\"",
        "\"XFE3\"",
        "\"Data!B3\"",
    ] {
        assert_eq!(with("\"B3\"", cell), invalid("cell"), "{cell}");
    }

    assert_eq!(with("n1", ""), invalid("id"));

    let long_name = format!("\"{}\":1,\"id\"", "é".repeat(100_000));
    assert_eq!(with("\"id\"", &long_name), Some(unknown(&"é".repeat(64))));
}

#[test]
fn a_refusal_in_a_list_says_which_entry() {
    let range = |areas: &str| format!(r#"{{"id":"p1","areas":[{areas}]}}"#);

    for area in [
        "\"C2:A1\"",
        "\"A1:A1048576\"",
        "\"A:XFD\"",
        "\"A:1\"",
        "\"\"",
    ] {
        assert_eq!(
            from_json::<ProtectedRange>(&range(&format!("\"E1\",{area}"))).err(),
            invalid("areas[1]"),
            "{area}"
        );
    }

    let too_many = vec!["\"A1:C2\""; 1_025].join(",");
    assert_eq!(
        from_json::<ProtectedRange>(&range(&too_many)).err(),
        Some(RecordError::TooManyEntries {
            field: "areas".to_owned(),
            count_max: 1_024
        })
    );
}

#[test]
fn a_value_no_item_can_have_is_refused() {
    let link = |target: &str| {
        let json = format!(r#"{{"id":"l1","areas":["A1:C2"],"target":{target}}}"#);
        from_json::<Link>(&json).err()
    };

    for target in [
        r#"{"web":"javascript:alert(1)"}"#,
        r#"{"web":"https://example.com","broken":true}"#,
        "{}",
    ] {
        assert_eq!(link(target), invalid("target"), "{target}");
    }

    assert_eq!(link(r#"{"name":""}"#), invalid("target.name"));

    let single_cell = r#"{"id":"m1","area":"C2"}"#;
    assert_eq!(from_json::<Merge>(single_cell).err(), invalid("area"));

    for (areas, field) in [
        ("[]", "areas"),
        ("[7]", "areas[0]"),
        (r#"["A1:C2","A1:C2"]"#, "areas"),
    ] {
        let range = format!(r#"{{"id":"p1","areas":{areas}}}"#);
        assert_eq!(
            from_json::<ProtectedRange>(&range).err(),
            invalid(field),
            "{areas}"
        );
    }
}

#[test]
fn a_whole_number_may_be_written_in_any_way_json_allows() {
    for json in ["2", "2.0", "2e0", "0.2e1"] {
        assert_eq!(from_json::<u32>(json), Ok(2), "{json}");
        assert_eq!(from_json::<u8>(json), Ok(2), "{json}");
    }

    for json in ["2.5", "-1", "4294967296", "1e999"] {
        assert_eq!(from_json::<u32>(json).err(), invalid(""), "{json}");
    }
}

struct Entries<T>(Vec<T>);

impl<T: Record> Record for Entries<T> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self(input.list(4))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}

#[test]
fn a_list_is_read_to_its_end_or_refused() {
    let entries = from_json::<Entries<Option<u32>>>("[null, 1, null, null]").unwrap();
    assert_eq!(entries.0, [None, Some(1), None, None]);
    assert_eq!(to_json(&entries), "[null,1,null,null]");

    let flags = from_json::<Entries<bool>>("[null, true]").unwrap();
    assert_eq!(flags.0, [false, true]);

    for json in ["[1, true, 2]", "[1, null, 2]", "[1, [2], 3]"] {
        let refusal = from_json::<Entries<u32>>(json).err();
        assert_eq!(refusal, invalid("[1]"), "{json}");
    }
}

#[test]
fn a_column_has_one_spelling() {
    for (text, index) in [(r#""A""#, 0), (r#""AA""#, 26), (r#""XFD""#, 16_383)] {
        let column: Col = from_json(text).unwrap();
        assert_eq!((column.index(), to_json(&column)), (index, text.to_owned()));
    }

    for text in [
        r#""""#, r#""a""#, r#""B1""#, r#""XFE""#, r#""$B""#, r#""B:B""#, "1",
    ] {
        assert!(from_json::<Col>(text).is_err(), "{text}");
    }
}
