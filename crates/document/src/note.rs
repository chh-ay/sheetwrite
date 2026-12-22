use std::rc::Rc;

use sheetwrite_base::{Area, CellPos};

use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{record, write_string, Input, Record};
use crate::tabs::Tabs;
use crate::text_rules::is_within;

/// At least one character, because a cell whose note is empty has no note, and
/// at most as many as Excel lets a cell hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteText(Rc<str>);

impl NoteText {
    pub const UNITS_MAX: usize = 32_767;

    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let is_valid = !text.is_empty() && is_within(text, Self::UNITS_MAX);
        is_valid.then(|| Self(Rc::from(text)))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for NoteText {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::new(&text), || Self(Rc::from("")))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

record! {
    /// A cell has at most one.
    Note {
        id: ObjectId = "id",
        cell: CellPos = "cell",
        text: NoteText = "text",
        /// Shown all the time, not only under the pointer.
        is_shown: bool = "shown",
    }
}

impl FollowsCells for Note {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved
            .follow_whole(scope, Area::new(self.cell, self.cell))
            .map(|area| Self {
                cell: area.first(),
                ..self.clone()
            })
    }
}
