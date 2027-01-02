//! What `saved_names.rs` needs to know about sheets, and a sheet that comes back under another
//! name because somebody else has given its own to theirs.

use super::saved_names::{once_undone, CalledNow, RenamedSince, WriteNewNames};
use super::undo::UndoPart;
use super::BesideOthers;
use crate::cell_block::builder::BlockError;
use crate::change::edit_part::InPlaceChange;
use crate::formula::{FormulaSheetNames, NamedSheet};
use crate::ids::SheetId;
use crate::sheet_name::SheetName;
use crate::tabs::{Tab, TabChange, Tabs};

/// What the sheets of a workbook are called at one moment.
#[derive(Clone, Debug)]
pub(super) struct SheetNames(Vec<(SheetId, SheetName)>);

/// A name that formulas still have, with the one of now. `None` when the sheet is gone.
#[derive(Clone, Debug)]
pub struct RenamedSheet {
    earlier: SheetName,
    now: Option<SheetName>,
}

impl SheetNames {
    pub(super) fn of(tabs: &Tabs) -> Self {
        let sheets = tabs.as_slice().iter();
        let named = sheets.map(|tab| (tab.sheet_id.clone(), tab.name.clone()));
        Self(named.collect())
    }

    fn name(&self, sheet_id: &SheetId) -> Option<&SheetName> {
        let (_, name) = self.0.iter().find(|(own, _)| own == sheet_id)?;
        Some(name)
    }

    fn rename(&mut self, sheet_id: &SheetId, name: &SheetName) {
        if let Some((_, own)) = self.0.iter_mut().find(|(own, _)| own == sheet_id) {
            *own = name.clone();
        }
    }

    /// The sheets that others have renamed since an edit with these tabs before and after it.
    pub(super) fn renamed(&self, [before, after]: [&Tabs; 2]) -> Vec<RenamedSheet> {
        let sheets = before.as_slice().iter().filter_map(|tab| {
            let now = self.name(&tab.sheet_id);
            (name_in(after, &tab.sheet_id) != now).then(|| RenamedSheet {
                earlier: tab.name.clone(),
                now: now.cloned(),
            })
        });
        sheets.filter(RenamedSheet::is_new).collect()
    }

    /// What is called how once the edit is undone.
    pub(super) fn once_undone(&self, [before, after]: [&Tabs; 2]) -> Self {
        let sheets_before = before.as_slice().iter().map(|tab| &tab.sheet_id);
        let sheets_now = self.0.iter().map(|(sheet_id, _)| sheet_id);
        let new_ones = sheets_now.filter(|own| before.tab(own).is_none());
        let named = sheets_before.chain(new_ones).filter_map(|sheet_id| {
            let states = [
                name_in(before, sheet_id),
                name_in(after, sheet_id),
                self.name(sheet_id),
            ];
            Some((sheet_id.clone(), once_undone(states)?.clone()))
        });
        Self(named.collect())
    }
}

fn name_in<'t>(tabs: &'t Tabs, sheet_id: &SheetId) -> Option<&'t SheetName> {
    tabs.tab(sheet_id).map(|tab| &tab.name)
}

impl RenamedSheet {
    fn is_new(&self) -> bool {
        self.now.as_ref() != Some(&self.earlier)
    }
}

impl RenamedSince {
    /// The formula with the new names of sheets. They come before all others, as a table or a
    /// name can have a sheet in front. Two sheets can have traded their names, so each goes
    /// through one that no formula has.
    pub fn sheets_in(&self, formula: &str, formulas: &dyn FormulaSheetNames) -> String {
        let between = names_between(&self.sheets);
        let steps = self.sheets.iter().zip(&between);
        let on_the_way = steps.clone().fold(formula.to_owned(), |text, (own, name)| {
            let earlier = &own.earlier;
            NamedSheet::Renamed { earlier, name }.in_formula(&text, formulas)
        });
        steps.fold(on_the_way, |text, (own, earlier)| {
            let arrived = own
                .now
                .as_ref()
                .map_or(NamedSheet::Removed { earlier }, |name| {
                    NamedSheet::Renamed { earlier, name }
                });
            arrived.in_formula(&text, formulas)
        })
    }
}

impl CalledNow {
    /// A sheet that an undo brings back gets another name when somebody else has given its name
    /// to theirs: a formula can't tell two sheets with one name apart. These are the names after
    /// the undo, and they get the new one.
    pub(super) fn give_up_taken_names(
        &mut self,
        parts: &mut [UndoPart],
        tabs_now: &Tabs,
        write: &WriteNewNames<'_>,
    ) -> Result<Vec<BesideOthers>, BlockError> {
        let Self::Listed { sheets, .. } = self else {
            return Ok(Vec::new());
        };
        let returning: Vec<Tab> = tab_changes(parts)
            .filter_map(|change| change.added_tab())
            .cloned()
            .collect();

        let mut given_up = Vec::new();
        for tab in &returning {
            let is_other = |own: &&Tab| own.sheet_id != tab.sheet_id;
            // One that this undo removes or renames first has the name no more.
            let keeps_name = |own: &&Tab| {
                let now = sheets.name(&own.sheet_id);
                now.is_some_and(|name| name.key() == own.name.key())
            };
            let all_now = tabs_now.as_slice().iter();
            let mut others = all_now.clone().filter(is_other).filter(keeps_name);
            if !others.any(|own| own.name.key() == tab.name.key()) {
                continue;
            }

            let all = all_now.chain(&returning).filter(is_other);
            let name = Tabs::of_file(all.cloned()).free_name_like(&tab.name);
            let renamed = RenamedSince {
                sheets: vec![RenamedSheet {
                    earlier: tab.name.clone(),
                    now: Some(name.clone()),
                }],
                ..RenamedSince::default()
            };
            for own in &mut *parts {
                own.part
                    .respell_formulas(&|formula, place| write(formula, place, &renamed))?;
            }
            let mut added = tab_changes_mut(parts).filter_map(TabChange::added_tab_mut);
            if let Some(own) = added.find(|own| own.sheet_id == tab.sheet_id) {
                own.name = name.clone();
            }
            sheets.rename(&tab.sheet_id, &name);
            given_up.push(BesideOthers::GivesUpName {
                earlier: tab.name.clone(),
                now: name,
            });
        }
        Ok(given_up)
    }
}

/// One for each sheet, free among all names that take part.
fn names_between(renamed: &[RenamedSheet]) -> Vec<SheetName> {
    let mut taken: Vec<String> = renamed
        .iter()
        .flat_map(|own| [Some(&own.earlier), own.now.as_ref()])
        .flatten()
        .map(|name| name.as_str().to_lowercase())
        .collect();

    let mut names = Vec::with_capacity(renamed.len());
    for number in 0_usize.. {
        if names.len() == renamed.len() {
            break;
        }
        let text = format!("renamed{number}");
        if taken.contains(&text) {
            continue;
        }
        names.extend(SheetName::new(&text));
        taken.push(text);
    }
    names
}

fn tab_changes(parts: &[UndoPart]) -> impl Iterator<Item = &TabChange> {
    let changes = parts.iter().flat_map(|own| own.part.in_place());
    changes
        .filter_map(InPlaceChange::as_objects)
        .flat_map(|own| &own.tabs)
}

fn tab_changes_mut(parts: &mut [UndoPart]) -> impl Iterator<Item = &mut TabChange> {
    let lists = parts.iter_mut().flat_map(|own| own.part.in_place_lists());
    lists
        .flatten()
        .filter_map(InPlaceChange::as_objects_mut)
        .flat_map(|own| &mut own.tabs)
}
