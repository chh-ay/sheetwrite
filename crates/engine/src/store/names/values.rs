//! What the names of a workbook stand for, one value or several, for the `@` that Excel shows
//! before them.

use rustc_hash::FxHashMap;
use sheetwrite_base::sheet_name_key;

use super::{DefinedName, NameEntry, NameFacts};
use crate::calc::{workbook_name_key, Ast};
use crate::eval::{gives_several, written_extent, Shapes};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// What a name stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NameValues {
    One,
    /// Several cells of one row or column, where `INDEX(Prices,2)` is one cell.
    Line,
    /// Any other cells, an array, or a calculation that can give several values.
    Several,
}

impl NameValues {
    const fn of_cells((rows, columns): (u32, u32)) -> Self {
        match (rows, columns) {
            (1, 1) => Self::One,
            (1, _) | (_, 1) => Self::Line,
            _ => Self::Several,
        }
    }
}

/// What every name stood for when this was made. Later changes of the names don't reach it.
#[derive(Debug, Default)]
pub(crate) struct NamesByValues {
    names: FxHashMap<String, ValuesByScope>,
    sheets: FxHashMap<String, SheetHandle>,
}

/// What a name stands for, by where it is read.
#[derive(Debug, Default)]
struct ValuesByScope {
    /// `None` for a name that only sheets define.
    workbook: Option<NameValues>,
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
        let entries = self.bindings.names.entries();
        if entries.is_empty() {
            return NamesByValues::default();
        }

        let names = entries.iter().map(|entry| {
            let key = workbook_name_key(&entry.spelling);
            (key, self.values_by_scope(entry))
        });
        let sheets = SheetHandle::enumerate(self.tabs.names().iter())
            .filter(|(sheet, _)| self.is_live(*sheet))
            .map(|(sheet, name)| (sheet_name_key(name), sheet));
        NamesByValues {
            names: names.collect(),
            sheets: sheets.collect(),
        }
    }

    fn values_by_scope(&self, entry: &NameEntry) -> ValuesByScope {
        let mut values = ValuesByScope::default();
        for (scope, definition) in &entry.definitions {
            if let Some(sheet) = scope {
                let own = self.values_of(definition, Some(*sheet));
                values.sheets.insert(0, (*sheet, own));
                continue;
            }

            values.workbook = Some(self.values_of(definition, None));
            if let DefinedName::Formula(formula) = definition {
                let readers = formula.sheets_with_own_facts();
                let read_there =
                    readers.map(|sheet| (sheet, self.values_of(definition, Some(sheet))));
                values.sheets.extend(read_there);
            }
        }
        values
    }

    /// What a definition stands for as `sheet` reads it, or as the workbook does.
    fn values_of(&self, definition: &DefinedName, sheet: Option<SheetHandle>) -> NameValues {
        match definition {
            DefinedName::Range(range) => {
                let rows = range.row_end - range.row_start + 1;
                NameValues::of_cells((rows, range.col_end - range.col_start + 1))
            }
            DefinedName::Formula(formula) => {
                if let Some(extent) = written_extent(&formula.expression) {
                    return NameValues::of_cells(extent);
                }
                let facts = sheet.map_or(formula.facts, |reader| formula.facts_on(reader));
                let reader = sheet.unwrap_or(SheetHandle::from_raw(0));
                let shapes = Shapes::top(self.name_scope(reader));
                if facts.has(NameFacts::ARRAY) || gives_several(&formula.expression, shapes) {
                    NameValues::Several
                } else {
                    NameValues::One
                }
            }
        }
    }
}

impl NamesByValues {
    pub(crate) const fn on_sheet(&self, sheet: SheetHandle) -> NamesOnSheet<'_> {
        NamesOnSheet { names: self, sheet }
    }

    fn values(&self, sheet: SheetHandle, name: &str) -> Option<NameValues> {
        let values = self.names.get(&workbook_name_key(name))?;
        let mut own = values.sheets.iter();
        own.find(|(reader, _)| *reader == sheet)
            .map_or(values.workbook, |(_, own_values)| Some(*own_values))
    }
}

impl NamesOnSheet<'_> {
    pub(crate) const fn sheet(self) -> SheetHandle {
        self.sheet
    }

    /// What `operand`, a name with or without its sheet, stands for. `None` for one that isn't
    /// defined.
    pub(crate) fn values(self, operand: &Ast) -> Option<NameValues> {
        if let Ast::Name(name) = operand {
            return self.names.values(self.sheet, name);
        }
        let Ast::Detached(reference) = operand else {
            return None;
        };
        let Ast::Name(name) = &reference.target else {
            return None;
        };

        let sheet_key = sheet_name_key(&reference.sheet.name);
        if let Some(sheet) = self.names.sheets.get(&sheet_key) {
            return self.names.values(*sheet, name);
        }
        // A name of a linked workbook is defined together with the workbook's own name.
        self.names.values(self.sheet, &reference.written_name()?)
    }
}
