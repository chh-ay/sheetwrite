use crate::record::{record, Fields, Input, ObjectWriter, Record};
use crate::sheet_protection::WorkbookProtection;

record! {
    /// What a workbook has once, besides its sheets and objects.
    #[derive(Default)]
    WorkbookSettings {
        protection: Option<WorkbookProtection> = "protection",
    }
}

/// One setting is one change, so that two people can change different ones at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkbookChange {
    Protection(Option<Box<WorkbookProtection>>),
}

impl WorkbookSettings {
    /// Returns the change that undoes this one; `None` when nothing is different.
    pub(crate) fn change(&mut self, change: WorkbookChange) -> Option<WorkbookChange> {
        match change {
            WorkbookChange::Protection(protection) => {
                let new = protection.map(|own| *own);
                (self.protection != new).then(|| {
                    let before = std::mem::replace(&mut self.protection, new);
                    WorkbookChange::Protection(before.map(Box::new))
                })
            }
        }
    }
}

const PROTECTION: &str = "protection";

/// An object with the one setting that changes. `null` takes a protection away.
impl Record for WorkbookChange {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &[PROTECTION]);
        Self::Protection(fields.field(PROTECTION))
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Protection(protection) => object.field_always(PROTECTION, protection),
        }
        object.close();
    }
}

#[cfg(test)]
mod tests;
