//! With the filters of a table, by column, and the steps of a query, which have an order.

use super::{ById, ByIdPatch, Keyed};
use crate::record::{from_json, to_json, Record};
use crate::saved_query::{QuerySteps, SavedQueryStep};
use crate::table::{TableFilterColumn, TableFilterColumns};

fn list<E: Keyed>(json: &str) -> ById<E> {
    from_json(json).unwrap()
}

fn patch<E: Keyed>(json: &str) -> ByIdPatch<E> {
    from_json(json).unwrap()
}

/// Each column, and whether its button is hidden.
fn filters(columns: &[(&str, bool)]) -> String {
    let own = columns.iter().map(|(column, hides_button)| {
        let hidden = if *hides_button {
            r#","hidesButton":true"#
        } else {
            ""
        };
        format!(r#"{{"columnId":"{column}"{hidden}}}"#)
    });
    format!("[{}]", own.collect::<Vec<_>>().join(","))
}

fn step(id: &str, order: i64) -> String {
    format!(
        r#"{{"id":"{id}","order":{order},"step":{{"join":{{"queryId":"q","kind":"inner","keys":[]}}}}}}"#
    )
}

/// Saved workbooks and the messages between people hold these texts.
#[test]
fn the_written_form_stays_and_doesnt_depend_on_the_given_order() {
    fn check<T: Record>(given: &str, written: &str) {
        assert_eq!(to_json(&from_json::<T>(given).unwrap()), written);
        assert_eq!(to_json(&from_json::<T>(written).unwrap()), written);
    }

    let [hidden, shown] = [("a", true), ("b", false)];
    check::<TableFilterColumns>(&filters(&[shown, hidden]), &filters(&[hidden, shown]));
    check::<ByIdPatch<TableFilterColumn>>(
        r#"[{"remove":"b"},{"put":{"columnId":"a","hidesButton":true}}]"#,
        r#"[{"put":{"columnId":"a","hidesButton":true}},{"remove":"b"}]"#,
    );

    let [one, two, three] = [step("9", 1), step("1", 2), step("2", 2)];
    check::<QuerySteps>(
        &format!("[{three},{two},{one}]"),
        &format!("[{one},{two},{three}]"),
    );
    check::<ByIdPatch<SavedQueryStep>>(
        &format!(r#"[{{"remove":"9"}},{{"put":{two}}}]"#),
        &format!(r#"[{{"put":{two}}},{{"remove":"9"}}]"#),
    );
}

#[test]
fn a_key_twice_or_an_unclear_change_is_refused() {
    let twice = format!("[{},{},{}]", step("1", 1), step("2", 2), step("1", 3));
    assert!(from_json::<QuerySteps>(&twice).is_err());
    assert!(from_json::<TableFilterColumns>(&filters(&[("a", true), ("a", false)])).is_err());

    for unclear in [
        r"[{}]",
        r#"[{"put":{"columnId":"a"},"remove":"a"}]"#,
        r#"[{"remove":"a"},{"put":{"columnId":"a"}}]"#,
    ] {
        let read = from_json::<ByIdPatch<TableFilterColumn>>(unclear);
        assert!(read.is_err(), "{unclear}");
    }
}

/// Two people filter two columns, or one moves a step while the other removes one: both
/// changes stay, in either order.
#[test]
fn changes_of_different_entries_both_count_and_undo() {
    fn check<E: Keyed>(before: &str, patches: [&str; 2], expected: &str) {
        let [mine, yours] = patches.map(patch::<E>);
        for order in [[&mine, &yours], [&yours, &mine]] {
            let mut own = list(before);
            let undo = order.map(|one| own.apply(one).unwrap());
            assert_eq!(to_json(&own), expected);

            for back in undo.iter().rev() {
                own.apply(back).unwrap();
            }
            assert_eq!(to_json(&own), before);
        }
    }

    check::<TableFilterColumn>(
        &filters(&[("a", true), ("b", false)]),
        [
            r#"[{"remove":"a"},{"put":{"columnId":"c","hidesButton":true}}]"#,
            r#"[{"put":{"columnId":"b","hidesButton":true}}]"#,
        ],
        &filters(&[("b", true), ("c", true)]),
    );
    let [first, second, third] = [step("3", 1), step("2", 2), step("1", 3)];
    check::<SavedQueryStep>(
        &format!("[{first},{second},{third}]"),
        [
            &format!(r#"[{{"put":{}}}]"#, step("3", 4)),
            r#"[{"remove":"2"}]"#,
        ],
        &format!("[{third},{}]", step("3", 4)),
    );
}

#[test]
fn a_patch_that_changes_nothing_has_an_empty_undo() {
    let mut own: TableFilterColumns = list(&filters(&[("a", true), ("b", false)]));
    let same = patch(r#"[{"put":{"columnId":"a","hidesButton":true}},{"remove":"x"}]"#);

    assert_eq!(own.apply(&same), Some(ByIdPatch::default()));
}

#[test]
fn a_patch_with_too_many_entries_changes_nothing() {
    let names: Vec<_> = (0..TableFilterColumn::COUNT_MAX)
        .map(|number| format!("c{number}"))
        .collect();
    let full: Vec<_> = names.iter().map(|name| (name.as_str(), true)).collect();
    let mut own: TableFilterColumns = list(&filters(&full));
    let before = own.clone();

    assert_eq!(own.apply(&patch(r#"[{"put":{"columnId":"x"}}]"#)), None);
    assert_eq!(own, before);

    // One goes for the new one.
    let exchange = patch(r#"[{"put":{"columnId":"x"}},{"remove":"c0"}]"#);
    assert!(own.apply(&exchange).is_some());
}
