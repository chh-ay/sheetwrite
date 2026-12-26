use crate::areas::Areas;
use crate::formula::{Formula, FormulaChange};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, OwnFormulas, WithoutMissingSheets};
use crate::record::record;
use crate::short_text::KeptText;
use crate::tabs::Tabs;

record! {
    /// Cells that only people with its permission may edit. It is not Excel's
    /// sheet protection.
    ProtectedRange changed by field {
        id: ObjectId = "id",
        areas: Areas = "areas",
        label: Option<KeptText> = "label",
        /// Without one, everyone may change or remove the range, and its cells stay closed
        /// until then: it guards against mistakes, not against people.
        permission: Option<KeptText> = "permission",
        /// Closes only the cells for which it is true. It is written for the first
        /// cell of the first area, and says which rows or columns are done.
        locked_when: Option<Formula> = "lockedWhen",
    }
}

impl FollowsCells for ProtectedRange {
    const PLACE_FIELDS: &'static [&'static str] = &["areas"];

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

impl OwnFormulas for ProtectedRange {
    const CHANGED_TOGETHER: &'static [&'static str] = &["areas", "lockedWhen"];

    fn rule_areas(&self) -> Option<&Areas> {
        None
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
