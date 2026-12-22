use sheetwrite_base::{Area, CellPos};

use crate::change::SheetId;
use crate::moved_cells::{AfterMove, MovedCells};
use crate::record::{record, Input, Record};
use crate::sheet_object_id::SheetObjectId;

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
        id: SheetObjectId = "id",
        area: MergeArea = "area",
    }
}

impl Merge {
    pub(crate) fn after_move(&self, sheet_id: &SheetId, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let with_area = |area| {
            Some(Self {
                area: MergeArea::new(area)?,
                ..self.clone()
            })
        };

        match moved.follow_whole(sheet_id, self.area.area()) {
            AfterMove::Same => AfterMove::Same,
            AfterMove::Changed {
                on_own_sheet,
                on_target_sheet,
            } => AfterMove::Changed {
                on_own_sheet: on_own_sheet.and_then(with_area),
                on_target_sheet: on_target_sheet.and_then(with_area),
            },
            AfterMove::Refused => AfterMove::Refused,
        }
    }
}
