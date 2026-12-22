use super::change::ObjectChanges;
use crate::record::{from_json, to_json, RecordError};

const AREA: &str =
    r#""areas":[{"first":{"rowIndex":1,"columnIndex":0},"last":{"rowIndex":8,"columnIndex":0}}]"#;

fn change(object_type: &str, fields: &str) -> String {
    format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{{"id":"x",{fields}}}}}]"#)
}

#[test]
fn rules_tables_and_names_are_read_as_they_are_written() {
    let conditions = [
        r##"{"formula":"=$B2>1"}"##,
        r##"{"cellValue":{"between":{"min":1,"max":"=$B$1"}}}"##,
        r##"{"text":{"test":"beginsWith","text":"N","matchCase":true}}"##,
        r##"{"is":"duplicate"}"##,
        r##"{"date":"last7Days"}"##,
        r##"{"top":{"count":10,"percent":true,"least":true}}"##,
        r##"{"average":{"below":true,"deviations":2}}"##,
        r##"{"average":{}}"##,
        r##"{"colorScale":[{"at":{"end":"min"},"color":{"rgb":"#f8696b"}},{"at":{"percentile":50},"color":{"theme":"accent1"}}]}"##,
        r##"{"dataBar":{"min":{"end":"autoMin"},"max":{"formula":"=$B$1"},"color":{"rgb":"#638ec6"},"axis":"middle","lengths":{"min":10,"max":90}}}"##,
        r##"{"iconSet":{"set":"3Arrows","bands":[{"from":{"percent":0}},{"from":{"percent":33},"icon":{"empty":true}},{"from":{"number":"=$B$1"},"excludeEqual":true,"icon":{"set":"5Boxes","position":4}}],"reverse":true}}"##,
    ];
    let mut texts: Vec<_> = conditions
        .iter()
        .map(|condition| {
            let fields = format!(r#"{AREA},"priority":3,"condition":{condition},"stop":true"#);
            change("conditionalFormat", &fields)
        })
        .collect();

    let validations = [
        r#""condition":{"list":{"items":{"values":["a",1,true]},"hideArrow":true}},"alert":{"style":"stop"}"#,
        r#""condition":{"list":{"items":{"source":"=Regions"},"allowOthers":true}},"alert":{"style":"warning","off":true}"#,
        r#""condition":{"wholeNumber":{"compare":{"notBetween":{"min":1,"max":"=B2"}}}},"refuseBlank":true,"alert":{"style":"information","title":"No","message":"1 to 9"}"#,
        r#""condition":{"date":{}},"alert":{"style":"stop"}"#,
        r#""condition":{"checkbox":{}},"alert":{"style":"stop"}"#,
        r#""condition":{"checkbox":{"checked":"yes","unchecked":"no"}},"alert":{"style":"stop"}"#,
        r#""alert":{"style":"stop"},"prompt":{"title":"Unit","message":"In kg"}"#,
    ];
    texts.extend(
        validations
            .iter()
            .map(|fields| change("validationRule", &format!("{AREA},{fields}"))),
    );

    texts.push(change(
        "table",
        r#""name":"Sales","area":{"first":{"rowIndex":0,"columnIndex":0},"last":{"rowIndex":5,"columnIndex":1}},"totals":true,"columns":[{"id":"a","name":"Two\nlines","total":{"label":"Total"}},{"id":"b","name":"b","total":{"function":"sum"}}],"style":{"name":"TableStyleMedium2","rowStripes":true}"#,
    ));
    texts.push(change(
        "name",
        r#""name":"Rate","target":{"formula":"=1.2"}"#,
    ));
    texts.push(change(
        "name",
        r#""name":"Net","target":{"cells":{"sheetId":"s1","first":{"rowIndex":0,"columnIndex":0},"last":{"rowIndex":5,"columnIndex":1}}}"#,
    ));

    for text in texts {
        let read: ObjectChanges =
            from_json(&text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
        assert_eq!(to_json(&read), text);
    }
}

#[test]
fn a_rule_or_a_table_that_cannot_be_is_refused_with_its_field() {
    let format = |condition: &str| {
        change(
            "conditionalFormat",
            &format!(r#"{AREA},"priority":1,"condition":{condition}"#),
        )
    };
    let columns = |names: [&str; 2]| {
        let [one, other] = names;
        change(
            "table",
            &format!(
                r#""name":"T","area":{{"first":{{"rowIndex":0,"columnIndex":0}},"last":{{"rowIndex":5,"columnIndex":1}}}},"columns":[{{"id":"a","name":"{one}"}},{{"id":"b","name":"{other}"}}]"#
            ),
        )
    };

    let cases = [
        (
            format(r#"{"formula":"$B2>1"}"#),
            "[0].put.condition.formula",
        ),
        (
            format(r#"{"top":{"count":200,"percent":true}}"#),
            "[0].put.condition.top",
        ),
        (
            format(r#"{"iconSet":{"set":"4Arrows","bands":[{"from":{"percent":0}}]}}"#),
            "[0].put.condition.iconSet",
        ),
        (
            format(r#"{"is":"blank","date":"today"}"#),
            "[0].put.condition",
        ),
        (columns(["Net", "net"]), "[0].put.columns"),
        (columns(["Net", ""]), "[0].put.columns[1].name"),
        (
            change("name", r#""name":"A1","target":{"formula":"=1"}"#),
            "[0].put.name",
        ),
    ];
    for (text, field) in cases {
        let refused = from_json::<ObjectChanges>(&text);
        assert_eq!(
            refused,
            Err(RecordError::InvalidField(field.to_owned())),
            "{text}"
        );
    }
}
