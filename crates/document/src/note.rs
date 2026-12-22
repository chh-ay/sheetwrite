use sheetwrite_base::{Area, CellPos};

use crate::change::SheetId;
use crate::moved_cells::{AfterMove, MovedCells};
use crate::record::{record, write_string, Input, Record};
use crate::sheet_object_id::SheetObjectId;

/// At least one character: a cell whose note is empty has no note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteText(Box<str>);

impl NoteText {
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self(Box::from(text)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for NoteText {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(&input.string()).unwrap_or_else(|| {
            input.refuse();
            Self(Box::from("refused"))
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

record! {
    /// A cell has at most one.
    Note {
        id: SheetObjectId = "id",
        cell: CellPos = "cell",
        text: NoteText = "text",
        /// Shown all the time, not only under the pointer.
        is_shown: bool = "shown",
    }
}

impl Note {
    pub(crate) fn after_move(&self, sheet_id: &SheetId, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved
            .follow_whole(sheet_id, Area::new(self.cell, self.cell))
            .map(|area| Self {
                cell: area.first(),
                ..self.clone()
            })
    }
}
