//! With the filters of a table, by column.

use crate::column_id::ColumnId;
use crate::record::{from_json, to_json};
use crate::table::{
    TableFilterColumn, TableFilterColumnChange, TableFilterColumns, TableFilterPatch,
};

fn id(text: &str) -> ColumnId {
    ColumnId::new(text).unwrap()
}

/// Each column, and whether its button is hidden.
fn filters(list: &[(&str, bool)]) -> Option<TableFilterColumns> {
    let own = list
        .iter()
        .map(|&(column, hides_button)| TableFilterColumn {
            column_id: id(column),
            condition: None,
            hides_button,
        });
    TableFilterColumns::new(own.collect())
}

fn patch(json: &str) -> TableFilterPatch {
    from_json(json).unwrap()
}

#[test]
fn a_list_is_sorted_by_key_and_refuses_a_key_twice() {
    let json = r#"[{"columnId":"b","hidesButton":true},{"columnId":"a","hidesButton":true}]"#;
    let read: TableFilterColumns = from_json(json).unwrap();
    assert_eq!(Some(&read), filters(&[("a", true), ("b", true)]).as_ref());
    assert_eq!(
        to_json(&read),
        r#"[{"columnId":"a","hidesButton":true},{"columnId":"b","hidesButton":true}]"#
    );

    assert_eq!(filters(&[("a", true), ("a", false)]), None);
}

/// Two people filter two columns: both filters stay, in either order.
#[test]
fn changes_of_different_entries_both_count_and_undo() {
    let mine = patch(r#"[{"remove":"a"},{"put":{"columnId":"c","hidesButton":true}}]"#);
    let yours = patch(r#"[{"put":{"columnId":"b","hidesButton":true}}]"#);
    let start = filters(&[("a", true), ("b", false)]).unwrap();

    for order in [[&mine, &yours], [&yours, &mine]] {
        let mut list = start.clone();
        let undo = order.map(|own| list.apply(own).unwrap());
        assert_eq!(Some(&list), filters(&[("b", true), ("c", true)]).as_ref());

        for own in undo.iter().rev() {
            list.apply(own).unwrap();
        }
        assert_eq!(list, start);
    }
}

#[test]
fn a_patch_that_changes_nothing_has_an_empty_undo() {
    let mut list = filters(&[("a", true), ("b", false)]).unwrap();
    let gone = vec![TableFilterColumnChange::Remove(id("x"))];

    for same in [list.to_patch(), TableFilterPatch::new(gone).unwrap()] {
        assert_eq!(list.apply(&same), Some(TableFilterPatch::default()));
    }
    assert_eq!(list.get(&id("a")).map(|own| own.hides_button), Some(true));
}

#[test]
fn a_patch_with_too_many_entries_changes_nothing() {
    let names: Vec<_> = (0..16_384).map(|number| format!("c{number}")).collect();
    let full: Vec<_> = names.iter().map(|name| (name.as_str(), true)).collect();
    let mut list = filters(&full).unwrap();
    let before = list.clone();

    let one_more = patch(r#"[{"put":{"columnId":"x","hidesButton":true}}]"#);
    assert_eq!(list.apply(&one_more), None);
    assert_eq!(list, before);
}

#[test]
fn entries_take_new_keys_after_a_move() {
    let list = filters(&[("a", true), ("b", true), ("c", false)]).unwrap();
    let moved = list.with_new_keys(|key| match key.as_str() {
        "a" => Some(id("d")),
        "b" => None,
        _ => Some(key.clone()),
    });

    assert_eq!(moved, filters(&[("c", false), ("d", true)]));
    assert_eq!(list.with_new_keys(|_| Some(id("x"))), None);
}
