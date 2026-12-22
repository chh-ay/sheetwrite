use sheetwrite_base::{Area, CellPos};

use crate::item::{Item, ItemId};
use crate::record::{record, Input, Record};

/// More than one cell: Excel drops a merge that is down to a single one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeArea(Area);

impl MergeArea {
    #[must_use]
    pub fn new(area: Area) -> Option<Self> {
        (area.first() != area.last()).then_some(Self(area))
    }

    #[must_use]
    pub const fn area(self) -> Area {
        self.0
    }

    /// The cell whose content the merge shows.
    #[must_use]
    pub const fn first(self) -> CellPos {
        self.0.first()
    }
}

impl Record for MergeArea {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let area = Area::read(input);
        Self::new(area).unwrap_or_else(|| {
            input.refuse();
            Self(area)
        })
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }
}

record! {
    Merge {
        id: ItemId = "id",
        at: MergeArea = "at",
    }
}

impl Item for Merge {
    fn id(&self) -> &ItemId {
        &self.id
    }
}
