//! Edits after which a link or a rule is on fewer cells.

use sheetwrite_base::Area;

use crate::edits::locks::allowed_change::{AllowedChange, AskedCells};
use crate::edits::plan::Planner;
use crate::edits::problems::object_problem;
use crate::edits::target::Refusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::sheet_area::SheetArea;

impl Planner<'_> {
    /// Takes the cells from every object of the type that loses them. All cells of an edit
    /// go in one call: each call starts from the objects as they were before the edit.
    /// Returns whether one had them.
    pub(super) fn take_cells(
        &mut self,
        taken: &[AskedCells<'_>],
        object_type: ObjectType,
        loses_them: impl Fn(&DocumentObject, &SheetArea) -> bool,
    ) -> Result<bool, Refusal> {
        let Some(first) = taken.first() else {
            return Ok(false);
        };
        let sheet_id = &first.cells().sheet_id;
        let areas: Vec<Area> = taken.iter().map(|asked| asked.cells().area).collect();
        let mut has_taken = false;

        for before in self.workbook.objects_on(sheet_id, object_type, &areas) {
            let lost: Vec<AskedCells<'_>> = taken
                .iter()
                .copied()
                .filter(|asked| loses_them(&before, asked.cells()))
                .collect();
            if lost.is_empty() {
                continue;
            }

            let formulas = self.workbook.formula_references();
            let change = AllowedChange::without_cells(before, &lost, formulas)
                .map_err(|refusal| Box::new(object_problem(&refusal)))?;
            has_taken |= change.is_some();
            self.list.changes.extend(change);
        }

        Ok(has_taken)
    }
}
