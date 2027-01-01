//! What others have to make too.

use sheetwrite_document::{write_edit, EditKind, SentChanges, StyleTable};

/// An edit, an undo or a redo in the form that others read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentEdit {
    pub local_revision: u32,
    pub bytes: Vec<u8>,
}

/// The oldest first. They are written only when somebody asks for them.
#[derive(Debug, Default)]
pub(super) struct SentEdits(Vec<KeptEdit>);

#[derive(Debug)]
struct KeptEdit {
    kind: EditKind,
    local_revision: u32,
    changes: SentChanges,
}

impl SentEdits {
    pub(super) fn add(&mut self, kind: EditKind, local_revision: u32, changes: SentChanges) {
        self.0.push(KeptEdit {
            kind,
            local_revision,
            changes,
        });
    }

    pub(super) fn after(&self, local_revision: u32, styles: &StyleTable) -> Vec<SentEdit> {
        let later = self
            .0
            .iter()
            .skip_while(|own| own.local_revision <= local_revision);
        later
            .map(|own| SentEdit {
                local_revision: own.local_revision,
                bytes: write_edit(own.kind, &own.changes, styles),
            })
            .collect()
    }

    pub(super) fn forget(&mut self, until: u32) {
        self.0.retain(|own| own.local_revision > until);
    }
}
