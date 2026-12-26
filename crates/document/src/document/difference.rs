//! What turns the document of one version of a workbook into that of another.

use super::Document;
use crate::edits::allowed_change::AllowedUndo;
use crate::edits::apply_restore::{DocumentDifference, NotRestored};

impl Document {
    /// What turns this document into `version`. Its fields are named one by one, so that a new
    /// kind of content doesn't compile before a restore knows it.
    #[must_use]
    pub fn difference_to(&self, version: &Self) -> DocumentDifference {
        let Self {
            tabs,
            settings,
            objects,
            // An image is named by its content, and a picture that shows another one differs.
            images: _,
        } = self;

        let mut not_restored = Vec::new();
        if *tabs != version.tabs {
            not_restored.push(NotRestored::Tabs);
        }
        if *settings != version.settings {
            not_restored.push(NotRestored::SheetSettings);
        }

        let changes = objects.changes_to(&version.objects);
        for (key, _) in changes.iter() {
            let object = NotRestored::Object(key.object_type);
            if !AllowedUndo::brings_back_kind(key.object_type) && !not_restored.contains(&object) {
                not_restored.push(object);
            }
        }
        DocumentDifference {
            changes: changes.into(),
            not_restored,
        }
    }
}
