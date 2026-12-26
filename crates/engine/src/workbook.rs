//! A workbook as everything outside the engine sees it.

use sheetwrite_document::{
    apply_edits, check_edits, ContentId, Edit, EditOptions, EditResult, ImageRefusal, NewIds,
    NewImage, Permissions,
};

use crate::shown_numbers::NumberFormatter;
use crate::store::edits::open_workbook::OpenWorkbook;
use crate::store::CellStore;

/// Whoever wants to change it says what they want, never which cells to write: locks,
/// validation rules and spills then hold for every edit. It can't undo one yet.
#[derive(Debug)]
pub struct Workbook {
    store: CellStore,
    /// Those of the person or the program that uses it.
    permissions: Permissions,
    numbers: NumberFormatter,
    new_ids: NewIds,
}

impl Workbook {
    #[must_use]
    pub fn new(store: CellStore, new_ids: NewIds) -> Self {
        Self {
            store,
            permissions: Permissions::default(),
            numbers: NumberFormatter::default(),
            new_ids,
        }
    }

    /// Makes all the edits, or none of them when one is refused.
    pub fn edit(&mut self, edits: Vec<Edit>, options: &EditOptions) -> EditResult {
        self.open(|workbook| apply_edits(edits, workbook, options))
    }

    /// Says what [`Self::edit`] would do. It takes `&mut self` because a lock can need a
    /// result that isn't calculated yet.
    pub fn check(&mut self, edits: Vec<Edit>, options: &EditOptions) -> EditResult {
        self.open(|workbook| check_edits(edits, workbook, options))
    }

    /// Gives the id by which a picture names the image. It is no edit: nobody sees the image
    /// before a picture shows it, and there is nothing to undo.
    pub fn add_image(&mut self, image: NewImage) -> Result<ContentId, ImageRefusal> {
        self.store.add_image(image)
    }

    fn open(&mut self, then: impl FnOnce(OpenWorkbook<'_>) -> EditResult) -> EditResult {
        let numbers = &self.numbers;
        let read_typing = |text: &str, cell_format: Option<&str>, locale: &str| {
            numbers.typed_input(text, cell_format, locale)
        };

        then(OpenWorkbook::new(
            &mut self.store,
            &self.permissions,
            &self.new_ids,
            &read_typing,
            &mut None,
        ))
    }

    #[must_use]
    pub const fn store(&self) -> &CellStore {
        &self.store
    }

    /// For the calls that change cells past [`Self::edit`]. Each of them goes when an
    /// edit replaces it, and this function with the last one.
    pub const fn store_for_old_calls(&mut self) -> &mut CellStore {
        &mut self.store
    }

    /// Frees it here, so that no other crate compiles the code for that again.
    #[inline(never)]
    pub fn free(self) {}
}
