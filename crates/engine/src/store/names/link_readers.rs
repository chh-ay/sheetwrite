//! What reads a linked workbook, also through a name.

use sheetwrite_base::{sheet_name_key, Area};

use super::uses::walk;
use super::*;

pub(in crate::store) struct LinkReaders {
    /// Each formula with the cells that it fills.
    pub(in crate::store) cells: Vec<(SheetHandle, Area)>,
    /// Names of this workbook, not those of the linked one.
    pub(in crate::store) names: Vec<String>,
}

impl CellStore {
    pub(in crate::store) fn readers_of_linked_workbook(&self, book: &str) -> LinkReaders {
        let linked = Linked {
            sheets: self.tabs.names(),
            sheet_key: sheet_name_key(&format!("[{book}]")),
            name_key: format!("[{book}]").to_uppercase(),
        };
        let names = linked.names_in(&self.bindings.names);

        let mut cells = Vec::new();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            for (cell, entry) in data.formulas.iter(&self.formula_slots) {
                let tree = entry.ast.as_ref();
                if !tree.is_some_and(|ast| linked.is_read_by(ast, &names)) {
                    continue;
                }

                let mut spills = data.spill.installed_ranges();
                let last = spills
                    .find(|range| range.anchor == cell)
                    .map_or(cell, |range| (range.row_end, range.col_end));
                cells.extend(area_between(cell, last).map(|area| (sheet, area)));
            }
        }

        let own = names
            .iter()
            .filter_map(|&id| self.bindings.names.entry(id))
            .filter(|entry| !linked.is_name(&entry.spelling));
        let mut own_names: Vec<_> = own.map(|entry| entry.spelling.to_string()).collect();
        own_names.sort_unstable();
        LinkReaders {
            cells,
            names: own_names,
        }
    }
}

struct Linked<'s> {
    sheets: &'s [String],
    /// The start of the key of each of its sheets.
    sheet_key: String,
    /// The start of what [`workbook_name_key`] gives for each of its names.
    name_key: String,
}

impl Linked<'_> {
    fn is_sheet(&self, name: &str) -> bool {
        sheet_name_key(name).starts_with(&self.sheet_key)
    }

    fn is_name(&self, written: &str) -> bool {
        workbook_name_key(written).starts_with(&self.name_key)
    }

    /// Those that read it, and its own.
    fn names_in(&self, table: &NameTable) -> FxHashSet<NameId> {
        let mut names = FxHashSet::default();
        loop {
            let before = names.len();
            for (id, entry) in table.entries_with_ids() {
                let mut definitions = entry.definitions.iter();
                let is_reader = self.is_name(&entry.spelling)
                    || definitions.any(|(_, own)| match own {
                        DefinedName::Formula(formula) => {
                            self.is_read_by(&formula.expression, &names)
                        }
                        DefinedName::Range(_) => self.is_read_by(&own.tree(), &names),
                    });
                if is_reader {
                    names.insert(id);
                }
            }

            // A name can read one that comes after it in the table.
            if names.len() == before {
                return names;
            }
        }
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is walked through its children"
    )]
    fn is_read_by(&self, ast: &Ast, names: &FxHashSet<NameId>) -> bool {
        let mut is_reader = false;
        walk(ast, &mut |node| {
            is_reader |= match node {
                Ast::AbsCell(sheet, ..) | Ast::AbsRange(sheet, ..) => self
                    .sheets
                    .get(sheet.handle.index())
                    .is_some_and(|name| self.is_sheet(name)),
                Ast::Detached(reference) => match reference.written_name() {
                    Some(written) => self.is_name(&written),
                    None => self.is_sheet(&reference.sheet.name),
                },
                Ast::DefinedName(used, _) => names.contains(&used.name),
                _ => false,
            };
        });

        is_reader
    }
}
