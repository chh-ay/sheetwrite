//! What is left of changes when somebody else has changed the document since.

use super::moved_formulas::with_new_formulas;
use super::DocumentChanges;
use crate::formula::{FormulaSheetNames, NamedSheet};
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectChanges;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::sheet_settings::SettingsChange;
use crate::workbook_settings::WorkbookChange;

impl DocumentChanges {
    /// What is left for the workbook when the sheet is gone. The tabs are the caller's.
    pub(crate) fn without_sheet(&self, gone: Option<&SheetId>) -> Self {
        let mut left = self.clone();
        let Some(sheet_id) = gone else {
            return left;
        };

        let is_on_it =
            |scope: &ObjectScope| matches!(scope, ObjectScope::Sheet(own) if own == sheet_id);
        left.settings.retain(|(own, _)| own != sheet_id);
        left.objects.retain(|key, _| !is_on_it(&key.scope));
        left.patches.retain(|patch| !is_on_it(patch.scope()));
        left
    }

    /// With the formulas of its objects after a sheet got another name or was removed. A
    /// formula that would get too long keeps the earlier name, which means `#REF!`.
    pub(crate) fn after_name(
        mut self,
        sheet: NamedSheet<'_>,
        formulas: &dyn FormulaSheetNames,
    ) -> Self {
        let named = |object: &DocumentObject| {
            with_new_formulas(object, None, &mut |formula| {
                sheet.in_formula(formula.as_str(), formulas)
            })
        };

        let mut objects = ObjectChanges::default();
        for (key, object) in self.objects.iter() {
            let after = object.map(|own| named(own).unwrap_or_else(|| own.clone()));
            objects.push(key.clone(), after.map(SharedObject::from));
        }
        self.objects = objects;

        for patch in &mut self.patches {
            if let Some(whole) = named(patch.whole()) {
                *patch = patch.moved_to(whole);
            }
        }
        self
    }

    /// What somebody else set on the sheet stays theirs.
    pub(crate) fn leave_out_settings(&mut self, sheet_id: &SheetId, theirs: &SettingsChange) {
        let settings = std::mem::take(&mut self.settings).into_iter();
        let left = settings.filter_map(|(sheet, own)| {
            let rest = if sheet == *sheet_id {
                own.without_fields_of(theirs)?
            } else {
                own
            };
            Some((sheet, rest))
        });
        self.settings = left.collect();
    }

    pub(crate) fn leave_out_of_workbook(&mut self, theirs: &WorkbookChange) {
        let is_same_setting =
            |own: &WorkbookChange| std::mem::discriminant(own) == std::mem::discriminant(theirs);
        self.workbook.retain(|own| !is_same_setting(own));
    }
}
