use super::*;
use crate::calc::WrittenTableRef;

impl CellStore {
    /// Gives what a table's name alone reads. The definition of a name, on no sheet, keeps its
    /// table references unbound until a cell reads it.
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

    /// Without a name, this is about the table that holds the cell `at`.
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

    /// A table edit changes how the formulas that use them read.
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
}
