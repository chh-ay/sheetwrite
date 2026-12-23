//! Binds the names in formulas: those of cells, and those of the names
//! themselves after some of them changed.

use super::*;

impl CellStore {
    /// Bind the defined names of a formula on `formula_sheet`: each name
    /// becomes its table id, the name of a workbook table becomes a reference
    /// to that table, and a call of a name that holds a formula becomes a
    /// call of that formula's value. LET and LAMBDA names stay. Each use's
    /// shape is left clear for [`shapes::mark`].
    /// `reads_tables` is set when a name stands for a table.
    pub(in crate::store) fn bind_formula_names(
        &self,
        ast: Ast,
        formula_sheet: SheetHandle,
        reads_tables: &mut bool,
    ) -> Ast {
        let table = &self.bindings.names;
        bind_defined_names(ast, &mut |name, call| {
            if let Some(id) = (!call).then(|| self.sheet_qualified_name(name)).flatten() {
                return Some(Ast::DefinedName(id, false));
            }
            if let Some(whole) = (!call)
                .then(|| self.whole_table(name, formula_sheet))
                .flatten()
            {
                *reads_tables = true;
                return Some(whole);
            }

            let key = workbook_name_key(name);
            if call {
                let id = table.id(&key)?;
                return table
                    .holds_formula(id, formula_sheet)
                    .then_some(Ast::DefinedName(id, false));
            }
            table
                .intern(key, name)
                .map(|id| Ast::DefinedName(id, false))
        })
    }

    /// The id of `text` when it is a name qualified by a live sheet of this
    /// workbook, as `Sheet2!Rate` or `'5 Day Roll'!RollLiquids` (the parser
    /// keeps the quotes); `None` for any other text, such as a name of a
    /// linked workbook.
    fn sheet_qualified_name(&self, text: &str) -> Option<NameId> {
        let (qualifier, name) = text.rsplit_once('!')?;
        let sheet_name = unquoted_sheet_name(qualifier);
        // A sheet of a linked workbook (`[Budget.xlsx]Annual`) is the link's.
        if is_external_sheet(&sheet_name) {
            return None;
        }
        let sheet = self.sheet_called(&sheet_name)?;
        if !self.is_live(sheet) {
            return None;
        }
        self.bindings
            .names
            .intern_qualified(sheet, workbook_name_key(name), name, text)
    }

    /// After the names in `changed` changed, give the formulas that use one, or
    /// a name whose formula uses one, their reads and flags again from their
    /// trees, which hold only the names' ids; the dependency index patches
    /// their reads and they recalculate. A formula whose tree a change does
    /// alter is parsed again from its text: one that calls a changed name or
    /// holds one unbound, one that reads a name a new table took, and one that
    /// reads a changed name and has a LET, whose tree is resolved in place.
    pub(in crate::store) fn rebind_name_users(&mut self, changed: &[NameId]) {
        if changed.is_empty() {
            return;
        }
        let ids = self.bind_names(changed);
        let changed_names = ChangedNames {
            ids: &ids,
            tables: &self.table_names_among(&ids),
            table: &self.bindings.names,
        };

        let mut users = Vec::new();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if !self.is_live(sheet) {
                continue;
            }
            let family = name_users_family(&data.formulas, &self.formula_slots);
            let asts = family.into_iter().filter_map(|formula| {
                let ast = self.formula_slots.get(formula)?.ast.as_ref()?;
                Some((formula, ast))
            });
            for (formula, ast) in asts {
                let callable = |id: NameId| self.bindings.names.holds_formula(id, sheet);
                let parse_again = match name_use(ast, &changed_names, &callable) {
                    NameUse::None => continue,
                    NameUse::Read => false,
                    NameUse::Bound => true,
                };
                users.push((formula, parse_again));
            }
        }

        for (formula, parse_again) in users {
            let Some(at) = self.formula_slots.location(formula) else {
                continue;
            };
            if let Some(entry) = self.rebound_entry(formula, at, parse_again) {
                self.replace_bound_formula(at, entry);
            }
        }
    }

    /// The entry of the formula `formula` at `at` with its names bound
    /// again: parsed again from its text when `parse_again`, else its tree
    /// rebound in place.
    fn rebound_entry(
        &mut self,
        formula: FormulaId,
        at: AbsCellKey,
        parse_again: bool,
    ) -> Option<FormulaEntry> {
        if parse_again {
            let source = self
                .formula_slots
                .get(formula)
                .map(|entry| entry.source(&self.written_names()).into_owned())?;
            return Some(self.parse_formula_entry(&source, at.sheet, at.row, at.column));
        }
        let names = NameScope::new(&self.bindings, at.sheet);
        self.formula_slots.get_mut(formula).and_then(|entry| {
            crate::eval::place::with_formula_origin((at.row, at.column), || entry.rebound(names))
        })
    }

    /// Bind the formulas of every name, as [`Self::bind_names`] does.
    pub(in crate::store) fn bind_all_names(&mut self) {
        let table = self.bindings.names.settled();
        let all: Vec<NameId> = table.entries_with_ids().map(|(id, _)| id).collect();
        self.bind_names(&all);
    }

    /// Bind the formulas of the names in `changed`, and of those that use one,
    /// again. A formula whose reads would pass [`EXPANSION_NODE_LIMIT`] nodes,
    /// counting each name it uses at that name's size, becomes `#NUM!`. Then
    /// the shapes of the names in each formula are marked
    /// ([`Self::mark_definition_shapes`]). Returns all of these names.
    pub(super) fn bind_names(&mut self, changed: &[NameId]) -> FxHashSet<NameId> {
        // A name in `changed` can use names it isn't linked with yet. It is
        // reached all the same, and only its own links can be out of date.
        let reached = self.bindings.names.settled().reached_from(changed);
        let bound = self.bound_formulas(&reached);

        let table = self.bindings.names.settled();
        for &id in changed {
            table.link(id);
        }
        for (at, expression) in bound {
            if let Some(formula) = table.formula_at_position(at) {
                set_bound_expression(formula, expression);
            }
        }

        let positions = order::bottom_up(table, &reached);
        size::measure(table, &positions);
        self.mark_definition_shapes(&positions);
        reached
    }

    /// The formulas of `names` from their text's trees: the names in them as
    /// ids, and the calls of names that hold a formula now as calls of it.
    fn bound_formulas(&self, names: &FxHashSet<NameId>) -> Vec<(FormulaPosition, Ast)> {
        let mut bound = Vec::new();
        for &id in names {
            let Some(entry) = self.bindings.names.entry(id) else {
                continue;
            };

            for (place, scope, formula) in entry.formulas() {
                let sheet = scope.unwrap_or(SheetHandle::NONE);
                // The bound tree is walked for its tables later.
                let mut expression =
                    self.bind_formula_names(formula.ast.clone(), sheet, &mut false);
                // A named LAMBDA reads its parameters from the call frame,
                // like one written in a formula.
                crate::eval::analysis::lambda::resolve_parameters(&mut expression);
                bound.push(((id.index(), place), expression));
            }
        }
        bound
    }
}
