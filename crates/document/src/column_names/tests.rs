use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, Row};

use super::{ColumnNamePatch, ColumnNames};
use crate::record::{from_json, to_json};

/// Each as a name and the letter of its column.
fn names(columns: &[(&str, &str)]) -> ColumnNames {
    let entries: Vec<_> = columns
        .iter()
        .map(|(name, column)| format!(r#"{{"name":"{name}","column":"{column}"}}"#))
        .collect();
    from_json(&format!("[{}]", entries.join(","))).unwrap()
}

fn named(name: &str, column: &str) -> ColumnNamePatch {
    names(&[(name, column)]).to_patch()
}

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// Everybody gets the two changes in the server's order.
#[test]
fn the_later_of_two_names_for_a_column_stays() {
    for (first, later) in [("price", "stock"), ("stock", "price")] {
        let mut shared = names(&[("unit", "A")]);
        shared.change(&named(first, "C")).unwrap();
        let before = shared.clone();

        let undo = shared.change(&named(later, "C")).unwrap();
        assert_eq!(shared, names(&[("unit", "A"), (later, "C")]));

        shared.change(&undo).unwrap();
        assert_eq!(shared, before);
    }
}

#[test]
fn a_name_that_another_column_gets_leaves_the_first_one() {
    let mut own = names(&[("price", "B"), ("stock", "C")]);
    let undo = own.change(&named("price", "C")).unwrap();
    assert_eq!(own, names(&[("price", "C")]));

    own.change(&undo).unwrap();
    assert_eq!(own, names(&[("price", "B"), ("stock", "C")]));
}

#[test]
fn two_columns_can_change_their_names_at_once() {
    let mut own = names(&[("price", "B"), ("stock", "C")]);
    own.change(&names(&[("price", "C"), ("stock", "B")]).to_patch())
        .unwrap();
    assert_eq!(own, names(&[("price", "C"), ("stock", "B")]));
}

#[test]
fn a_column_cut_to_another_sheet_leaves_that_sheet_its_names() {
    let last_row = Axis::Row.length() - 1;
    let source = Area::new(cell(0, 1), cell(last_row, 2));
    let cut = Cut::new(source, cell(0, 5)).unwrap();

    let mut here = names(&[("price", "B"), ("stock", "C"), ("unit", "D")]);
    let mut there = names(&[("stock", "A"), ("old", "G")]);
    let taken = here.cut(source.lines(Axis::Column));
    let undo = there.paste(&taken, cut);

    assert_eq!(here, names(&[("unit", "D")]));
    assert_eq!(there, names(&[("price", "F"), ("stock", "A")]));
    assert_eq!(undo, named("old", "G"));
}

#[test]
fn json_has_no_name_and_no_column_twice() {
    let twice = [
        r#"[{"name":"price","column":"B"},{"name":"price","column":"C"}]"#,
        r#"[{"name":"price","column":"B"},{"name":"stock","column":"B"}]"#,
        r#"[{"name":"","column":"B"}]"#,
    ];
    for json in twice {
        assert!(from_json::<ColumnNames>(json).is_err(), "{json}");
    }

    let own = names(&[("stock", "C"), ("price", "B")]);
    let sorted = r#"[{"name":"price","column":"B"},{"name":"stock","column":"C"}]"#;
    assert_eq!(to_json(&own), sorted);
}
