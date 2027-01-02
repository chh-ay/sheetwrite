use super::*;
use crate::calc::{lookup_func, rewrite_names, DetachedRef};
use sheetwrite_document::{RenamedName, SheetId};

impl CellStore {
    /// The name of a workbook table becomes a reference to that table, and a call of a name that
    /// holds a formula a call of that formula's value. LET and LAMBDA names stay, and so does a
    /// name on a sheet that the workbook misses. Each use's shape is left clear for
    /// [`shapes::mark`]. `reads_tables` is set when a name stands for a table.
    pub(in crate::store) fn bind_formula_names(
        &self,
        ast: Ast,
        formula_sheet: SheetHandle,
        reads_tables: &mut bool,
    ) -> Ast {
        let table = &self.bindings.names;
        bind_defined_names(ast, &mut |written| {
            let used = if let Some(reference) = written.on_sheet {
                self.name_on_sheet(reference, written.name)?
            } else if written.is_called {
                let id = table.id(&workbook_name_key(written.name))?;
                Some(NameUse::unqualified(id))
                    .filter(|&used| table.holds_formula(used, formula_sheet))?
            } else if let Some(whole) = self.whole_table(written.name, formula_sheet) {
                *reads_tables = true;
                return Some(whole);
            } else {
                let key = workbook_name_key(written.name);
                NameUse::unqualified(table.intern(key, written.name)?)
            };
            Some(Ast::DefinedName(used, false))
        })
    }

    /// Binds the names that a sheet or a linked workbook qualifies (`Sheet2!Rate`), so they follow
    /// that sheet as its cells do. The other names stay as written.
    pub(super) fn bind_qualified_names(&self, ast: Ast) -> Ast {
        bind_defined_names(ast, &mut |written| {
            let used = self.name_on_sheet(written.on_sheet?, written.name)?;
            Some(Ast::DefinedName(used, false))
        })
    }

    /// Returns `None` while neither a sheet of this workbook nor a linked workbook has it.
    fn name_on_sheet(&self, reference: &DetachedRef, name: &str) -> Option<NameUse> {
        let names = &self.bindings.names;
        let sheet_name = &reference.sheet.name;
        if sheet_name == WORKBOOK_QUALIFIER {
            return Some(NameUse {
                name: names.intern(workbook_name_key(name), name)?,
                sheet: SheetHandle::WORKBOOK,
            });
        }

        // A sheet of a linked workbook (`[Budget.xlsx]Annual`) is the link's.
        let own_sheet = (!is_external_sheet(sheet_name))
            .then(|| self.sheet_called(sheet_name))
            .flatten();
        if let Some(sheet) = own_sheet.filter(|&sheet| self.is_live(sheet)) {
            let id = names.intern(workbook_name_key(name), name)?;
            return Some(NameUse { name: id, sheet });
        }

        let key = workbook_name_key(&reference.written_name()?);
        let id = names.id(&key).filter(|_| names.defines(&key))?;
        Some(NameUse::unqualified(id))
    }

    /// Gives the formulas that use a changed name, also through other names, their reads and flags
    /// again. Trees hold only the names' ids, so few are parsed again: a formula that calls a
    /// changed name or holds one unbound, one that reads a name a new table took, and one with a
    /// LET, whose tree is resolved in place.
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
                let callable = |used: NameUse| self.bindings.names.holds_formula(used, sheet);
                let parse_again = match name_use(ast, &changed_names, &callable) {
                    ChangeEffect::None => continue,
                    ChangeEffect::Read => false,
                    ChangeEffect::Bound => true,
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

    /// Marks the uses of these names for as long as the formulas follow the tables of the same
    /// change, see [`marked`].
    pub(in crate::store) fn mark_names(&mut self, renamed: &[RenamedName], marked: &[RenamedName]) {
        let with_marks = self.users_rewritten(renamed, |forms, source, sheet| {
            forms.with_marks(source, Some(sheet), marked)
        });
        // A call of a name that isn't known leaves no entry by itself.
        for mark in marked {
            let key = workbook_name_key(&mark.old.name);
            self.bindings.names.settled().intern(key, &mark.old.name);
        }
        self.write_formulas_again(with_marks);
    }

    /// The formulas that use names of `renamed`, with their new texts. The names here have to be
    /// those from before.
    pub(super) fn formulas_with_new_names(
        &self,
        renamed: &[RenamedName],
    ) -> Vec<(FormulaId, String)> {
        self.users_rewritten(renamed, |forms, source, sheet| {
            forms.rewrite(source, Some(sheet))
        })
    }

    fn users_rewritten(
        &self,
        renamed: &[RenamedName],
        rewrite: impl Fn(RenamedNames<'_>, &str, SheetHandle) -> Option<String>,
    ) -> Vec<(FormulaId, String)> {
        if renamed.is_empty() {
            return Vec::new();
        }

        let names = &self.bindings.names;
        let spellings = renamed.iter().flat_map(|name| [&name.old, &name.new]);
        let keys = spellings.map(|spelling| workbook_name_key(&spelling.name));
        let ids: FxHashSet<NameId> = keys.filter_map(|key| names.id(&key)).collect();
        let old_names = ChangedNames {
            ids: &ids,
            tables: &FxHashSet::default(),
            table: names,
        };

        let forms = self.renamed_names(renamed);
        let sheets = SheetHandle::enumerate(self.sheets.iter());
        let live_sheets = sheets.filter(|(sheet, _)| self.is_live(*sheet));
        let users = live_sheets.flat_map(|(sheet, data)| {
            let family = name_users_family(&data.formulas, &self.formula_slots);
            family.into_iter().map(move |formula| (sheet, formula))
        });
        let rewritten = users.filter_map(|(sheet, formula)| {
            let entry = self.formula_slots.get(formula)?;
            let used = name_use(entry.ast.as_ref()?, &old_names, &|_| true);
            if matches!(used, ChangeEffect::None) {
                return None;
            }

            let source = entry.source(&self.written_names());
            Some((formula, rewrite(forms, &source, sheet)?))
        });
        rewritten.collect()
    }

    fn renamed_names<'a>(&'a self, renamed: &'a [RenamedName]) -> RenamedNames<'a> {
        RenamedNames::new(renamed, &self.tabs, self.custom_functions.as_deref())
    }

    /// The formula with the new names, and with what `follow_tables` makes of it.
    pub(in crate::store) fn with_renamed_names(
        &self,
        formula: &str,
        sheet_id: Option<&SheetId>,
        renamed: &[RenamedName],
        follow_tables: impl FnOnce(&str) -> String,
    ) -> String {
        let sheet = sheet_id.and_then(|own| self.tabs.with_id(own));
        let forms = self.renamed_names(renamed);
        forms.rewrite_around(formula, sheet, &marked(renamed), follow_tables)
    }

    /// A file's `_xlpm.rate+Rate` reads as `rate+[0]!Rate`. On a sheet with a `Rate` of its own,
    /// that one was meant. Its `_xludf.Sum(3)` reads as `[0]!Sum(3)`, and means the sheet's own
    /// `Sum` if the workbook has none. `None` when nothing changes.
    pub(crate) fn with_own_names_beside_variables(
        &self,
        formula: &str,
        sheet: SheetHandle,
    ) -> Option<String> {
        if !formula.contains(WORKBOOK_QUALIFIER) {
            return None;
        }

        rewrite_names(formula, &|used| {
            if used.sheet != Some(WORKBOOK_QUALIFIER) {
                return None;
            }

            let id = self.bindings.names.id(&workbook_name_key(used.name))?;
            let of_workbook = self.bindings.names.defined_at(None, id);
            let is_called = of_workbook.is_none() && lookup_func(used.name).is_some();
            if !used.is_variable(used.name) && !is_called {
                return None;
            }
            self.bindings.names.defined_at(Some(sheet), id)?;
            let sheet_name = self.tabs.names().get(sheet.index())?;
            let mut text = String::new();
            write_sheet_name(sheet_name, sheet_name_needs_quotes(sheet_name), &mut text);
            Some(format!("{text}!{}", used.name))
        })
    }

    pub(super) fn write_formulas_again(&mut self, rewritten: Vec<(FormulaId, String)>) {
        for (formula, text) in rewritten {
            if let Some(at) = self.formula_slots.location(formula) {
                let entry = self.parse_formula_entry(&text, at.sheet, at.row, at.column);
                self.replace_bound_formula(at, entry);
            }
        }
    }

    /// The formula is parsed again from its text when `parse_again`, else its tree is rebound in
    /// place.
    pub(in crate::store) fn rebound_entry(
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

    pub(in crate::store) fn bind_all_names(&mut self) {
        let table = self.bindings.names.settled();
        let all: Vec<NameId> = table.entries_with_ids().map(|(id, _)| id).collect();
        self.bind_names(&all);
    }

    /// Binds the names that use one of them too. A formula whose reads would pass
    /// [`EXPANSION_NODE_LIMIT`] nodes becomes `#NUM!`. Then the shapes of the names in each formula
    /// are marked ([`Self::mark_definition_shapes`]). Returns all of these names.
    pub(in crate::store) fn bind_names(&mut self, changed: &[NameId]) -> FxHashSet<NameId> {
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
