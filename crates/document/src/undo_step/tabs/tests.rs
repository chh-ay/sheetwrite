use super::{LeftOfTabs, MadeTabChange};
use crate::ids::SheetId;
use crate::sheet_name::SheetName;
use crate::tabs::{SheetKind, SheetVisibility, Tab, TabChange, Tabs};

fn id(name: &str) -> SheetId {
    SheetId::new(name).unwrap()
}

fn tab(name: &str) -> Tab {
    Tab {
        sheet_id: id(name),
        name: SheetName::new(name).unwrap(),
        visibility: SheetVisibility::Visible,
        kind: SheetKind::Worksheet,
        color: None,
    }
}

/// The order of the tabs without `left_out`.
fn order(tabs: &Tabs, left_out: &[&str]) -> Vec<String> {
    let names = tabs.as_slice().iter().map(|tab| tab.name.as_str());
    let kept = names.filter(|name| !left_out.contains(name));
    kept.map(str::to_owned).collect()
}

fn made(tabs: &Tabs, change: &TabChange) -> Tabs {
    let mut after = tabs.clone();
    after.apply(change.clone()).unwrap();
    after
}

/// All ways to add, remove or move one of the tabs, and to add `new`.
fn changes(tabs: &Tabs, new: &str) -> Vec<TabChange> {
    let count = tabs.as_slice().len();
    let mut all: Vec<_> = (0..=count)
        .map(|place| TabChange::Add {
            place,
            tab: tab(new),
        })
        .collect();
    for own in tabs.as_slice() {
        let sheet_id = own.sheet_id.clone();
        all.push(TabChange::Remove {
            sheet_id: sheet_id.clone(),
        });
        all.extend((0..count).map(|place| TabChange::Move {
            sheet_id: sheet_id.clone(),
            place,
        }));
    }
    all
}

/// Every pair of changes on four tabs. Both ways end with the same tabs: theirs and then
/// what is left of mine, or mine and then theirs as the step before sees it. The tabs that
/// neither of the two touched keep their order.
#[test]
fn two_changes_of_tabs_give_the_same_tabs_in_either_order() {
    let tabs = Tabs::of_file(["a", "b", "c", "d"].map(tab));
    let mut pairs = 0;
    for theirs in changes(&tabs, "theirs") {
        for mine in changes(&tabs, "mine") {
            let other =
                MadeTabChange::all(std::slice::from_ref(&theirs), &mut tabs.clone()).remove(0);
            let LeftOfTabs {
                own,
                for_step_before,
            } = other.left_of(std::slice::from_ref(&mine), &mut tabs.clone());

            let mut theirs_first = made(&tabs, &theirs);
            for change in &own {
                theirs_first = made(&theirs_first, change);
            }
            let mut mine_first = made(&tabs, &mine);
            if let Some(change) = &for_step_before {
                mine_first = made(&mine_first, &change.made);
                let back = made(&mine_first, &change.back);
                assert_eq!(back, made(&tabs, &mine), "{theirs:?} {mine:?}");
            }

            let what = format!("{theirs:?} {mine:?}");
            assert_eq!(theirs_first, mine_first, "{what}");
            let touched = [&theirs, &mine].map(|change| change.sheet_id().as_str());
            assert_eq!(
                order(&theirs_first, &touched),
                order(&tabs, &touched),
                "{what}"
            );
            pairs += 1;
        }
    }
    assert_eq!(pairs, 25 * 25);
}
