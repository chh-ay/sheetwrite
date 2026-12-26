use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MoveRefusal;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::{record, Input, Record};
use crate::sheet::tabs::Tabs;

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
        input.checked(Self::new(area), || Self(area))
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }
}

record! {
    Merge {
        id: ObjectId = "id",
        area: MergeArea = "area",
    }
}

impl FollowsCells for Merge {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let with_area = |area| {
            Some(Self {
                area: MergeArea::new(area)?,
                ..self.clone()
            })
        };

        match moved.follow_whole(scope, self.area.area()) {
            AfterMove::Same => AfterMove::Same,
            AfterMove::Changed {
                on_own_sheet,
                on_target_sheet,
            } => AfterMove::Changed {
                on_own_sheet: on_own_sheet.and_then(with_area),
                on_target_sheet: on_target_sheet.and_then(with_area),
            },
            AfterMove::Refused(MoveRefusal::Torn) if moved.takes_apart(self.area.area()) => {
                AfterMove::Changed {
                    on_own_sheet: None,
                    on_target_sheet: None,
                }
            }
            AfterMove::Refused(refusal) => AfterMove::Refused(refusal),
        }
    }
}
