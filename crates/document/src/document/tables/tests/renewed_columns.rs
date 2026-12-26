//! A table that gets other columns: when a query is refreshed, or when it is resized.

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

#[test]
fn a_resized_table_keeps_the_columns_that_stay_in_it() {
    let table: Table = crate::from_json(TABLE).unwrap();
    for (to, texts, expected, stays_sorted) in [
        ("B2:D20", &[][..], "a Day, b Meal, c Count", true),
        ("B2:B8", &[], "a Day", false),
        ("C2:D8", &[], "b Meal, c Count", true),
        (
            "A2:F8",
            &["Guest", "Day", "Meal", "Count", "", "meal"],
            "new Guest, a Day, b Meal, c Count, new Column1, new meal2",
            true,
        ),
        // A text above a column that was there is no new name for it.
        ("B2:C8", &["Other", ""], "a Day, b Meal", true),
    ] {
        let resized = table.resized(area(to), texts).unwrap();
        assert_eq!(described(&resized), expected);
        assert_eq!(resized.area, area(to), "{expected}");
        assert_eq!(resized.sort_keys.is_some(), stays_sorted, "{expected}");
    }

    for elsewhere in ["F2:G8", "B2:D2"] {
        assert_eq!(table.resized(area(elsewhere), &[]), None, "{elsewhere}");
    }
}
