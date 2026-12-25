//! Edits after which a link or a rule is on fewer cells.

use sheetwrite_base::Area;

use crate::document::without_cells::{without_cells, WithoutCells};
use crate::edits::allowed_change::{AllowedChange, AskedCells, EditedObject};
use crate::edits::plan::Planner;
use crate::edits::problems::object_problem;
use crate::edits::target::Refusal;
use crate::ids::ObjectScope;
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;

impl Planner<'_> {
    /// Takes the cells from every object of the type, except from those that keep them.
    /// Returns whether one had them.
    pub(super) fn take_cells(
        &mut self,
        taken: &[AskedCells<'_>],
        object_type: ObjectType,
        keeps_them: impl Fn(&DocumentObject) -> bool,
    ) -> Result<bool, Refusal> {
        let Some(first) = taken.first() else {
            return Ok(false);
        };
        let sheet_id = &first.cells().sheet_id;
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let areas: Vec<Area> = taken.iter().map(|cells| cells.cells().area).collect();
        let mut has_taken = false;

        for before in self.workbook.objects_on(sheet_id, object_type, &areas) {
            if keeps_them(&before) {
                continue;
            }

            let key = ObjectKey::of(&before, &scope);
            let formulas = self.workbook.formula_references();
            let left = without_cells(&before, &areas, &key, formulas)
                .map_err(|refusal| Box::new(object_problem(&refusal)))?;
            let edited = match left {
                WithoutCells::Same => None,
                WithoutCells::Gone => Some(EditedObject::Removed(before)),
                WithoutCells::Smaller(rest) => {
                    ObjectPatch::between(scope.clone(), &before, rest.into())
                        .map(|patch| EditedObject::Changed { before, patch })
                }
            };
            if let Some(object) = edited {
                has_taken = true;
                self.list
                    .changes
                    .push(AllowedChange::object_without(object, first));
            }
        }

        Ok(has_taken)
    }
}
