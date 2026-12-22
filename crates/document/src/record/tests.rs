use super::{from_json, to_json, RecordError};
use crate::link::Link;
use crate::merge::Merge;
use crate::note::Note;
use crate::protected_range::ProtectedRange;

const NOTE: &str =
    r#"{"id":"n1","cell":{"rowIndex":2,"columnIndex":1},"text":"Zoë \"x\"\n\u0001"}"#;
const FIRST: &str = r#"{"rowIndex":0,"columnIndex":0}"#;
const LAST: &str = r#"{"rowIndex":1,"columnIndex":2}"#;

fn note_error(json: &str) -> Option<RecordError> {
    from_json::<Note>(json).err()
}

#[test]
fn each_kind_is_written_as_it_was_read() {
    assert_eq!(to_json(&from_json::<Note>(NOTE).unwrap()), NOTE);

    let area = format!(r#"{{"first":{FIRST},"last":{LAST}}}"#);
    for target in [
        r#"{"web":"https://example.com"}"#.to_owned(),
        format!(r#"{{"cells":{{"sheetId":"s1","first":{FIRST},"last":{LAST}}}}}"#),
        r#"{"name":"Total"}"#.to_owned(),
        r#"{"broken":true}"#.to_owned(),
    ] {
        let link = format!(r#"{{"id":"l1","areas":[{area}],"target":{target},"label":"Go"}}"#);
        assert_eq!(to_json(&from_json::<Link>(&link).unwrap()), link);
    }

    let below = format!(r#"{{"first":{LAST},"last":{LAST}}}"#).replace('1', "5");
    let range = format!(r#"{{"id":"p1","areas":[{area},{below}],"permission":"admin"}}"#);
    let read: ProtectedRange = from_json(&range).unwrap();
    assert_eq!(to_json(&read), range);

    let merge = format!(r#"{{"id":"m1","area":{area}}}"#);
    assert_eq!(to_json(&from_json::<Merge>(&merge).unwrap()), merge);
}

#[test]
fn members_may_come_in_any_order_and_left_out_ones_have_their_usual_value() {
    let note = r#" { "text" : "a", "shown": true, "cell": {"columnIndex": 1, "rowIndex": 2}, "id": "n1" } "#;
    assert!(from_json::<Note>(note).unwrap().is_shown);

    let with_null = r#"{"text":"a","shown":null,"cell":{"columnIndex":1,"rowIndex":2},"id":"n1"}"#;
    assert!(!from_json::<Note>(with_null).unwrap().is_shown);
}

#[test]
fn a_refusal_names_the_field() {
    let with = |old: &str, new: &str| note_error(&NOTE.replace(old, new));

    assert_eq!(note_error("{\"id\":"), Some(RecordError::NotJson));
    assert_eq!(note_error("[]"), Some(RecordError::InvalidField("")));
    assert_eq!(
        with("\"id\":\"n1\",", ""),
        Some(RecordError::MissingField("id"))
    );

    assert_eq!(
        with("\"id\"", "\"text\""),
        Some(RecordError::InvalidField("text"))
    );

    assert_eq!(
        with("\"id\"", "\"shwon\":true,\"id\""),
        Some(RecordError::UnknownField("shwon".to_owned()))
    );

    for row in ["-2", "\"2\"", "1048576"] {
        let expected = Some(RecordError::InvalidField("rowIndex"));
        assert_eq!(with("2", row), expected, "{row}");
    }

    assert_eq!(with("n1", " "), Some(RecordError::InvalidField("id")));
}

#[test]
fn a_value_no_item_can_have_is_refused() {
    let area = format!(r#"{{"first":{FIRST},"last":{LAST}}}"#);
    let link = |target: &str| {
        let json = format!(r#"{{"id":"l1","areas":[{area}],"target":{target}}}"#);
        from_json::<Link>(&json).err()
    };

    for target in [
        r#"{"web":"javascript:alert(1)"}"#,
        r#"{"web":"https://example.com","broken":true}"#,
        r#"{"name":""}"#,
        "{}",
    ] {
        let expected = Some(RecordError::InvalidField("target"));
        assert_eq!(link(target), expected, "{target}");
    }

    let single_cell = format!(r#"{{"id":"m1","area":{{"first":{LAST},"last":{LAST}}}}}"#);
    assert_eq!(
        from_json::<Merge>(&single_cell),
        Err(RecordError::InvalidField("area"))
    );

    for areas in [
        "[]".to_owned(),
        "[7]".to_owned(),
        format!("[{area},{area}]"),
    ] {
        let range = format!(r#"{{"id":"p1","areas":{areas}}}"#);
        assert_eq!(
            from_json::<ProtectedRange>(&range),
            Err(RecordError::InvalidField("areas")),
            "{areas}"
        );
    }
}
