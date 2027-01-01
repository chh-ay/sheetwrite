//! An edit in parts, as it is made and as it is taken back.

use super::{CellChange, Change, MoveChange};
use crate::document::DocumentChanges;
use crate::object::change::ObjectKey;
use crate::record::ChangedFields;

/// What takes a part back is a part again.
#[derive(Clone, Debug)]
pub enum EditPart {
    /// They ask the locks together, before the first of them is made.
    InPlace(Vec<InPlaceChange>),
    Move(MovePart),
}

/// A move with what belongs to it. Only the move asks the locks. If it can't be made, nothing
/// of it is.
#[derive(Clone, Debug)]
pub struct MovePart {
    /// For what takes a move back: what the move had brought back.
    pub before: Vec<InPlaceChange>,
    pub moved: MoveChange,
    /// For what takes a move back: what the move had taken away.
    pub after: Vec<InPlaceChange>,
}

/// All cells stay in their places.
#[derive(Clone, Debug)]
pub enum InPlaceChange {
    Cells(CellChange),
    Objects(DocumentChanges),
}

impl From<CellChange> for InPlaceChange {
    fn from(cells: CellChange) -> Self {
        Self::Cells(cells)
    }
}

impl From<DocumentChanges> for InPlaceChange {
    fn from(changes: DocumentChanges) -> Self {
        Self::Objects(changes)
    }
}

impl From<InPlaceChange> for Change {
    fn from(change: InPlaceChange) -> Self {
        match change {
            InPlaceChange::Cells(cells) => Self::Cells(cells),
            InPlaceChange::Objects(changes) => Self::Document(changes),
        }
    }
}

impl InPlaceChange {
    pub(crate) const fn as_cells(&self) -> Option<&CellChange> {
        match self {
            Self::Cells(cells) => Some(cells),
            Self::Objects(_) => None,
        }
    }

    pub(crate) const fn as_objects(&self) -> Option<&DocumentChanges> {
        match self {
            Self::Cells(_) => None,
            Self::Objects(changes) => Some(changes),
        }
    }
}

impl EditPart {
    /// The changes of one edit. What stands beside a move belongs to it.
    #[must_use]
    pub fn of_edit(changes: impl IntoIterator<Item = Change>) -> Vec<Self> {
        let mut parts = Vec::new();
        let mut before = Vec::new();
        for change in changes {
            let in_place = match change {
                Change::Cells(cells) => InPlaceChange::Cells(cells),
                Change::Document(changes) => InPlaceChange::Objects(changes),
                Change::Move(moved) => {
                    parts.push(Self::Move(MovePart {
                        before: std::mem::take(&mut before),
                        moved,
                        after: Vec::new(),
                    }));
                    continue;
                }
            };
            match parts.last_mut() {
                Some(Self::Move(own)) => own.after.push(in_place),
                Some(Self::InPlace(_)) | None => before.push(in_place),
            }
        }

        if !before.is_empty() {
            parts.push(Self::InPlace(before));
        }
        parts
    }

    /// One after the other, as they are made.
    pub fn into_changes(self) -> impl Iterator<Item = Change> {
        let (before, moved, after) = match self {
            Self::InPlace(changes) => (changes, None, Vec::new()),
            Self::Move(MovePart {
                before,
                moved,
                after,
            }) => (before, Some(moved), after),
        };
        let first = before.into_iter().map(Change::from);
        first
            .chain(moved.map(Change::Move))
            .chain(after.into_iter().map(Change::from))
    }

    #[must_use]
    pub const fn moves_cells(&self) -> bool {
        matches!(self, Self::Move(_))
    }

    pub(crate) const fn moved(&self) -> Option<&MoveChange> {
        match self {
            Self::InPlace(_) => None,
            Self::Move(own) => Some(&own.moved),
        }
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        match self {
            Self::InPlace(changes) => changes.is_empty(),
            Self::Move(_) => false,
        }
    }

    pub fn in_place(&self) -> impl DoubleEndedIterator<Item = &InPlaceChange> {
        let [before, after] = self.around_move();
        before.iter().chain(after)
    }

    /// What stands before its move and after it. All of it is before when there is none.
    pub(crate) const fn around_move(&self) -> [&[InPlaceChange]; 2] {
        match self {
            Self::InPlace(changes) => [changes.as_slice(), &[]],
            Self::Move(own) => [own.before.as_slice(), own.after.as_slice()],
        }
    }

    pub(crate) fn in_place_lists(&mut self) -> impl Iterator<Item = &mut Vec<InPlaceChange>> {
        let (first, second) = match self {
            Self::InPlace(changes) => (changes, None),
            Self::Move(own) => (&mut own.before, Some(&mut own.after)),
        };
        std::iter::once(first).chain(second)
    }

    pub(crate) fn changes_object(&self, key: &ObjectKey) -> bool {
        let mut changes = self.in_place().filter_map(InPlaceChange::as_objects);
        changes.any(|own| {
            let mut patches = own.patches.iter();
            own.objects.get(key).is_some() || patches.any(|patch| patch.key() == *key)
        })
    }

    /// Somebody else has changed this object since, or only the `fields`. Returns whether the
    /// part changes them, too.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey, fields: Option<&ChangedFields>) -> bool {
        let mut is_in_it = false;
        for changes in self.in_place_lists() {
            changes.retain_mut(|change| match change {
                InPlaceChange::Cells(_) => true,
                InPlaceChange::Objects(changes) => {
                    is_in_it |= changes.leave_out(key, fields);
                    !changes.is_empty()
                }
            });
        }
        is_in_it
    }

    /// Of the cells, the styles and the order of a sort. Everything else is small.
    pub(crate) fn byte_length(&self) -> usize {
        let held = self.in_place().map(|change| {
            let of_cells = match change {
                InPlaceChange::Cells(cells) => cells.byte_length(),
                InPlaceChange::Objects(_) => 0,
            };
            size_of_val(change) + of_cells
        });
        let of_sort = match self {
            Self::Move(MovePart {
                moved: MoveChange::Permute(sort),
                ..
            }) => size_of_val(sort.order().as_slice()),
            Self::Move(_) | Self::InPlace(_) => 0,
        };
        size_of::<Self>() + held.sum::<usize>() + of_sort
    }
}
