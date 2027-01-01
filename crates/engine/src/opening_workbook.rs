//! A workbook on its way in from a file, before anybody can edit it.

use sheetwrite_document::{DocumentChanges, DocumentRefusal, MadeBy, Opening};

use crate::store::tables::WithoutTable;
use crate::store::CellStore;
use crate::workbook::Workbook;

/// No edit can reach it, and only [`Self::finish`] makes a [`Workbook`] of it. What it takes in is
/// no step that somebody could undo.
#[derive(Debug)]
pub struct OpeningWorkbook {
    store: CellStore,
}

impl OpeningWorkbook {
    /// `store` holds the cells of all sheets, with the numbers of their styles.
    #[must_use]
    pub const fn new(store: CellStore) -> Self {
        Self { store }
    }

    /// Takes in what a file has besides its cells, such as the protection of a sheet.
    ///
    /// # Errors
    ///
    /// Why the document can't hold it. There is no workbook then.
    pub fn with_document(mut self, changes: DocumentChanges) -> Result<Self, DocumentRefusal> {
        self.store
            .change_document(changes, MadeBy::ThisPerson, WithoutTable::ItsCells)?;
        Ok(self)
    }

    #[must_use]
    pub fn finish(self, opening: Opening) -> Workbook {
        Workbook::new(self.store, opening)
    }
}
