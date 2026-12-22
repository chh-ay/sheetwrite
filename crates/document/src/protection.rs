use sheetwrite_base::Area;

use crate::item::{Item, ItemId};
use crate::record::{record, Input, Record};

/// At least one area: a protection without cells protects nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Areas(Vec<Area>);

impl Areas {
    #[must_use]
    pub fn new(areas: Vec<Area>) -> Option<Self> {
        (!areas.is_empty()).then_some(Self(areas))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Area] {
        &self.0
    }
}

impl Record for Areas {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let areas = Vec::read(input);
        if areas.is_empty() {
            input.refuse();
        }

        Self(areas)
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }
}

record! {
    /// Cells that only some people may edit. The host decides who, by the
    /// permission.
    Protection {
        id: ItemId = "id",
        at: Areas = "at",
        label: Option<String> = "label",
        permission: Option<String> = "permission",
    }
}

impl Item for Protection {
    fn id(&self) -> &ItemId {
        &self.id
    }
}
