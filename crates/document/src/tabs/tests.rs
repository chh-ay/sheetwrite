use sheetwrite_base::sheet_name_key;

use super::{SheetKind, SheetVisibility, Tab, TabChange, TabRefusal, Tabs};
use crate::ids::SheetId;
use crate::sheet_name::SheetName;

fn id(text: &str) -> SheetId {
    SheetId::new(text).expect("a valid sheet id")
}

fn name(text: &str) -> SheetName {
    SheetName::new(text).expect("a valid sheet name")
}

fn add(place: usize, sheet: &str) -> TabChange {
    TabChange::Add {
        place,
        tab: Tab {
            sheet_id: id(sheet),
            name: name(&format!("Sheet {sheet}")),
            visibility: SheetVisibility::Visible,
            kind: SheetKind::Worksheet,
            color: None,
        },
    }
}

fn rename(sheet: &str, text: &str) -> TabChange {
    TabChange::Rename {
        sheet_id: id(sheet),
        name: name(text),
    }
}

fn show(sheet: &str, visibility: SheetVisibility) -> TabChange {
    TabChange::Show {
        sheet_id: id(sheet),
        visibility,
    }
}

/// The sheets `a`, `b`, `c` and `d`, named `Sheet a` and so on.
fn four_tabs() -> Tabs {
    let mut tabs = Tabs::default();
    let sheets = ["a", "b", "c", "d"];
    let changes = sheets.iter().enumerate().map(|(at, sheet)| add(at, sheet));
    tabs.change(changes.collect()).expect("four sheets");
    tabs
}

fn order(tabs: &[Tab]) -> String {
    tabs.iter().map(|tab| tab.sheet_id.as_str()).collect()
}

/// Recorded in Excel by copying sheets with these names. The last one is too long for the
/// number, and the case before it isn't recorded: two copies are there already.
#[test]
fn a_free_name_counts_up_as_excel_names_copies() {
    let free = |all: &[&str]| {
        let tabs = all.iter().map(|own| Tab {
            sheet_id: id(own),
            name: name(own),
            visibility: SheetVisibility::Visible,
            kind: SheetKind::Worksheet,
            color: None,
        });
        let own = name(all[0]);
        Tabs::of_file(tabs).free_name_like(&own).as_str().to_owned()
    };

    assert_eq!(free(&["Jan"]), "Jan (2)");
    assert_eq!(free(&["Jan (7)"]), "Jan (8)");
    assert_eq!(free(&["Jan(2)"]), "Jan(3)");
    assert_eq!(free(&["Jan", "JAN (2)", "Jan (3)"]), "Jan (4)");
    let long = "A".repeat(SheetName::UNITS_MAX);
    assert_eq!(free(&[&long]), format!("{} (2)", "A".repeat(27)));
}

#[test]
fn undo_takes_back_every_kind_of_change() {
    let mut tabs = four_tabs();
    let before = tabs.clone();

    let undo = tabs
        .change(vec![
            TabChange::Move {
                sheet_id: id("a"),
                place: 2,
            },
            TabChange::Remove { sheet_id: id("b") },
            add(1, "e"),
            rename("e", "Totals"),
            show("c", SheetVisibility::VeryHidden),
        ])
        .expect("valid changes");

    // Moving `a` to place 2 gives b c a d, then b goes and e comes to place 1.
    assert_eq!(order(tabs.as_slice()), "cead");
    assert_eq!(
        tabs.sheet_id_of_name_key(&sheet_name_key("TOTALS")),
        Some(&id("e"))
    );
    assert_eq!(tabs.sheet_id_of_name_key(&sheet_name_key("Sheet b")), None);

    let after = tabs.clone();
    let redo = tabs.change(undo).expect("undo");
    assert_eq!(tabs, before);

    tabs.change(redo).expect("redo");
    assert_eq!(tabs, after);
}

#[test]
fn two_sheets_can_swap_their_names_in_one_edit() {
    let mut tabs = four_tabs();
    let swap = vec![rename("a", "Sheet b"), rename("b", "Sheet a")];
    tabs.change(swap).expect("a swap");
    assert_eq!(
        tabs.sheet_id_of_name_key(&sheet_name_key("Sheet a")),
        Some(&id("b"))
    );
}

#[test]
fn a_refusal_leaves_the_tabs_as_they_were() {
    let hide_all = ["a", "b", "c", "d"].map(|sheet| show(sheet, SheetVisibility::Hidden));
    let move_a_to = |place| TabChange::Move {
        sheet_id: id("a"),
        place,
    };
    for (last_changes, refusal) in [
        // Excel ignores case in the names of sheets.
        (vec![rename("c", "SHEET B")], TabRefusal::NameInUse(id("b"))),
        (vec![add(0, "d")], TabRefusal::IdInUse(id("d"))),
        (
            vec![TabChange::Remove { sheet_id: id("b") }, add(0, "b")],
            TabRefusal::IdInUse(id("b")),
        ),
        (vec![add(5, "e")], TabRefusal::NoSuchPlace(5)),
        (vec![move_a_to(4)], TabRefusal::NoSuchPlace(4)),
        (vec![rename("x", "X")], TabRefusal::NotFound(id("x"))),
        (hide_all.to_vec(), TabRefusal::NoVisibleSheet),
    ] {
        let mut tabs = four_tabs();
        let before = tabs.clone();
        let mut changes = vec![move_a_to(3), rename("d", "Last")];
        changes.extend(last_changes);
        assert_eq!(tabs.change(changes), Err(refusal));
        assert_eq!(tabs, before);
    }
}

#[test]
fn sheets_between_two_others_include_hidden_ones() {
    let mut tabs = four_tabs();
    tabs.change(vec![show("c", SheetVisibility::Hidden)])
        .expect("hide one");

    let between = |one, other| tabs.between(&id(one), &id(other)).map(order);
    assert_eq!(between("b", "d").as_deref(), Some("bcd"));
    assert_eq!(between("d", "b").as_deref(), Some("bcd"));
    assert_eq!(between("b", "b").as_deref(), Some("b"));
    assert_eq!(between("b", "x"), None);
}
