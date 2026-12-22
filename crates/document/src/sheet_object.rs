use crate::change::SheetId;
use crate::link::Link;
use crate::merge::Merge;
use crate::moved_cells::{AfterMove, MovedCells};
use crate::note::Note;
use crate::protected_range::ProtectedRange;
use crate::sheet_object_id::SheetObjectId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SheetObjectType {
    Note,
    Link,
    Merge,
    ProtectedRange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetObject {
    Note(Note),
    Link(Link),
    Merge(Merge),
    ProtectedRange(ProtectedRange),
}

impl SheetObject {
    #[must_use]
    pub const fn object_type(&self) -> SheetObjectType {
        match self {
            Self::Note(_) => SheetObjectType::Note,
            Self::Link(_) => SheetObjectType::Link,
            Self::Merge(_) => SheetObjectType::Merge,
            Self::ProtectedRange(_) => SheetObjectType::ProtectedRange,
        }
    }

    #[must_use]
    pub const fn id(&self) -> &SheetObjectId {
        match self {
            Self::Note(note) => &note.id,
            Self::Link(link) => &link.id,
            Self::Merge(merge) => &merge.id,
            Self::ProtectedRange(range) => &range.id,
        }
    }

    pub(crate) fn set_id(&mut self, id: SheetObjectId) {
        match self {
            Self::Note(note) => note.id = id,
            Self::Link(link) => link.id = id,
            Self::Merge(merge) => merge.id = id,
            Self::ProtectedRange(range) => range.id = id,
        }
    }

    /// What the edit makes of this object, which is on the sheet `sheet_id`.
    pub(crate) fn after_move(&self, sheet_id: &SheetId, moved: &MovedCells<'_>) -> AfterMove<Self> {
        match self {
            Self::Note(note) => note.after_move(sheet_id, moved).map(Self::Note),
            Self::Link(link) => link.after_move(sheet_id, moved).map(Self::Link),
            Self::Merge(merge) => merge.after_move(sheet_id, moved).map(Self::Merge),
            Self::ProtectedRange(range) => {
                range.after_move(sheet_id, moved).map(Self::ProtectedRange)
            }
        }
    }

    /// The object that these two were before a cut took a part of it to
    /// another sheet; `None` when they are not two parts of one.
    pub(crate) fn joined_with(&self, part: &Self) -> Option<Self> {
        let mut whole = self.clone();
        let (areas, part_areas) = match (&mut whole, part) {
            (Self::Link(link), Self::Link(other)) => (&mut link.areas, &other.areas),
            (Self::ProtectedRange(range), Self::ProtectedRange(other)) => {
                (&mut range.areas, &other.areas)
            }
            _ => return None,
        };

        let joined = areas.joined_with(part_areas)?;

        // Equal but for the areas.
        areas.clone_from(part_areas);
        if whole != *part {
            return None;
        }

        match &mut whole {
            Self::Link(link) => link.areas = joined,
            Self::ProtectedRange(range) => range.areas = joined,
            Self::Note(_) | Self::Merge(_) => {}
        }

        Some(whole)
    }
}
