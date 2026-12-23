//! Defined names and workbook tables: a table's name read as a name, and the
//! named formulas that follow a change to a table.

use super::*;
use crate::calc::{rename_table_refs, same_name, WrittenTableRef};
use crate::tables::Table;

/// Point each name `old` of `ast` at the table `name`, which it was the name
/// of; whether there was one.
fn rename_whole_table(ast: &mut Ast, old: &str, name: &str) -> bool {
    let mut names_table = false;
    let written = std::mem::replace(ast, Ast::Missing);
    *ast = bind_defined_names(written, &mut |used| {
        if used.is_called || used.on_sheet.is_some() || !same_name(used.name, old) {
            return None;
        }
        names_table = true;
        let whole = WrittenTableRef::whole(Cow::Borrowed(name));
        Some(Ast::UnresolvedStructured(Box::new(whole.into_owned())))
    });
    names_table
}

impl CellStore {
    /// The data of the workbook table `name`, which its name alone reads, for
    /// a formula on `formula_sheet`. The definition of a name, on no sheet,
    /// keeps its table references unbound until a cell reads it.
    pub(super) fn whole_table(&self, name: &str, formula_sheet: SheetHandle) -> Option<Ast> {
        self.bindings.tables.named(name)?;
        let written = WrittenTableRef::whole(Cow::Borrowed(name));
        if formula_sheet.is_none() {
            return Some(Ast::UnresolvedStructured(Box::new(written.into_owned())));
        }
        // The rows of a whole table don't depend on the formula's own row.
        let anywhere = AbsCellKey {
            sheet: formula_sheet,
            row: 0,
            column: 0,
        };
        self.bindings
            .tables
            .bind(&written, anywhere)
            .map(Ast::Structured)
    }

    /// Whether the table `name`, or without a name the one that holds the cell `at`, has more than
    /// one data row.
    pub(crate) fn has_several_rows(&self, name: Option<&str>, at: AbsCellKey) -> bool {
        let tables = &self.bindings.tables;
        let found = match name {
            Some(written) => tables.named(written),
            None => tables.iter().find(|(_, table)| table.contains(at)),
        };
        let rows = found.and_then(|(_, table)| table.body_rows());
        rows.is_some_and(|(first, last)| first < last)
    }

    /// Those of `ids` that are a table's name now.
    pub(super) fn table_names_among(&self, ids: &FxHashSet<NameId>) -> FxHashSet<NameId> {
        let Bindings { names, tables } = &self.bindings;
        let names_table = |id: &NameId| {
            names
                .entry(*id)
                .is_some_and(|entry| tables.named(&entry.spelling).is_some())
        };
        ids.iter().copied().filter(names_table).collect()
    }

    /// Add to `changed` the names whose formula has a table reference: a
    /// table edit changes how the formulas that use them read.
    pub(in crate::store) fn add_names_over_tables(&self, changed: &mut Vec<NameId>) {
        for (id, entry) in self.bindings.names.entries_with_ids() {
            let mut uses_table = false;
            for (_, _, formula) in entry.formulas() {
                for_each_table_ref(&formula.expression, &mut |_| uses_table = true);
            }
            if uses_table {
                changed.push(id);
            }
        }
    }

    /// Follow the rename of a table or of its columns in every named formula:
    /// the table in `slot` was `previous`.
    pub(in crate::store) fn rename_table_in_named_formulas(&mut self, slot: u16, previous: &Table) {
        let Bindings { names, tables } = &mut self.bindings;
        let Some(table) = tables.get(slot) else {
            return;
        };
        let renamed_columns: Vec<(&str, &str)> = previous
            .columns
            .iter()
            .filter_map(|old| {
                let column = table.columns.iter().find(|column| column.id == old.id)?;
                (column.name != old.name).then_some((old.name.as_str(), column.name.as_str()))
            })
            .collect();
        let is_renamed = previous.name != table.name;
        if !is_renamed && renamed_columns.is_empty() {
            return;
        }

        let new_column = |written: &str| {
            renamed_columns
                .iter()
                .find(|(old, _)| same_name(old, written))
                .map(|&(_, name)| name)
        };
        for formula in names
            .entries_mut()
            .iter_mut()
            .flat_map(NameEntry::formulas_mut)
        {
            formula.rewrite(self.tabs.names(), |ast| {
                let renames = (previous.name.as_str(), table.name.as_str());
                let names_table = is_renamed && rename_whole_table(ast, renames.0, renames.1);
                names_table | rename_table_refs(ast, renames, &new_column)
            });
        }
    }
}
