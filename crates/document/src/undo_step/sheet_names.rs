//! As `table_names.rs` does for tables: formulas are saved as texts, and others can rename or
//! remove a sheet while an undo waits. Then the formulas that it gives back need the names of
//! now.

use super::table_names::once_undone;
use super::undo::UndoPart;
use super::BesideOthers;
use crate::cell_block::builder::BlockError;
use crate::change::edit_part::InPlaceChange;
use crate::formula::{FormulaSheetNames, NamedSheet};
use crate::ids::SheetId;
use crate::sheet_name::SheetName;
use crate::tabs::{Tab, TabChange, Tabs};

/// What the sheets of a workbook are called at one moment.
#[derive(Clone, Debug, Default)]
pub(super) struct SheetNames(Vec<(SheetId, SheetName)>);

/// The tabs on both sides of an edit. Only what is called differently than right after it
/// was renamed by others.
#[derive(Clone, Debug, Default)]
pub(super) struct SheetNamesAround {
    pub(super) before: Tabs,
    pub(super) after: Tabs,
}

/// A name that formulas still have, with the one of now. `None` when the sheet is gone.
struct NewSheetName {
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
}

impl SheetNamesAround {
    /// Writes the formulas of an undo with the names of `now`.
    pub(super) fn write_new_names(
        &self,
        parts: &mut [UndoPart],
        now: &SheetNames,
        formulas: &dyn FormulaSheetNames,
    ) -> Result<(), BlockError> {
        let renamed = self.new_names(now);
        write_names(parts, &renamed, formulas)
    }

    fn new_names(&self, now: &SheetNames) -> Vec<NewSheetName> {
        let sheets = self.before.as_slice().iter().filter_map(|tab| {
            let own_now = now.name(&tab.sheet_id);
            (name_in(&self.after, &tab.sheet_id) != own_now).then(|| NewSheetName {
                earlier: tab.name.clone(),
                now: own_now.cloned(),
            })
        });
        sheets.filter(NewSheetName::is_new).collect()
    }

    /// What is called how once the edit is undone, for the edit before it in the same step.
    pub(super) fn names_once_undone(&self, now: &SheetNames) -> SheetNames {
        let sheets_before = self.before.as_slice().iter().map(|tab| &tab.sheet_id);
        let sheets_now = now.0.iter().map(|(sheet_id, _)| sheet_id);
        let new_ones = sheets_now.filter(|own| self.before.tab(own).is_none());
        let named = sheets_before.chain(new_ones).filter_map(|sheet_id| {
            let states = [
                name_in(&self.before, sheet_id),
                name_in(&self.after, sheet_id),
                now.name(sheet_id),
            ];
            Some((sheet_id.clone(), once_undone(states)?.clone()))
        });
        SheetNames(named.collect())
    }
}

fn name_in<'t>(tabs: &'t Tabs, sheet_id: &SheetId) -> Option<&'t SheetName> {
    tabs.tab(sheet_id).map(|tab| &tab.name)
}

impl NewSheetName {
    fn is_new(&self) -> bool {
        self.now.as_ref() != Some(&self.earlier)
    }

    fn named_sheet(&self) -> NamedSheet<'_> {
        let earlier = &self.earlier;
        self.now
            .as_ref()
            .map_or(NamedSheet::Removed { earlier }, |name| {
                NamedSheet::Renamed { earlier, name }
            })
    }
}

/// A sheet that an undo brings back gets another name when somebody else has given its name
/// to theirs: a formula can't tell two sheets with one name apart. `once_undone` has the names
/// after the undo, and gets the new one.
pub(super) fn give_up_taken_names(
    parts: &mut [UndoPart],
    tabs_now: &Tabs,
    once_undone: &mut SheetNames,
    formulas: &dyn FormulaSheetNames,
) -> Result<Vec<BesideOthers>, BlockError> {
    let returning: Vec<Tab> = tab_changes(parts)
        .filter_map(|change| change.added_tab())
        .cloned()
        .collect();

    let mut given_up = Vec::new();
    for tab in &returning {
        let is_other = |own: &&Tab| own.sheet_id != tab.sheet_id;
        // One that this undo removes or renames first has the name no more.
        let keeps_name = |own: &&Tab| {
            let now = once_undone.name(&own.sheet_id);
            now.is_some_and(|name| name.key() == own.name.key())
        };
        let mut others = tabs_now
            .as_slice()
            .iter()
            .filter(is_other)
            .filter(keeps_name);
        if !others.any(|own| own.name.key() == tab.name.key()) {
            continue;
        }

        let all = tabs_now
            .as_slice()
            .iter()
            .chain(&returning)
            .filter(is_other);
        let name = Tabs::of_file(all.cloned()).free_name_like(&tab.name);
        let renamed = NewSheetName {
            earlier: tab.name.clone(),
            now: Some(name.clone()),
        };
        write_names(parts, &[renamed], formulas)?;
        let mut added = tab_changes_mut(parts).filter_map(TabChange::added_tab_mut);
        if let Some(own) = added.find(|own| own.sheet_id == tab.sheet_id) {
            own.name = name.clone();
        }
        once_undone.rename(&tab.sheet_id, &name);
        given_up.push(BesideOthers::GivesUpName {
            earlier: tab.name.clone(),
            now: name,
        });
    }
    Ok(given_up)
}

/// All at once: two sheets can have traded their names. Each goes through a name that no
/// formula has.
fn write_names(
    parts: &mut [UndoPart],
    renamed: &[NewSheetName],
    formulas: &dyn FormulaSheetNames,
) -> Result<(), BlockError> {
    if renamed.is_empty() {
        return Ok(());
    }

    let between = names_between(renamed);
    let write = |formula: &str| {
        let steps = renamed.iter().zip(&between);
        let on_the_way = steps.clone().fold(formula.to_owned(), |text, (own, name)| {
            let earlier = &own.earlier;
            NamedSheet::Renamed { earlier, name }.in_formula(&text, formulas)
        });
        steps.fold(on_the_way, |text, (own, name)| {
            let arrived = match own.named_sheet() {
                NamedSheet::Renamed { name: now, .. } => NamedSheet::Renamed {
                    earlier: name,
                    name: now,
                },
                NamedSheet::Removed { .. } => NamedSheet::Removed { earlier: name },
            };
            arrived.in_formula(&text, formulas)
        })
    };
    for own in parts {
        own.part.respell_formulas(&|formula, _| write(formula))?;
    }
    Ok(())
}

/// One for each sheet, free among all names that take part.
fn names_between(renamed: &[NewSheetName]) -> Vec<SheetName> {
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
