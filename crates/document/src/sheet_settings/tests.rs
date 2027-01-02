use super::SettingsChange;
use crate::record::{from_json, to_json};

#[test]
fn a_change_of_settings_is_one_named_setting() {
    for json in [
        r#"{"rows":[{"firstIndex":3,"lastIndex":4,"settings":{"height":null,"isHidden":true}}]}"#,
        r#"{"columns":[{"firstIndex":0,"lastIndex":0,"settings":{"width":12.5}}]}"#,
        r#"{"lineDefaults":{"height":20}}"#,
        r#"{"view":{"zoomPercent":150}}"#,
        r#"{"frozen":{"rowCount":2}}"#,
        r#"{"frozen":{}}"#,
        r#"{"filter":null}"#,
        r#"{"sort":null}"#,
        r#"{"sort":{"area":"A2:B9","keys":[{"column":"B","by":{"value":{}}}]}}"#,
        r#"{"pageSetup":{"areas":["A2:B5"]}}"#,
        r#"{"protection":null}"#,
    ] {
        let change: SettingsChange = from_json(json).unwrap();
        assert_eq!(to_json(&change), json);
    }

    for json in [
        "{}",
        r#"{"frozen":{},"filter":null}"#,
        r#"{"height":3}"#,
        "[]",
    ] {
        assert!(from_json::<SettingsChange>(json).is_err(), "{json}");
    }
}
