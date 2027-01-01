//! An edit as bytes: what a server stores and what other people receive.
//!
//! First the length of a JSON text, then the text, then the blocks of cells that it names,
//! each behind its length. So a server reads what an edit does without the engine.
//!
//! `kind` says how an edit is made, not that it was allowed: an undo may move cells that an
//! edit may not. So a server judges what an edit does, and lets nothing pass because it says
//! `undo`.

mod lines;
mod read;
pub(crate) mod write;

use sheetwrite_base::number_conversion::usize_from_u32;

use crate::change::Change;
use crate::edits::locks::allowed_change::AllowedChange;
use crate::moved_cells::MadeBy;
use crate::record::RecordError;
use crate::style::{Style, StyleId, StyleTable};

/// The number in an edit is the lowest one whose readers know everything in it. So a new kind
/// of change, a new field or a new version of a block needs a higher one, and only the edits
/// that have it get that number. An older reader then says that the program is too old, and
/// not that the edit is broken.
const FORMAT: u32 = 1;

/// Whoever receives an edit makes the whole of it as its maker did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Edit,
    Undo,
    Redo,
}

impl EditKind {
    /// `None` for an ordinary edit, which doesn't say so.
    const fn word(self) -> Option<&'static str> {
        match self {
            Self::Edit => None,
            Self::Undo => Some("undo"),
            Self::Redo => Some("redo"),
        }
    }

    const fn made_by(self) -> MadeBy {
        match self {
            Self::Edit => MadeBy::Peer,
            Self::Undo | Self::Redo => MadeBy::Undo,
        }
    }
}

/// Somebody's edit that the server has accepted, as it was read. Nobody gets its changes out
/// of it to make an edit past the locks.
#[derive(Clone, Debug)]
pub struct ConfirmedEdit {
    kind: EditKind,
    styles: Vec<Style>,
    /// A style in them is 0 for no format of its own, and `n` for the `n`th of `styles`.
    changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditReadError {
    /// The lengths in the bytes don't fit.
    Damaged,
    /// A newer version of the program wrote it.
    NewerFormat(u32),
    /// The edit can be read once the code for its objects is there.
    CodeNotLoaded,
    Invalid(RecordError),
}

impl ConfirmedEdit {
    #[must_use]
    pub const fn kind(&self) -> EditKind {
        self.kind
    }

    /// The changes for a workbook with these styles, which get the new ones.
    pub fn into_allowed(self, styles: &mut StyleTable) -> Vec<AllowedChange> {
        let listed = self.styles.into_iter().map(|own| styles.add(own));
        let ids: Vec<StyleId> = std::iter::once(StyleId::NOT_LISTED).chain(listed).collect();
        let made_by = self.kind.made_by();

        let changes = self.changes.into_iter();
        changes
            .map(|mut change| {
                if let Change::Cells(cells) = &mut change {
                    cells.change_styles(&mut |place| ids[usize_from_u32(place)].number());
                }
                AllowedChange::confirmed_as(change, made_by)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
