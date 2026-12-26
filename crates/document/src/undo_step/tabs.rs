//! What becomes of the tabs in a step when somebody else has changed tabs since.

use super::{BesideOthers, OthersChange, UndoStep};
use crate::cell_block::builder::BlockError;
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::{Change, Undo};
use crate::document::DocumentChanges;
use crate::formula::{FormulaSheetNames, NamedSheet};
use crate::ids::SheetId;
use crate::sheet_name::SheetName;
use crate::tabs::{Tab, TabChange, Tabs};

/// A change of one tab with the change that takes it back, so that both names and both
/// places are known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeTabChange {
    made: TabChange,
    back: TabChange,
}

/// What a step has left of its own tab changes.
pub(super) struct LeftOfTabs {
    pub(super) own: Vec<TabChange>,
    /// As the step before this one has to see it. `None` if it sees nothing of it.
    pub(super) for_step_before: Option<MadeTabChange>,
}

impl MadeTabChange {
    /// `tabs` are those from before the changes, and those from after them once this
    /// returns. A change that doesn't fit isn't one that was made.
    pub(super) fn all(changes: &[TabChange], tabs: &mut Tabs) -> Vec<Self> {
        let made = changes.iter().filter_map(|change| {
            let back = tabs.apply(change.clone()).ok()?;
            Some(Self {
                made: change.clone(),
                back,
            })
        });
        made.collect()
    }

    pub(super) fn reversed(self) -> Self {
        Self {
            made: self.back,
            back: self.made,
        }
    }

    /// The name that no sheet has any more, with what became of it.
    const fn named_sheet(&self) -> Option<NamedSheet<'_>> {
        match &self.back {
            TabChange::Rename { name: earlier, .. } => {
                let TabChange::Rename { name, .. } = &self.made else {
                    return None;
                };
                Some(NamedSheet::Renamed { earlier, name })
            }
            TabChange::Add { tab, .. } => Some(NamedSheet::Removed { earlier: &tab.name }),
            TabChange::Remove { .. }
            | TabChange::Move { .. }
            | TabChange::Show { .. }
            | TabChange::Paint { .. } => None,
        }
    }

    /// A name that no sheet had before.
    const fn new_name(&self) -> Option<&SheetName> {
        match &self.made {
            TabChange::Rename { name, .. } => Some(name),
            TabChange::Add { tab, .. } => Some(&tab.name),
            TabChange::Remove { .. }
            | TabChange::Move { .. }
            | TabChange::Show { .. }
            | TabChange::Paint { .. } => None,
        }
    }

    const fn removed_sheet(&self) -> Option<&SheetId> {
        if let TabChange::Remove { sheet_id } = &self.made {
            Some(sheet_id)
        } else {
            None
        }
    }

    /// `own` are changes that a step makes next, in their order. What they changed of the
    /// same tab stays theirs, and the places of my tabs count theirs. `tabs` are those from
    /// before this change, and then those from before it as the step before knows them.
    fn left_of(&self, own: &[TabChange], tabs: &mut Tabs) -> LeftOfTabs {
        let mut theirs = Some(self.clone());
        let mut left = Vec::with_capacity(own.len());
        for change in own {
            let Some(other) = theirs.take() else {
                left.push(change.clone());
                continue;
            };
            let place = PlaceOfMine::new(change, &other, tabs);
            let fitted = tabs.apply(change.clone());
            debug_assert!(fitted.is_ok(), "the step made it on these tabs");

            if matches!(change, TabChange::Remove { sheet_id } if sheet_id == other.made.sheet_id())
            {
                // The steps before are from a time without this sheet.
                left.extend(other.removed_sheet().is_none().then(|| change.clone()));
                continue;
            }

            if other.removed_sheet() == Some(change.sheet_id()) {
                theirs = Some(other.after_own(change));
                continue;
            }

            if is_same_part(change, &other.made) {
                // The step before still knows the tab as my change would have left it.
                theirs = Some(Self {
                    made: other.made,
                    back: change.clone(),
                });
                continue;
            }

            left.push(with_place(change, place.now));
            theirs = Some(Self {
                made: with_place(&other.made, place.theirs_after),
                back: with_place(&other.back, place.theirs_before),
            });
        }

        LeftOfTabs {
            own: left,
            for_step_before: theirs.filter(|other| other.made != other.back),
        }
    }

    fn left_of_document(
        &self,
        own: &DocumentChanges,
        tabs: &mut Tabs,
        formulas: &dyn FormulaSheetNames,
    ) -> (DocumentChanges, Option<Self>) {
        let LeftOfTabs {
            own: own_tabs,
            for_step_before,
        } = self.left_of(&own.tabs, tabs);
        let mut rest = own.without_sheet(self.removed_sheet());
        rest.tabs = own_tabs;

        let named = for_step_before.as_ref().and_then(Self::named_sheet);
        if let Some(sheet) = named {
            rest = rest.after_name(sheet, formulas);
        }
        (rest, for_step_before)
    }

    fn left_of_cells(
        &self,
        change: &Change,
        formulas: &dyn FormulaSheetNames,
    ) -> Result<Vec<Change>, BlockError> {
        let Some(sheet) = self.named_sheet() else {
            return Ok(vec![change.clone()]);
        };
        Ok(match change.after_name(sheet, formulas)? {
            AfterEarlier::Left { changes, .. } => changes,
            AfterEarlier::NoLongerFits => Vec::new(),
        })
    }

    /// The step before knows the removed sheet as my change would have left it.
    fn after_own(mut self, own: &TabChange) -> Self {
        if let TabChange::Add { place, tab } = &mut self.back {
            match own {
                TabChange::Rename { name, .. } => tab.name = name.clone(),
                TabChange::Move {
                    place: own_place, ..
                } => *place = *own_place,
                TabChange::Show { visibility, .. } => tab.visibility = *visibility,
                TabChange::Paint { color, .. } => tab.color.clone_from(color),
                TabChange::Add { .. } | TabChange::Remove { .. } => {}
            }
        }
        self
    }
}

/// Where my tab goes beside somebody else's, and where theirs was and went for whoever sees
/// my change done first. Each is `None` for a change that says no place.
struct PlaceOfMine {
    now: Option<usize>,
    theirs_before: Option<usize>,
    theirs_after: Option<usize>,
}

impl PlaceOfMine {
    /// `tabs` are those from before both changes.
    fn new(own: &TabChange, theirs: &MadeTabChange, tabs: &Tabs) -> Self {
        let (their_place, their_place_before) = (place_of(&theirs.made), place_of(&theirs.back));
        let puts_or_removes = place_of(own).is_some() || matches!(own, TabChange::Remove { .. });
        if !puts_or_removes {
            return Self {
                now: None,
                theirs_before: their_place_before,
                theirs_after: their_place,
            };
        }

        let mut after = tabs.clone();
        let fitted = after.apply(theirs.made.clone());
        debug_assert!(fitted.is_ok(), "somebody else made it on these tabs");

        // Among all tabs but mine, so that it doesn't matter where mine is.
        let without_mine = |place: usize, tabs: &Tabs| {
            let mine = tabs.place(own.sheet_id());
            place - usize::from(mine.is_some_and(|at| at < place))
        };
        let from = their_place_before.map(|place| without_mine(place, tabs));
        let to = their_place.map(|place| without_mine(place, &after));

        let before = place_of(own);
        let now = before.map(|place| {
            let left = place - usize::from(from.is_some_and(|at| at < place));
            left + usize::from(to.is_some_and(|at| at <= left))
        });
        let with_mine = |place: usize, mine: Option<usize>| {
            place + usize::from(mine.is_some_and(|at| at <= place))
        };
        Self {
            now,
            theirs_before: from.map(|place| with_mine(place, before)),
            theirs_after: to.map(|place| with_mine(place, now)),
        }
    }
}

impl UndoStep {
    /// Fits the step to the tabs after `theirs`. `None` when there is no room for a formula.
    pub(super) fn go_past_tab(
        &mut self,
        theirs: MadeTabChange,
        formulas: &dyn FormulaSheetNames,
    ) -> Option<Vec<OthersChange>> {
        let own_rename = self.give_up_taken_name(&theirs, formulas).ok()?;

        let mut tabs_then = self.tabs.clone().unwrap_or_default();
        if let Some(tabs) = &mut self.tabs {
            let fitted = tabs.apply(theirs.made.clone());
            debug_assert!(fitted.is_ok(), "somebody else made it on these tabs");
        }

        let changed_sheet = theirs.made.sheet_id().clone();
        let mut has_left_out = false;
        let mut then = Some(theirs);
        let mut left = Vec::with_capacity(self.undo.changes().len());
        for change in self.undo.changes() {
            let Some(other) = then.take() else {
                left.push(change.clone());
                continue;
            };

            let gone = other.removed_sheet();
            if gone.is_some_and(|sheet| change.cuts_between(sheet)) {
                // Half of a cut is nothing that anybody asked for.
                self.undo = Undo::default();
                return Some(vec![OthersChange::Tab(other)]);
            }

            if let Some(own) = change.document() {
                let (rest, for_step_before) = other.left_of_document(own, &mut tabs_then, formulas);
                has_left_out |= gone.is_none() && rest.tabs.len() < own.tabs.len();
                left.extend((!rest.is_empty()).then(|| change.with_document(rest)));
                then = for_step_before;
                continue;
            }

            if gone.is_none_or(|sheet| !change.is_on(sheet)) {
                left.extend(other.left_of_cells(change, formulas).ok()?);
            }
            then = Some(other);
        }

        self.undo = Undo::new(left);
        self.note(has_left_out.then_some(BesideOthers::KeepsTab(changed_sheet)));

        // The steps before know my sheet by the name that theirs has now, so mine goes first.
        let for_steps_before = own_rename.into_iter().chain(then);
        Some(for_steps_before.map(OthersChange::Tab).collect())
    }

    /// A sheet that this step brings back gets another name once somebody else has given
    /// its name to theirs. Now, as a formula can't tell two sheets with one name apart
    /// later. Returns the new name as a change for the steps before.
    fn give_up_taken_name(
        &mut self,
        theirs: &MadeTabChange,
        formulas: &dyn FormulaSheetNames,
    ) -> Result<Option<MadeTabChange>, BlockError> {
        let Some(taken) = theirs.new_name() else {
            return Ok(None);
        };
        let documents = self.undo.changes().iter().filter_map(Change::document);
        let returning: Vec<_> = documents
            .flat_map(|own| &own.tabs)
            .filter_map(TabChange::added_tab)
            .cloned()
            .collect();
        let has_taken_name = |tab: &&Tab| tab.name.key() == taken.key();
        let Some(tab) = returning.iter().find(has_taken_name) else {
            return Ok(None);
        };

        let others = returning.iter().filter(|own| own.sheet_id != tab.sheet_id);
        let now = self.tabs.iter().flat_map(Tabs::as_slice);
        let all = Tabs::of_file(now.chain(others).chain(theirs.made.added_tab()).cloned());
        let sheet_id = tab.sheet_id.clone();
        let rename = MadeTabChange {
            made: TabChange::Rename {
                sheet_id: sheet_id.clone(),
                name: all.free_name_like(&tab.name),
            },
            back: TabChange::Rename {
                sheet_id: sheet_id.clone(),
                name: tab.name.clone(),
            },
        };

        let left_to_steps_before = self.rename_returning(rename, formulas)?;
        self.note(Some(BesideOthers::GivesUpName {
            sheet_id,
            earlier: tab.name.clone(),
        }));
        Ok(left_to_steps_before)
    }

    /// Formulas name the sheet from the change on that brings it back, until the step gives
    /// it an earlier name.
    fn rename_returning(
        &mut self,
        rename: MadeTabChange,
        formulas: &dyn FormulaSheetNames,
    ) -> Result<Option<MadeTabChange>, BlockError> {
        let sheet_id = rename.made.sheet_id().clone();
        let mut is_back = false;
        let mut then = Some(rename);
        let mut left = Vec::with_capacity(self.undo.changes().len());
        for change in self.undo.changes() {
            let added = change
                .document()
                .and_then(|own| own.tabs.iter().position(|tab| adds(tab, &sheet_id)));
            is_back |= added.is_some();
            let Some(new_name) = then.as_ref().filter(|_| is_back) else {
                left.push(change.clone());
                continue;
            };

            let Some(own) = change.document() else {
                left.extend(new_name.left_of_cells(change, formulas)?);
                continue;
            };
            let mut rest = own.clone();
            if let (Some(place), Some(name)) = (added, new_name.new_name()) {
                put_name(&mut rest.tabs[place], name);
            }
            let is_named_by_step = rest.tabs.iter().any(
                |tab| matches!(tab, TabChange::Rename { sheet_id: own_id, .. } if *own_id == sheet_id),
            );
            let sheet = new_name.named_sheet().filter(|_| !is_named_by_step);
            if let Some(named) = sheet {
                rest = rest.after_name(named, formulas);
            }
            then = then.filter(|_| !is_named_by_step);
            left.push(change.with_document(rest));
        }

        self.undo = Undo::new(left);
        Ok(then)
    }
}

fn adds(change: &TabChange, sheet_id: &SheetId) -> bool {
    change
        .added_tab()
        .is_some_and(|tab| tab.sheet_id == *sheet_id)
}

fn put_name(change: &mut TabChange, name: &SheetName) {
    if let TabChange::Add { tab, .. } = change {
        tab.name = name.clone();
    }
}

const fn place_of(change: &TabChange) -> Option<usize> {
    match change {
        TabChange::Add { place, .. } | TabChange::Move { place, .. } => Some(*place),
        TabChange::Remove { .. }
        | TabChange::Rename { .. }
        | TabChange::Show { .. }
        | TabChange::Paint { .. } => None,
    }
}

/// Only an added or a moved tab has a place.
fn with_place(change: &TabChange, new_place: Option<usize>) -> TabChange {
    let mut after = change.clone();
    if let (TabChange::Add { place, .. } | TabChange::Move { place, .. }, Some(new)) =
        (&mut after, new_place)
    {
        *place = new;
    }
    after
}

/// Whether both change the same thing of the same tab.
fn is_same_part(own: &TabChange, theirs: &TabChange) -> bool {
    own.sheet_id() == theirs.sheet_id()
        && std::mem::discriminant(own) == std::mem::discriminant(theirs)
}

#[cfg(test)]
mod tests;
