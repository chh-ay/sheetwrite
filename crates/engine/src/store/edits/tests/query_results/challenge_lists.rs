//! Throwaway: the list of a query's columns is lost and comes back. What may a refresh do then?

use super::*;

#[test]
fn challenge_lists() {
    let output = |value: &str| {
        format!(r#"[{{"action":"setObject","type":"savedQuery","id":"q1","object":{{"output":{value}}}}}]"#)
    };
    let back = r#"{"tableId":"t1","tableName":"Lunch","startCell":{"sheetId":"s1","cell":"B2"}}"#;
    for (name, edits) in [
        ("nothing lost", vec![]),
        ("disconnected", vec![output("null")]),
        ("disconnected and back", vec![output("null"), output(back)]),
        ("table removed", vec![r#"[{"action":"tableToCells","name":"Signups"}]"#.to_owned()]),
        ("cells deleted", vec![r#"[{"action":"deleteCells","target":"Data!B:D"}]"#.to_owned()]),
        ("table renamed", vec![r#"[{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Other"}}]"#.to_owned()]),
    ] {
        for is_undone in [false, true] {
            let mut store = store_with_result();
            made(&mut store, &write("Data!E2:E4", r#"[["Meal2"],["personal"],["private"]]"#));
            made(&mut store, r#"[{"action":"resizeTable","name":"Signups","target":"Data!B2:E4"}]"#);
            let mut undos = Vec::new();
            for edit in &edits {
                let (result, made) = apply(&mut store, edit);
                let Some(made) = made else {
                    println!("## {name}: the edit itself is refused {:?}", codes(&result));
                    continue;
                };
                undos.push(made.changes.undo);
            }
            if is_undone {
                for undo in undos.iter().rev() {
                    store.make_undo(undo).unwrap();
                }
            }
            let before = grid(&store);
            let (result, _) = apply(&mut store, &refresh(&NAMES, FOUR_ROWS));
            let after = grid(&store);
            let own = |rows: &[String]| ["personal", "private"].iter().all(|text| rows.iter().any(|row| row.contains(text)));
            let word = if own(&before) && !own(&after) { "LOST" } else if result.status == EditStatus::Refused && before != after { "HALF" } else { "fine" };
            println!("## {word} {name}, undone {is_undone}: {:?} {:?} {after:?}", result.status, codes(&result));
        }
    }
}
