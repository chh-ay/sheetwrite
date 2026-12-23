//! Which names stand for more than one value, for the `@` that Excel shows before them.

use rustc_hash::FxHashMap;
use sheetwrite_base::sheet_name_key;

use super::{DefinedName, NameEntry, NameFacts};
use crate::calc::{workbook_name_key, Ast};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// The names that stood for several values when this was made: several cells, an array, or a
/// calculation that can give one. Later changes of the names don't reach it.
#[derive(Debug, Default)]
pub(crate) struct NamesByValues {
    names: FxHashMap<String, SeveralByScope>,
    sheets: FxHashMap<String, SheetHandle>,
}

/// Where a name stands for several values.
#[derive(Debug, Default)]
struct SeveralByScope {
    in_workbook: bool,
    /// The sheets on which the name stands for something of its own. The first entry of a sheet
    /// counts.
    on_sheets: Vec<(SheetHandle, bool)>,
}

/// The names as a formula on one sheet reads them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NamesOnSheet<'a> {
    names: &'a NamesByValues,
    sheet: SheetHandle,
}

impl CellStore {
    pub(crate) fn names_by_values(&self) -> NamesByValues {
        let table = &self.bindings.names;
        let names: FxHashMap<_, _> = table.entries().iter().filter_map(several_values).collect();
        if names.is_empty() {
            return NamesByValues::default();
        }

        let sheets = SheetHandle::enumerate(self.tabs.names().iter())
            .filter(|(sheet, _)| self.is_live(*sheet))
            .map(|(sheet, name)| (sheet_name_key(name), sheet))
            .collect();
        NamesByValues { names, sheets }
    }
}

/// The name and where it stands for several values, unless that is nowhere.
fn several_values(entry: &NameEntry) -> Option<(String, SeveralByScope)> {
    let mut several = SeveralByScope::default();
    for (scope, definition) in &entry.definitions {
        if let Some(sheet) = scope {
            let own = is_for_several(definition, Some(*sheet));
            several.on_sheets.insert(0, (*sheet, own));
            continue;
        }

        several.in_workbook = is_for_several(definition, None);
        if let DefinedName::Formula(formula) = definition {
            let readers = formula.sheets_with_own_facts();
            let read_there = readers.map(|sheet| (sheet, is_for_several(definition, Some(sheet))));
            several.on_sheets.extend(read_there);
        }
    }

    let is_anywhere = several.in_workbook || several.on_sheets.iter().any(|(_, own)| *own);
    is_anywhere.then(|| (workbook_name_key(&entry.spelling), several))
}

/// Whether a definition stands for several values as `sheet` reads it, or as the workbook does.
fn is_for_several(definition: &DefinedName, sheet: Option<SheetHandle>) -> bool {
    match definition {
        DefinedName::Range(range) => {
            range.row_start != range.row_end || range.col_start != range.col_end
        }
        DefinedName::Formula(formula) => {
            let facts = sheet.map_or(formula.facts, |reader| formula.facts_on(reader));
            facts.has(NameFacts::ARRAY)
        }
    }
}

impl NamesByValues {
    pub(crate) const fn on_sheet(&self, sheet: SheetHandle) -> NamesOnSheet<'_> {
        NamesOnSheet { names: self, sheet }
    }

    fn stands_for_several_on(&self, sheet: SheetHandle, name: &str) -> bool {
        let Some(several) = self.names.get(&workbook_name_key(name)) else {
            return false;
        };
        let mut own = several.on_sheets.iter();
        own.find(|(reader, _)| *reader == sheet)
            .map_or(several.in_workbook, |(_, is_several)| *is_several)
    }
}

impl NamesOnSheet<'_> {
    pub(crate) const fn sheet(self) -> SheetHandle {
        self.sheet
    }

    /// Whether no name stands for more than one value.
    pub(crate) fn all_stand_for_one(self) -> bool {
        self.names.names.is_empty()
    }

    /// Whether `name`, written without a sheet, stands for several values.
    pub(crate) fn stands_for_several(self, name: &str) -> bool {
        self.names.stands_for_several_on(self.sheet, name)
    }

    /// Whether `operand` is a name with its sheet or workbook, for several values.
    pub(crate) fn qualified_stands_for_several(self, operand: &Ast) -> bool {
        let Ast::Detached(reference) = operand else {
            return false;
        };
        let Ast::Name(name) = &reference.target else {
            return false;
        };

        let sheet_key = sheet_name_key(&reference.sheet.name);
        if let Some(sheet) = self.names.sheets.get(&sheet_key) {
            return self.names.stands_for_several_on(*sheet, name);
        }
        // A name of a linked workbook is defined together with the workbook's own name.
        let written = reference.written_name();
        written.is_some_and(|linked| self.stands_for_several(&linked))
    }
}
