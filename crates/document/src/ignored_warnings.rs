use sheetwrite_base::Area;

use crate::areas::Areas;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{choice, record, Choice};
use crate::tabs::Tabs;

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

    pub(crate) fn touches(&self, cells: Area) -> bool {
        let areas = self.areas.as_slice();
        areas.iter().any(|area| area.intersects(cells))
    }

    /// A cell with new content is checked again. `None` when no cell is left.
    pub(crate) fn after_writing(&self, written: &[Area]) -> Option<Self> {
        written
            .iter()
            .filter(|cells| self.touches(**cells))
            .try_fold(self.areas.clone(), |left, cells| left.without(*cells))
            .map(|left| self.with_areas(left))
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

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}

#[cfg(test)]
mod tests;
