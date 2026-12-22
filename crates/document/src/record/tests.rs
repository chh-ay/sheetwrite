use super::{from_json, to_json, RecordError};
use crate::link::Link;
use crate::merge::Merge;
use crate::note::Note;
use crate::protection::Protection;

const NOTE: &str = r#"{"id":"n1","at":{"row":2,"col":1},"text":"Zoë \"x\"\n\u0001"}"#;

fn note_error(json: &str) -> Option<RecordError> {
    from_json::<Note>(json).err()
}

#[test]
fn each_kind_is_written_as_it_was_read() {
    assert_eq!(to_json(&from_json::<Note>(NOTE).unwrap()), NOTE);

    let area = r#"{"first":{"row":0,"col":0},"last":{"row":1,"col":2}}"#;
    for target in [
        r#"{"web":"https://example.com"}"#.to_owned(),
        format!(r#"{{"cells":{{"sheet":"s1","area":{area}}}}}"#),
        r#"{"name":"Total"}"#.to_owned(),
        r#"{"broken":true}"#.to_owned(),
    ] {
        let link = format!(r#"{{"id":"l1","at":{area},"target":{target},"label":"Go"}}"#);
        assert_eq!(to_json(&from_json::<Link>(&link).unwrap()), link);
    }

    let protection = format!(r#"{{"id":"p1","at":[{area},{area}],"permission":"admin"}}"#);
    let read: Protection = from_json(&protection).unwrap();
    assert_eq!(to_json(&read), protection);

    let merge = format!(r#"{{"id":"m1","at":{area}}}"#);
    assert_eq!(to_json(&from_json::<Merge>(&merge).unwrap()), merge);
}

#[test]
fn members_may_come_in_any_order_and_left_out_ones_have_their_usual_value() {
    let note = r#" { "text" : "a", "shown": true, "at": {"col": 1, "row": 2}, "id": "n1" } "#;
    assert!(from_json::<Note>(note).unwrap().is_shown);

    let with_null = r#"{"text":"a","shown":null,"at":{"col":1,"row":2},"id":"n1"}"#;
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
    assert_eq!(with("2", "-2"), Some(RecordError::InvalidField("row")));
    assert_eq!(with("2", "\"2\""), Some(RecordError::InvalidField("row")));
    assert_eq!(
        with("2", "4294967295"),
        Some(RecordError::InvalidField("row"))
    );
    assert_eq!(with("n1", " "), Some(RecordError::InvalidField("id")));
}

#[test]
fn a_value_no_item_can_have_is_refused() {
    let area = r#"{"first":{"row":0,"col":0},"last":{"row":1,"col":2}}"#;
    let link = |target: &str| {
        let json = format!(r#"{{"id":"l1","at":{area},"target":{target}}}"#);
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

    let single_cell = r#"{"id":"m1","at":{"first":{"row":3,"col":3},"last":{"row":3,"col":3}}}"#;
    assert_eq!(
        from_json::<Merge>(single_cell),
        Err(RecordError::InvalidField("at"))
    );
    assert_eq!(
        from_json::<Protection>(r#"{"id":"p1","at":[]}"#),
        Err(RecordError::InvalidField("at"))
    );
    assert_eq!(
        from_json::<Protection>(r#"{"id":"p1","at":[7]}"#),
        Err(RecordError::InvalidField("at"))
    );
}
