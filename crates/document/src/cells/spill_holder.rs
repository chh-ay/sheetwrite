use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::record;
use crate::sheet::tabs::Tabs;

record! {
    /// The formula in the cell holds the cells it spills into, although another
    /// spill that wants them would come first. Two on one cell mean what one does,
    /// and one on a cell that doesn't spill means nothing.
    SpillHolder {
        id: ObjectId = "id",
        cell: CellPos = "cell",
    }
}

impl FollowsCells for SpillHolder {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved
            .follow_whole(scope, Area::new(self.cell, self.cell))
            .map(|area| Self {
                cell: area.first(),
                ..self.clone()
            })
    }
}
