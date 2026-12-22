use super::{
    CalculatedColumn, DateTable, DaxFormula, Hierarchy, Measure, ModelName, Relationship,
    StoredTable,
};
use crate::record::{from_json, to_json, Record, RecordError};

const MEASURE: &str = r#"{"id":"m1","name":"Total","tableId":"t1","formula":"=SUM(Sales[Net])"}"#;
const HIERARCHY: &str = r#"{"id":"h1","name":"Place","tableId":"t1","levels":["a","b"]}"#;
const STORED_TABLE: &str = r##"{"id":"s1","name":"Orders","rowCount":2,"columns":[{"id":"Net ","name":"Net ","type":"currency","numberFormat":"#,##0.00"},{"id":"Day","name":"Day","type":"date"}],"excelTableId":"Orders_1"}"##;

fn assert_kept<T: Record>(json: &str) {
    let read: T = from_json(json).unwrap_or_else(|error| panic!("{error:?}: {json}"));
    assert_eq!(to_json(&read), json);
}

#[test]
fn each_kind_is_written_as_it_was_read() {
    let key = |name: &str| format!(r#"{{"tableId":"t1","columnId":"{name}"}}"#);
    let relationship = format!(
        r#"{{"id":"r1","foreignKey":{},"primaryKey":{}}}"#,
        key("a"),
        key("b")
    );

    assert_kept::<Relationship>(&relationship);
    assert_kept::<Relationship>(&relationship.replace("}}", r#"},"inactive":true}"#));
    assert_kept::<Measure>(MEASURE);
    assert_kept::<CalculatedColumn>(&MEASURE.replace("])\"", "])\",\"position\":3"));
    assert_kept::<DateTable>(&key("day"));
    assert_kept::<Hierarchy>(HIERARCHY);
    assert_kept::<StoredTable>(STORED_TABLE);
}

#[test]
fn a_formula_can_name_every_model_name() {
    for name in ["", " ", "a[b", "a]b", &"é".repeat(256)] {
        assert_eq!(ModelName::new(name), None, "{name}");
    }

    for name in [" Total ", "Größe", &"é".repeat(255)] {
        assert!(ModelName::new(name).is_some(), "{name}");
    }
}

#[test]
fn a_formula_starts_with_an_equals_sign_and_has_a_limit() {
    let longest = format!("={}", "1".repeat(8_191));

    assert!(DaxFormula::new(&longest).is_some());
    assert_eq!(DaxFormula::new(&(longest + "1")), None);
    assert_eq!(DaxFormula::new("SUM(Sales[Net])"), None);
}

#[test]
fn a_refusal_names_the_field() {
    let refused = |json: &str, field: &str| {
        let whole = from_json::<Hierarchy>(json).err();
        let expected = RecordError::InvalidField(field.to_owned());
        assert_eq!(whole, Some(expected), "{json}");
    };

    refused(&HIERARCHY.replace("Place", "[Place]"), "name");
    for (levels, field) in [
        ("", "levels"),
        ("\"a\",\"a\"", "levels"),
        ("\"\"", "levels[0]"),
    ] {
        refused(&HIERARCHY.replace("\"a\",\"b\"", levels), field);
    }

    let too_many: Vec<String> = (0..65).map(|level| format!("\"{level}\"")).collect();
    let json = HIERARCHY.replace("\"a\",\"b\"", &too_many.join(","));
    let expected = RecordError::TooManyEntries {
        field: "levels".to_owned(),
        count_max: 64,
    };
    assert_eq!(from_json::<Hierarchy>(&json).err(), Some(expected));

    for (old, new, field) in [
        ("Day\",\"name", "Net \",\"name", "columns"),
        ("currency", "money", "columns[0].type"),
        ("#,##0.00", "", "columns[0].numberFormat"),
        (":2,", ":-2,", "rowCount"),
        (":2,", ":2147483648,", "rowCount"),
    ] {
        let json = STORED_TABLE.replace(old, new);
        assert_eq!(
            from_json::<StoredTable>(&json).err(),
            Some(RecordError::InvalidField(field.to_owned())),
            "{json}"
        );
    }
}
