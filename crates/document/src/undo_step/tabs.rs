//! What becomes of the tabs in a step when somebody else has changed tabs since.

use super::undo::{Undo, UndoPart};
use super::{BesideOthers, OthersChange, UndoOfEdit};
use crate::change::edit_part::{EditPart, InPlaceChange};
use crate::change::MoveChange;
use crate::document::DocumentChanges;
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

    /// Leaves its own part out of `own`. Returns this change as it was before `own`.
    fn leave_out_of(&self, own: &mut DocumentChanges, tabs: &mut Tabs) -> Option<Self> {
        let LeftOfTabs {
            own: own_tabs,
            for_step_before,
        } = self.left_of(&own.tabs, tabs);
        *own = own.without_sheet(self.removed_sheet());
        own.tabs = own_tabs;
        for_step_before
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

impl UndoOfEdit {
    /// Fits the edit to the tabs after `theirs`. Returns `theirs` as they are for the edit
    /// before. Formulas keep the names that they have: the undo writes those of its time.
    pub(super) fn go_past_tab(&mut self, theirs: &MadeTabChange) -> Option<OthersChange> {
        let mut tabs_then = self.tabs.clone();
        let fitted = self.tabs.apply(theirs.made.clone());
        debug_assert!(fitted.is_ok(), "somebody else made it on these tabs");

        let gone = theirs.removed_sheet();
        let mut parts = std::mem::take(&mut self.undo).into_parts();
        if gone.is_some_and(|sheet_id| parts.iter().any(|own| cuts_between(own, sheet_id))) {
            // Half of a cut is nothing that anybody asked for.
            self.has_gone = true;
            return Some(OthersChange::Tab(theirs.clone()));
        }

        let mut count_before = 0;
        let mut count_left = 0;
        let mut then = Some(theirs.clone());
        for changes in parts.iter_mut().flat_map(|own| own.part.in_place_lists()) {
            for own in changes.iter_mut().filter_map(InPlaceChange::as_objects_mut) {
                let Some(other) = then.take() else {
                    break;
                };
                count_before += own.tabs.len();
                then = other.leave_out_of(own, &mut tabs_then);
                count_left += own.tabs.len();
            }
        }

        if let Some(sheet_id) = gone {
            let all = parts.len();
            parts.retain(|own| !own.part.moved().is_some_and(|moved| is_on(moved, sheet_id)));
            self.has_gone |= parts.len() < all;
        }
        for changes in parts.iter_mut().flat_map(|own| own.part.in_place_lists()) {
            let all = changes.len();
            changes.retain(|change| match change {
                InPlaceChange::Cells(cells) => gone != Some(cells.sheet_id()),
                InPlaceChange::Objects(own) | InPlaceChange::FollowedObjects(own) => {
                    !own.is_empty()
                }
            });
            self.has_gone |= gone.is_some() && changes.len() < all;
        }
        parts.retain(|own| !own.part.is_empty());
        self.undo = Undo::new(parts);

        if gone.is_none() && count_left < count_before {
            self.note(BesideOthers::KeepsTab(theirs.made.sheet_id().clone()));
        }
        then.map(OthersChange::Tab)
    }
}

fn cuts_between(own: &UndoPart, sheet_id: &SheetId) -> bool {
    matches!(&own.part, EditPart::Move(part)
        if matches!(part.moved, MoveChange::CutToSheet { .. }) && is_on(&part.moved, sheet_id))
}

fn is_on(moved: &MoveChange, sheet_id: &SheetId) -> bool {
    match moved {
        MoveChange::Shift { sheet, .. } => sheet == sheet_id,
        MoveChange::CutToSheet { source, target, .. } => [source, target].contains(&sheet_id),
        MoveChange::Permute(sort) => sort.sheet_id() == sheet_id,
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
