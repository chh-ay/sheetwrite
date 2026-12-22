use sheetwrite_base::Area;

use crate::areas::Areas;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells};
use crate::record::{choice, record};

choice! {
    /// Excel's error checking rules, those too that only a file's list of
    /// ignored warnings names.
    WarningRule {
        ErrorValue = "errorValue",
        ShortYear = "shortYear",
        NumberAsText = "numberAsText",
        InconsistentFormula = "inconsistentFormula",
        OmittedCells = "omittedCells",
        EmptyReference = "emptyReference",
        UnlockedFormula = "unlockedFormula",
        InconsistentColumn = "inconsistentColumn",
        InvalidValue = "invalidValue",
    }
}

record! {
    /// Cells whose warning by one rule the user ignores. The rule's word is the
    /// id, so a sheet has one of these for each rule.
    IgnoredWarnings {
        id: ObjectId = "id",
        areas: Areas = "areas",
    }
}

impl IgnoredWarnings {
    #[must_use]
    pub fn rule(&self) -> Option<WarningRule> {
        WarningRule::from_word(self.id.as_str())
    }

    /// `None` when the warnings of `written` cells were not ignored. A cell with
    /// new content is checked again.
    pub(crate) fn after_writing(&self, written: &[Area]) -> Option<Option<Self>> {
        let is_touched = self
            .areas
            .as_slice()
            .iter()
            .any(|area| written.iter().any(|cells| cells.intersects(*area)));

        is_touched.then(|| {
            let rest = written
                .iter()
                .try_fold(self.areas.clone(), |areas, cells| areas.without(*cells));
            rest.map(|areas| self.with_areas(areas))
        })
    }

    fn with_areas(&self, areas: Areas) -> Self {
        Self {
            areas,
            ..self.clone()
        }
    }
}

impl FollowsCells for IgnoredWarnings {
    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved
            .follow_unmoved_content(scope, &self.areas)
            .map(|areas| self.with_areas(areas))
    }
}

#[cfg(test)]
mod tests;
