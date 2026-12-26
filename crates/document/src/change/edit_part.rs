//! An edit in parts, as it is made and as it is taken back.

use super::{CellChange, Change, MoveChange};
use crate::document::DocumentChanges;
use crate::object::change::ObjectKey;
use crate::undo_step::already_closed::AlreadyClosed;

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
        let before = before.into_iter().map(Change::from);
        before
            .chain(moved.map(Change::Move))
            .chain(after.into_iter().map(Change::from))
    }

    #[must_use]
    pub const fn moves_cells(&self) -> bool {
        matches!(self, Self::Move(_))
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        match self {
            Self::InPlace(changes) => changes.is_empty(),
            Self::Move(_) => false,
        }
    }

    pub(crate) fn in_place(&self) -> impl Iterator<Item = &InPlaceChange> {
        let (first, second) = match self {
            Self::InPlace(changes) => (changes.as_slice(), &[][..]),
            Self::Move(own) => (own.before.as_slice(), own.after.as_slice()),
        };
        first.iter().chain(second)
    }

    fn in_place_lists(&mut self) -> impl Iterator<Item = &mut Vec<InPlaceChange>> {
        let (first, second) = match self {
            Self::InPlace(changes) => (changes, None),
            Self::Move(own) => (&mut own.before, Some(&mut own.after)),
        };
        std::iter::once(first).chain(second)
    }

    /// Somebody else has changed this object since.
    fn leave_out(&mut self, key: &ObjectKey) {
        for changes in self.in_place_lists() {
            changes.retain_mut(|change| match change {
                InPlaceChange::Cells(_) => true,
                InPlaceChange::Objects(changes) => {
                    changes.objects.remove(key);
                    !changes.is_empty()
                }
            });
        }
    }

    /// Of the cells, the styles and the order of a sort. Everything else is small.
    fn byte_length(&self) -> usize {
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

/// What takes one part of an edit back.
#[derive(Clone, Debug)]
pub struct UndoPart {
    pub part: EditPart,
    /// What stopped it already, right after its part was made. Its cells are where they are
    /// when its turn comes.
    pub already_closed: AlreadyClosed,
}

impl From<EditPart> for UndoPart {
    fn from(part: EditPart) -> Self {
        Self {
            part,
            already_closed: AlreadyClosed::default(),
        }
    }
}

/// What takes an edit back, the last part first.
#[derive(Clone, Debug, Default)]
pub struct Undo {
    parts: Vec<UndoPart>,
    /// Every new edit asks it of all steps.
    byte_length: usize,
}

impl Undo {
    #[must_use]
    pub fn new(parts: Vec<UndoPart>) -> Self {
        let mut undo = Self {
            parts,
            byte_length: 0,
        };
        undo.count_bytes();
        undo
    }

    #[must_use]
    pub fn parts(&self) -> &[UndoPart] {
        &self.parts
    }

    /// About the memory that it takes.
    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.byte_length
    }

    /// Somebody else has changed this object since.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey) {
        for own in &mut self.parts {
            own.part.leave_out(key);
        }
        self.parts.retain(|own| !own.part.is_empty());
        self.count_bytes();
    }

    fn count_bytes(&mut self) {
        let lengths = self.parts.iter();
        let lengths = lengths.map(|own| own.part.byte_length() + own.already_closed.byte_length());
        self.byte_length = lengths.sum();
    }
}
