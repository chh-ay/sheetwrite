use super::FilterCondition;
use crate::record::{from_json, to_json};

/// The conditions that Excel saves in a file, each once.
#[test]
fn every_condition_reads_back_as_it_was_written() {
    for json in [
        r#"{"values":{"texts":["2","é"],"includesBlanks":true,"periods":[]}}"#,
        r#"{"values":{"texts":[],"periods":[{"year":2024},{"year":2023,"month":9,"day":9}]}}"#,
        r#"{"compare":{"first":{"operator":"greater","operand":{"number":2}}}}"#,
        concat!(
            r#"{"compare":{"first":{"operator":"equal","operand":{"text":"1*"}},"#,
            r#""second":{"join":"or","comparison":{"operator":"notEqual","operand":{"text":"*7"}}}}}"#,
        ),
        r#"{"top":{"count":10,"countsPercent":true,"takesLowest":true}}"#,
        r#"{"dynamic":"aboveAverage"}"#,
        r##"{"fillColor":{"color":{"rgb":"#ffff00"}}}"##,
        r#"{"fontColor":{}}"#,
    ] {
        let condition: FilterCondition = from_json(json).expect(json);
        assert_eq!(to_json(&condition), json);
    }
}

#[test]
fn impossible_conditions_are_refused() {
    for json in [
        r#"{}"#,
        r#"{"dynamic":"aboveAverage","fontColor":{}}"#,
        r#"{"top":{"count":0}}"#,
        r#"{"top":{"count":501}}"#,
        r#"{"values":{"texts":[],"periods":[{"year":2023,"day":9}]}}"#,
        r#"{"values":{"texts":[],"periods":[{"year":2023,"month":13}]}}"#,
    ] {
        assert!(from_json::<FilterCondition>(json).is_err(), "{json}");
    }
}
