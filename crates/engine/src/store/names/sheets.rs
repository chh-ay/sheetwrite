//! Defined names follow a sheet that is added, gets another name or is removed.

use super::Definition;
use crate::calc::{
    invalidate_sheet_refs, rename_sheet_refs, sheet_name_key, unresolved_sheet_names, Ast, NameId,
    WrittenNames,
};
use crate::formula_rewrite::{write_references_as, Spelling};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// Changes a tree, and tells whether it did.
type TreeRewrite<'a> = dyn Fn(&mut Ast) -> bool + 'a;

impl CellStore {
    /// Follow the rename of the sheet `handle` from `old_name` to `name` in
    /// every named formula.
    pub(in crate::store) fn rename_sheet_in_named_formulas(
        &mut self,
        handle: SheetHandle,
        old_name: &str,
        name: &str,
    ) {
        let spelling = if sheet_name_key(old_name) == sheet_name_key(name) {
            Spelling::Current
        } else {
            Spelling::Typed
        };
        self.rewrite_named_formulas(spelling, &|ast| rename_sheet_refs(ast, handle, name));
    }

    /// Turn a removed sheet's references into `#REF!`, adding the names
    /// whose formula changed to `changed`. The definitions scoped to that
    /// sheet are already removed.
    pub(in crate::store) fn remove_sheet_from_named_formulas(
        &mut self,
        handle: SheetHandle,
        changed: &mut Vec<NameId>,
    ) {
        let rewritten =
            self.rewrite_named_formulas(Spelling::Typed, &|ast| invalidate_sheet_refs(ast, handle));
        changed.extend(rewritten);
    }

    /// Binds the names whose formula waits for the sheet `name`, which the
    /// workbook has now, as in `=Sheet2!Rate`. Whether there were any.
    pub(in crate::store) fn bind_names_awaiting_sheet(&mut self, name: &str) -> bool {
        let key = sheet_name_key(name);
        let awaits_sheet = |formula: &Definition| {
            let mut missing = Vec::new();
            unresolved_sheet_names(&formula.ast, &mut missing);
            missing.contains(&key)
        };
        let positions = self
            .bindings
            .names
            .settled()
            .formula_positions(awaits_sheet);

        let mut waiting = Vec::with_capacity(positions.len());
        for at in positions {
            let Some(formula) = self.bindings.names.formula_at_position(at) else {
                continue;
            };
            let ast = formula.ast.clone();
            let bound = self.bind_qualified_names(ast);

            if let Some(formula) = self.bindings.names.formula_at_position(at) {
                formula.ast = bound;
            }
            waiting.extend(NameId::at(at.0));
        }

        self.rebind_name_users(&waiting);
        !waiting.is_empty()
    }

    /// Runs `rewrite` on every named formula, and writes the text of those it
    /// changed. Returns their names.
    fn rewrite_named_formulas(
        &mut self,
        spelling: Spelling,
        rewrite: &TreeRewrite<'_>,
    ) -> Vec<NameId> {
        let mut changed = Vec::new();
        for at in self.bindings.names.formula_positions(|_| true) {
            let Some(formula) = self.bindings.names.formula_at_position(at) else {
                continue;
            };
            if !rewrite(&mut formula.ast) {
                continue;
            }

            // The text spells other names through the table that holds this one.
            let ast = std::mem::replace(&mut formula.ast, Ast::Missing);
            let source = std::mem::take(&mut formula.source);
            let names = WrittenNames {
                sheets: self.tabs.names(),
                tables: None,
                names: Some(&self.bindings.names),
            };
            let written = write_references_as(&source, &ast, &names, spelling);

            if let Some(rewritten) = self.bindings.names.formula_at_position(at) {
                rewritten.ast = ast;
                rewritten.source = written;
            }
            changed.extend(NameId::at(at.0));
        }

        changed
    }
}
