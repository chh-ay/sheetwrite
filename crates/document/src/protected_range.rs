use crate::areas::Areas;
use crate::change::SheetId;
use crate::moved_cells::{AfterMove, MovedCells};
use crate::record::record;
use crate::sheet_object_id::SheetObjectId;

record! {
    /// Cells that only some people may edit. The host decides who, by the
    /// permission. It is not Excel's sheet protection.
    ProtectedRange {
        id: SheetObjectId = "id",
        areas: Areas = "areas",
        label: Option<String> = "label",
        permission: Option<String> = "permission",
    }
}

impl ProtectedRange {
    pub(crate) fn after_move(&self, sheet_id: &SheetId, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved.follow_areas(sheet_id, &self.areas).map(|areas| Self {
            areas,
            ..self.clone()
        })
    }
}
