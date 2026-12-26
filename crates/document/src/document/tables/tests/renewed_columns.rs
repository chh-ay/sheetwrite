//! A table whose columns come anew, as when a query is refreshed.

use super::area;
use crate::table::Table;

const TABLE: &str = r#"{"id":"t","name":"T","area":"B2:D8","columns":[
    {"id":"a","name":"Day","formula":"=1"},{"id":"b","name":"Meal"},{"id":"c","name":"Count"}],
    "sortKeys":[{"columnId":"b","by":{"value":{}}}]}"#;

fn described(table: &Table) -> String {
    let columns = table.columns.as_slice().iter().map(|column| {
        let id = match column.id.as_str() {
            known @ ("a" | "b" | "c") => known,
            _ => "new",
        };
        format!("{id} {}", column.name.as_str())
    });

    columns.collect::<Vec<_>>().join(", ")
}

#[test]
fn a_column_whose_name_comes_again_stays_the_same_one() {
    let table: Table = crate::from_json(TABLE).unwrap();
    for (names, expected, at, stays_sorted) in [
        (&["Meal", "Day"][..], "b Meal, a Day", "B2:C8", true),
        (
            &["day", "Guest", "Count", "Meal"],
            "a day, new Guest, c Count, b Meal",
            "B2:E8",
            true,
        ),
        (&["Day", "Guest"], "a Day, new Guest", "B2:C8", false),
        (
            &["Meal", "Meal", "", "Meal2"],
            "b Meal, new Meal3, new Column1, new Meal2",
            "B2:E8",
            true,
        ),
    ] {
        let renewed = table.with_columns_named(names).unwrap();
        assert_eq!(described(&renewed), expected);
        assert_eq!(renewed.area, area(at), "{expected}");
        assert_eq!(renewed.sort_keys.is_some(), stays_sorted, "{expected}");

        // Refreshed once more, also a numbered name is the same column.
        assert_eq!(renewed.with_columns_named(names), Some(renewed));
    }

    let kept = table.with_columns_named(&["Day"]).unwrap();
    assert_eq!(kept.columns.as_slice()[0], table.columns.as_slice()[0]);
    assert_eq!(table.with_columns_named(&[]), None);
}
