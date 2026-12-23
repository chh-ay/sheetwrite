//! Which names stand for more than one value, for the `@` that Excel shows before them.

use rustc_hash::FxHashMap;
use sheetwrite_base::sheet_name_key;

use super::{DefinedName, NameEntry, NameFacts};
use crate::calc::{workbook_name_key, Ast};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// What a name stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NameValues {
    /// One value, or the name isn't defined.
    #[default]
    One,
    /// Several cells, or a calculation that can give several values.
    Many,
    /// An array written out, such as `{1,2,3}`.
    ArrayConstant,
}

/// What every name stood for when this was made. Later changes of the names don't reach it.
#[derive(Debug, Default)]
pub(crate) struct NamesByValues {
    names: FxHashMap<String, ValuesByScope>,
    sheets: FxHashMap<String, SheetHandle>,
}

#[derive(Debug, Default)]
struct ValuesByScope {
    workbook: NameValues,
    /// The sheets on which the name stands for something of its own. The first entry of a sheet
    /// counts.
    sheets: Vec<(SheetHandle, NameValues)>,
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

/// The name and what it stands for, unless that is one value on every sheet.
fn several_values(entry: &NameEntry) -> Option<(String, ValuesByScope)> {
    let mut values = ValuesByScope::default();
    for (scope, definition) in &entry.definitions {
        if let Some(sheet) = scope {
            let own = values_of(definition, Some(*sheet));
            values.sheets.insert(0, (*sheet, own));
            continue;
        }

        values.workbook = values_of(definition, None);
        if let DefinedName::Formula(formula) = definition {
            let readers = formula.sheets_with_own_facts();
            let read_there = readers.map(|sheet| (sheet, values_of(definition, Some(sheet))));
            values.sheets.extend(read_there);
        }
    }

    let is_one = |values: NameValues| values == NameValues::One;
    let is_one_everywhere =
        is_one(values.workbook) && values.sheets.iter().all(|(_, own)| is_one(*own));
    (!is_one_everywhere).then(|| (workbook_name_key(&entry.spelling), values))
}

/// What a definition stands for as `sheet` reads it, or as the workbook does.
fn values_of(definition: &DefinedName, sheet: Option<SheetHandle>) -> NameValues {
    let is_many = match definition {
        DefinedName::Range(range) => {
            range.row_start != range.row_end || range.col_start != range.col_end
        }
        DefinedName::Formula(formula) => {
            if matches!(formula.expression, Ast::Array(_)) {
                return NameValues::ArrayConstant;
            }
            let facts = sheet.map_or(formula.facts, |reader| formula.facts_on(reader));
            facts.has(NameFacts::ARRAY)
        }
    };

    if is_many {
        NameValues::Many
    } else {
        NameValues::One
    }
}

impl NamesByValues {
    pub(crate) const fn on_sheet(&self, sheet: SheetHandle) -> NamesOnSheet<'_> {
        NamesOnSheet { names: self, sheet }
    }

    fn values(&self, name: &str, sheet: SheetHandle) -> NameValues {
        let Some(values) = self.names.get(&workbook_name_key(name)) else {
            return NameValues::One;
        };
        let mut own = values.sheets.iter();
        own.find(|(reader, _)| *reader == sheet)
            .map_or(values.workbook, |(_, own_values)| *own_values)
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
    /// What `operand` stands for if it is a name, with or without its sheet. Anything else is
    /// [`NameValues::One`].
    pub(crate) fn values(self, operand: &Ast) -> NameValues {
        if let Ast::Name(name) = operand {
            return self.names.values(name, self.sheet);
        }
        let Ast::Detached(reference) = operand else {
            return NameValues::One;
        };
        let Ast::Name(name) = &reference.target else {
            return NameValues::One;
        };

        let sheet_key = sheet_name_key(&reference.sheet.name);
        if let Some(sheet) = self.names.sheets.get(&sheet_key) {
            return self.names.values(name, *sheet);
        }
        // A name of a linked workbook is defined together with the workbook's own name.
        let written = reference.written_name();
        written.map_or(NameValues::One, |linked| {
            self.names.values(&linked, self.sheet)
        })
    }
}
