use crate::areas::Areas;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::short_text::ShortText;
use crate::tabs::Tabs;

record! {
    /// Cells that only some people may edit. The host decides who, by the
    /// permission. It is not Excel's sheet protection.
    ProtectedRange {
        id: ObjectId = "id",
        areas: Areas = "areas",
        label: Option<ShortText> = "label",
        permission: Option<ShortText> = "permission",
    }
}

impl FollowsCells for ProtectedRange {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        // It protects a place on the sheet, whichever row a sort puts there.
        if moved.is_sort() {
            return AfterMove::Same;
        }

        moved
            .follow_areas(scope, &self.areas)
            .map(|areas| self.with_areas(areas))
    }

    fn joined_with(&self, part: &Self) -> Option<Self> {
        let is_same = self.with_areas(part.areas.clone()) == *part;
        let areas = self.areas.joined_with(&part.areas)?;

        is_same.then(|| self.with_areas(areas))
    }
}

impl ProtectedRange {
    fn with_areas(&self, areas: Areas) -> Self {
        Self {
            areas,
            ..self.clone()
        }
    }
}
