use std::rc::Rc;

use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::{record, write_string, Input, Record};
use crate::sheet::tabs::Tabs;

/// At least one character, because a cell whose note is empty has no note. A file
/// can have a longer one than Excel's 32,767 characters; an edit can't make one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteText(Rc<str>);

impl NoteText {
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self(Rc::from(text)))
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
