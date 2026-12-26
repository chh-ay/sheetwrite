//! What takes an edit back.

use super::already_closed::AlreadyClosed;
use crate::change::edit_part::EditPart;
use crate::change::edit_part::InPlaceChange;
use crate::change::CellChange;
use crate::document::DocumentChanges;
use crate::object::change::ObjectKey;
use crate::object_type::ObjectType;
use crate::record::ChangedFields;
use crate::sheet_area::SheetArea;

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

/// What an edit changed, for a host that takes over only the content of cells.
#[derive(Clone, Debug, Default)]
pub struct ChangedCells {
    /// Where the edit wrote or cleared content. Some of the cells can hold the same as before.
    pub areas: Vec<SheetArea>,
    /// Whether formats, the places of cells, settings or objects changed as well.
    pub has_more: bool,
}

impl ChangedCells {
    fn take_in(&mut self, change: &InPlaceChange) {
        match change {
            InPlaceChange::Cells(CellChange::Styles { .. }) => self.has_more = true,
            InPlaceChange::Cells(cells) => {
                self.has_more |= cells.has_styles();
                let areas = cells.written_areas().into_iter();
                self.areas.extend(areas.map(|area| SheetArea {
                    sheet_id: cells.sheet_id().clone(),
                    area,
                }));
            }
            InPlaceChange::Objects(changes) => self.has_more |= !is_marks_of_spills(changes),
        }
    }
}

/// The engine sets them by itself for a formula that waits for room.
fn is_marks_of_spills(changes: &DocumentChanges) -> bool {
    let DocumentChanges {
        tabs,
        settings,
        objects,
        patches,
    } = changes;
    let is_mark = |key: &ObjectKey| key.object_type == ObjectType::SpillHolder;
    tabs.is_empty()
        && settings.is_empty()
        && patches.is_empty()
        && objects.iter().all(|(key, _)| is_mark(key))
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

    /// Those of the edit that this takes back.
    #[must_use]
    pub fn changed_cells(&self) -> ChangedCells {
        let mut edited = ChangedCells::default();
        for own in &self.parts {
            edited.has_more |= own.part.moves_cells();
            for change in own.part.in_place() {
                edited.take_in(change);
            }
        }

        edited
    }

    /// About the memory that it takes.
    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.byte_length
    }

    /// Somebody else has changed this object since, or only the `fields`.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey, fields: Option<&ChangedFields>) {
        for own in &mut self.parts {
            own.part.leave_out_of_objects(|changes| match fields {
                Some(some) => changes.leave_out_fields(key, some),
                None => changes.leave_out(key),
            });
        }
        self.parts.retain(|own| !own.part.is_empty());
        self.count_bytes();
    }

    fn count_bytes(&mut self) {
        let parts = self.parts.iter();
        self.byte_length = parts
            .map(|own| own.part.byte_length() + own.already_closed.byte_length())
            .sum();
    }
}
