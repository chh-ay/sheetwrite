//! What takes an edit back.

use super::already_closed::AlreadyClosed;
use crate::change::edit_part::EditPart;
use crate::object::change::ObjectKey;
use crate::record::ChangedFields;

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
