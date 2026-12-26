//! With the filters of a table, by column, and the values of a pivot, whose order counts.

use crate::column_id::ColumnId;
use crate::list_order::ListOrder;
use crate::pivot::{PivotValue, PivotValueId, PivotValues, PivotValuesPatch};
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

fn value(name: &str, order: i64) -> PivotValue {
    from_json(&format!(
        r#"{{"id":"{name}","order":{order},"source":{{"measureId":"m"}}}}"#
    ))
    .unwrap()
}

fn values(list: &[(&str, i64)]) -> Option<PivotValues> {
    PivotValues::new(
        list.iter()
            .map(|&(name, order)| value(name, order))
            .collect(),
    )
}

fn names(list: &PivotValues) -> String {
    let own = list.as_slice().iter().map(|entry| entry.id.as_str());
    own.collect()
}

fn placed(list: &PivotValues, after: Option<&str>, name: &str) -> PivotValuesPatch {
    let key = after.map(|text| PivotValueId::new(text).unwrap());
    list.placed_after(key.as_ref(), value(name, 0)).unwrap()
}

#[test]
fn a_list_with_an_order_is_in_it_and_refuses_a_key_twice() {
    let list = values(&[("c", 1), ("a", 2), ("b", 1)]).unwrap();
    assert_eq!(names(&list), "bca");
    assert_eq!(from_json::<PivotValues>(&to_json(&list)), Ok(list));
    assert_eq!(values(&[("a", 1), ("a", 2)]), None);
}

/// Every screen shows one order, whoever comes first.
#[test]
fn two_people_put_entries_at_one_place() {
    let start = values(&[("a", 0), ("b", 1)]).unwrap();
    let mine = placed(&start, Some("a"), "x");
    let yours = placed(&start, Some("a"), "y");
    let moved = placed(&start, None, "b");
    assert_eq!(moved.as_slice().len(), 1, "only the entry itself moves");

    for (order, expected) in [
        ([&mine, &yours], "axyb"),
        ([&yours, &mine], "axyb"),
        ([&mine, &moved], "bax"),
    ] {
        let mut list = start.clone();
        let undo = order.map(|own| list.apply(own).unwrap());
        assert_eq!(names(&list), expected);

        for own in undo.iter().rev() {
            list.apply(own).unwrap();
        }
        assert_eq!(list, start);
    }

    let key = PivotValueId::new("gone").unwrap();
    assert_eq!(start.placed_after(Some(&key), value("x", 0)), None);
}

#[test]
fn an_entry_finds_a_place_again_and_again() {
    let mut list = values(&[("a", 0), ("z", 1)]).unwrap();
    for name in ('b'..='y').rev() {
        let patch = placed(&list, Some("a"), &name.to_string());
        list.apply(&patch).unwrap();
    }
    assert_eq!(names(&list), ('a'..='z').collect::<String>());
    let orders = list.as_slice().iter().map(|entry| entry.order);
    assert!(orders.is_sorted_by(|one: &ListOrder, next| one < next));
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
