//! An edit as text: what the server stores and what other people receive.

mod cells;
mod lines;
mod read;
pub(crate) mod write;

use crate::change::Change;
use crate::edits::allowed_change::AllowedChange;
use crate::record::RecordError;
use crate::style::{Style, StyleId, StyleTable};

/// Raise it when an older reader would understand an edit wrongly.
const FORMAT: u32 = 1;

/// Somebody's edit that the server has accepted, as it was read. Nobody gets its changes
/// out of it to make an edit past the locks.
#[derive(Clone, Debug)]
pub struct ConfirmedEdit {
    /// `None` for cells without a format of their own.
    styles: Vec<Option<Style>>,
    /// Their styles are places in `styles`.
    changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditReadError {
    TooLong {
        bytes_max: usize,
    },
    /// A newer version of the program wrote it.
    NewerFormat(u32),
    Invalid(RecordError),
}

impl ConfirmedEdit {
    /// The changes for a workbook with these styles, which get the new ones.
    pub fn into_allowed(self, styles: &mut StyleTable) -> Vec<AllowedChange> {
        let numbers: Vec<u32> = self
            .styles
            .into_iter()
            .map(|format| {
                format
                    .map_or(StyleId::NOT_LISTED, |own| styles.add(own))
                    .number()
            })
            .collect();

        let changes = self.changes.into_iter();
        changes
            .map(|mut change| {
                change.renumber_styles(&numbers);
                AllowedChange::confirmed(change)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
