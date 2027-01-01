use crate::areas::Areas;
use crate::formula::{Formula, FormulaChange};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::short_text::KeptText;
use crate::tabs::Tabs;

record! {
    /// Cells that only some people may edit. The host decides who, by the
    /// permission. It is not Excel's sheet protection.
    ProtectedRange {
        id: ObjectId = "id",
        areas: Areas = "areas",
        label: Option<KeptText> = "label",
        permission: Option<KeptText> = "permission",
        /// Closes only the cells for which it is true. It is written for the first
        /// cell of the first area, and says which rows or columns are done. Whoever may
        /// change one of the cells that it reads can open the others, so close all of these.
        locked_when: Option<Formula> = "lockedWhen",
    }
}

impl FollowsCells for ProtectedRange {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved
            .follow_protected(scope, &self.areas)
            .map(|areas| self.with_areas(areas))
    }

    /// It has no `rule_areas`, because it isn't cut up like a rule: a range keeps
    /// one name and one permission.
    fn with_formulas(&self, _areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self> {
        let locked_when = change(self.locked_when.as_ref()?);
        Some(self.with_lock(self.areas.clone(), locked_when))
    }
}

impl ProtectedRange {
    pub(crate) fn with_lock(&self, areas: Areas, locked_when: Formula) -> Self {
        Self {
            areas,
            locked_when: Some(locked_when),
            ..self.clone()
        }
    }

    fn with_areas(&self, areas: Areas) -> Self {
        Self {
            areas,
            ..self.clone()
        }
    }
}
