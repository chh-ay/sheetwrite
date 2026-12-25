use super::{DefinedName, Definition};
use crate::calc::{
    invalidate_sheet_refs, rename_sheet_refs, serialize, sheet_name_key, unlink_sheet_refs,
    unresolved_sheet_names, Ast, NameId, WrittenNames,
};
use crate::formula_rewrite::{write_references_as, Spelling};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// Returns whether it changed the tree.
type TreeRewrite<'a> = dyn Fn(&mut Ast) -> bool + 'a;

impl CellStore {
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

    /// Adds the names whose formula changed to `changed`. The definitions scoped to that sheet are
    /// already removed.
    pub(in crate::store) fn remove_sheet_from_named_formulas(
        &mut self,
        handle: SheetHandle,
        changed: &mut Vec<NameId>,
    ) {
        let rewritten =
            self.rewrite_named_formulas(Spelling::Typed, &|ast| invalidate_sheet_refs(ast, handle));
        changed.extend(rewritten);
    }

    /// Names that read cells of these linked sheets wait for them, as formulas do. Returns those
    /// names.
    pub(in crate::store) fn unlink_names(&mut self, gone: &[SheetHandle]) -> Vec<NameId> {
        let sheets = self.tabs.names();
        let mut changed = Vec::new();
        self.bindings
            .names
            .settled()
            .retain(&mut |id, _, definition| {
                let is_changed = match definition {
                    DefinedName::Formula(formula) => {
                        unlink_sheet_refs(&mut formula.ast, gone, sheets)
                    }
                    DefinedName::Range(range) if gone.contains(&range.sheet) => {
                        let name = std::mem::take(&mut range.name);
                        let on = range.sheet;
                        let mut cells = definition.tree().into_owned();
                        rename_sheet_refs(&mut cells, on, &sheets[on]);
                        unlink_sheet_refs(&mut cells, gone, sheets);
                        let waiting = Definition::parsed(name, serialize(&cells), cells);
                        *definition = DefinedName::Formula(Box::new(waiting));
                        true
                    }
                    DefinedName::Range(_) => false,
                };
                if is_changed {
                    changed.push(id);
                }
                true
            });

        changed
    }

    /// A formula such as `=Sheet2!Rate` binds once the workbook has the sheet. Returns whether
    /// there were any.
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
            let Ok(resolved) = self.resolve_sheets(ast) else {
                continue;
            };
            let bound = self.bind_qualified_names(resolved);

            if let Some(formula) = self.bindings.names.formula_at_position(at) {
                formula.ast = bound;
            }
            waiting.extend(NameId::at(at.0));
        }

        self.rebind_name_users(&waiting);
        !waiting.is_empty()
    }

    /// Returns the names of those it changed.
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
