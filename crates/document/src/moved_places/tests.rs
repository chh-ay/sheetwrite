use sheetwrite_base::Lines;

use super::*;
use crate::record::from_json;
use crate::tabs::{SheetKind, SheetVisibility, Tab};

fn sheet(id: &str) -> SheetId {
    SheetId::new(id).unwrap()
}

/// The sheets "Data" and "My sheet".
fn after(places: &str, moves: &[MoveChange]) -> String {
    let tabs = Tabs::of_file([("s1", "Data"), ("s2", "My sheet")].map(|(id, name)| Tab {
        sheet_id: sheet(id),
        name: SheetName::new(name).unwrap(),
        visibility: SheetVisibility::Visible,
        kind: SheetKind::Worksheet,
        color: None,
    }));
    let moved = places_after(places, moves, &tabs, &tabs);
    moved.unwrap().unwrap()
}

fn area(text: &str) -> Area {
    from_json::<A1Reference>(&format!("\"{text}\""))
        .unwrap()
        .areas()[0]
}

/// The rows of `text` go to these places, each counted from the first row.
fn sort(text: &str, order: Vec<u32>) -> MoveChange {
    let rows = RowOrder::from_permutation(order).unwrap();
    MoveChange::Permute(RowSort::new(&on_sheet(&sheet("s1"), area(text)), rows).unwrap())
}

fn insert_row(row: u32) -> MoveChange {
    MoveChange::Shift {
        sheet: sheet("s1"),
        shift: Shift::Lines(sheetwrite_base::LineShift::Insert(
            Lines::new(Axis::Row, row - 1, 1).unwrap(),
        )),
    }
}

/// As a list with a filter is copied. The limit counts only the areas that a move adds.
#[test]
fn a_copied_list_of_many_blocks_keeps_each_of_them() {
    let blocks = |shown: &dyn Fn(u32) -> String| {
        let all: Vec<_> = (0..25_000).map(|number| shown(1 + number * 2)).collect();
        format!("[[\"{}\"]]", all.join("\",\""))
    };
    let copied = blocks(&|row| format!("Data!A{row}:B{row}"));

    let below = blocks(&|row| format!("Data!A{0}:B{0}", row + 1));
    assert!(after(&copied, &[insert_row(1)]) == below);
    // Row 6 is between two blocks.
    let parted = blocks(&|row| {
        let now = if row < 6 { row } else { row + 1 };
        format!("Data!A{now}:B{now}")
    });
    assert!(after(&copied, &[insert_row(6)]) == parted);
}

/// Every second row goes to the front, so the selected half has no two rows side by side.
#[test]
fn a_selection_that_a_sort_scatters_is_given_up_and_not_enlarged() {
    let order = |count: u32| (0..count).flat_map(|row| [row, row + count]).collect();
    let places = r#"[["Data!A1:A1000"],["Data!A1001:A2002"],["Data!A3"]]"#;

    let few = after(places, &[sort("A1:B2000", order(1_000))]);
    assert!(
        few.starts_with(r#"[["Data!A1","Data!A3","#),
        "{}",
        &few[..60]
    );
    let many = after(
        r#"[["Data!A1:A1002"],["Data!A3"]]"#,
        &[sort("A1:B2004", order(1_002))],
    );
    assert_eq!(many, r#"[null,["Data!A5"]]"#);
}

#[test]
fn whole_lines_come_apart_only_with_whole_lines() {
    let up = |text| sort(text, vec![2, 1, 0]);
    let places = r#"[["Data!2:2","Data!C:D"],["Data!B2"]]"#;

    assert_eq!(
        after(places, &[up("A2:F4")]),
        r#"[["Data!2:2","Data!C:D"],["Data!B4"]]"#
    );
    assert_eq!(
        after(places, &[up("A2:XFD4")]),
        r#"[["Data!4:4","Data!C:D"],["Data!B4"]]"#
    );

    let cut = |source, to| {
        let moved = Cut::new(area(source), area(to).first()).unwrap();
        MoveChange::cut_between(&sheet("s1"), &sheet("s2"), moved)
    };
    assert_eq!(
        after(places, &[cut("A2:F2", "A9")]),
        r#"[["Data!2:2","Data!C:D"],["'My sheet'!B9"]]"#
    );
    assert_eq!(
        after(places, &[cut("A2:XFD2", "A9")]),
        r#"[["'My sheet'!9:9","Data!C:D"],["'My sheet'!B9"]]"#
    );
}

#[test]
fn a_wrong_address_is_named_by_its_position() {
    for (places, position) in [
        (r#"[["Data!A1"],["Data!A1","Data!?"]]"#, Some("[1][1]")),
        (r#"[["A1"]]"#, Some("[0][0]")),
        (r#"["Data!A1"]"#, Some("[0]")),
        ("not a list", None),
    ] {
        let read = read_places(places).unwrap_err();
        assert_eq!(read.field(), position, "{places}: {read:?}");
    }
}

#[test]
fn without_a_move_the_places_are_not_even_read() {
    let moved = places_after("not a list", &[], &Tabs::default(), &Tabs::default());
    assert_eq!(moved, None);
}
