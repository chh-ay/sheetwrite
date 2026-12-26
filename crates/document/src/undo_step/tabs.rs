//! What becomes of the tabs in a step when somebody else has changed tabs since.

use super::{OthersChange, UndoStep};
use crate::cell_block::builder::BlockError;
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::{Change, Undo};
use crate::document::DocumentChanges;
use crate::formula::{FormulaSheetNames, NamedSheet};
use crate::ids::SheetId;
use crate::tabs::{TabChange, Tabs};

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
        let mut tabs_then = self.tabs.clone().unwrap_or_default();
        if let Some(tabs) = &mut self.tabs {
            let fitted = tabs.apply(theirs.made.clone());
            debug_assert!(fitted.is_ok(), "somebody else made it on these tabs");
        }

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
        Some(then.into_iter().map(OthersChange::Tab).collect())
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
