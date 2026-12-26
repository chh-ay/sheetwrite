//! What turns the document of one version of a workbook into that of another.

use super::Document;
use crate::object::change::ObjectChanges;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentDifference {
    pub has_other_tabs: bool,
    pub has_other_settings: bool,
    pub objects: ObjectChanges,
}

impl Document {
    /// From this document to `version`. The fields are named one by one, so that a new kind of
    /// content doesn't compile before it is compared.
    #[must_use]
    pub fn difference_to(&self, version: &Self) -> DocumentDifference {
        let Self {
            tabs,
            settings,
            objects,
            // An image is named by its content, and a picture that shows another one differs.
            images: _,
        } = self;

        DocumentDifference {
            has_other_tabs: *tabs != version.tabs,
            has_other_settings: *settings != version.settings,
            objects: objects.changes_to(&version.objects),
        }
    }
}
