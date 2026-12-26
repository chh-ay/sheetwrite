use super::Definition;
use crate::calc::{sheet_name_key, unresolved_sheet_names, NameId};
use crate::store::CellStore;

impl CellStore {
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
            let bound = self.bind_qualified_names(ast);

            if let Some(formula) = self.bindings.names.formula_at_position(at) {
                formula.ast = bound;
            }
            waiting.extend(NameId::at(at.0));
        }

        self.rebind_name_users(&waiting);
        !waiting.is_empty()
    }
}
