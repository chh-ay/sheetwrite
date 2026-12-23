//! Adds, reads and removes defined names.

use super::{DefinedName, Definition};
use crate::calc::{parse, parse_name, workbook_name_key, Ast, NameId, NamedRangeRef};
use crate::convert::u32_from_usize;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// A defined name to set. It replaces the one with the same name and scope.
#[derive(Clone, Copy, Debug)]
pub struct NameInput<'a> {
    pub name: &'a str,
    /// A sheet handle, or a negative number for the workbook.
    pub scope: i32,
    pub target: NameTarget<'a>,
}

/// What a name stands for.
#[derive(Clone, Copy, Debug)]
pub enum NameTarget<'a> {
    /// A formula with its `=`, whose relative references are relative to A1.
    Formula(&'a str),
    Range {
        sheet: u32,
        /// The first row and column, then the last ones.
        corners: [usize; 4],
    },
}

/// Why the workbook can't take a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameRefusal {
    /// Formulas can't use it as a name.
    Spelling,
    /// A table has the name.
    Table,
    /// The sheet of its scope or its range isn't there.
    Sheet,
    /// Its formula doesn't parse or names a sheet that isn't there.
    Formula,
    /// Its range isn't on the sheet.
    Range,
}

/// A name that [`CellStore::set_names`] left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefusedName {
    /// Its place among the given names.
    pub index: usize,
    pub reason: NameRefusal,
}

impl CellStore {
    /// Sets `names`, then binds the formulas that use them and recalculates
    /// once. Returns the names it could not set.
    pub fn set_names(&mut self, names: &[NameInput<'_>]) -> Vec<RefusedName> {
        let mut set = Vec::with_capacity(names.len());
        let mut refused = Vec::new();
        for (index, input) in names.iter().enumerate() {
            match self.insert_name(input) {
                Ok(id) => set.push(id),
                Err(reason) => refused.push(RefusedName { index, reason }),
            }
        }

        if !set.is_empty() {
            self.bind_inserted_names(&set);
        }
        refused
    }

    pub fn named_formula_source(&self, name: &str, scope: i32) -> Option<String> {
        let name_scope = u32::try_from(scope).ok().map(SheetHandle::from_raw);
        match self
            .bindings
            .names
            .get(name_scope, &workbook_name_key(name))?
        {
            DefinedName::Formula(definition) => Some(definition.source.clone()),
            DefinedName::Range(_) => None,
        }
    }

    pub fn remove_named_range(&mut self, name: &str, scope: i32) -> bool {
        let key = workbook_name_key(name);
        let name_scope = u32::try_from(scope).ok().map(SheetHandle::from_raw);
        let Some(id) = self.bindings.names.settled().remove(name_scope, &key) else {
            return false;
        };

        self.rebind_name_users(&[id]);
        self.recompute_all_sheets();
        true
    }
}

impl CellStore {
    /// Defines a name for [`Self::bind_inserted_names`], and returns its id.
    pub(crate) fn insert_name(&mut self, input: &NameInput<'_>) -> Result<NameId, NameRefusal> {
        let scope = self.defined_name_scope(input.name, input.scope)?;
        let definition = match input.target {
            NameTarget::Formula(source) => self.name_formula(input.name, source)?,
            NameTarget::Range { sheet, corners } => {
                self.name_range(input.name, scope, SheetHandle::from_raw(sheet), corners)?
            }
        };

        let key = workbook_name_key(input.name);
        let names = &mut self.bindings.names;
        names
            .insert(scope, key, input.name, definition)
            .ok_or(NameRefusal::Spelling)
    }

    fn name_formula(&self, name: &str, source: &str) -> Result<DefinedName, NameRefusal> {
        let parsed = parse_name(source).ok();
        let resolved = parsed
            .and_then(|ast| self.resolve_sheets(ast).ok())
            .map(|ast| self.bind_qualified_names(ast))
            .ok_or(NameRefusal::Formula)?;
        let definition = Definition::parsed(name.to_owned(), source.to_owned(), resolved);
        Ok(DefinedName::Formula(Box::new(definition)))
    }

    fn name_range(
        &self,
        name: &str,
        scope: Option<SheetHandle>,
        sheet: SheetHandle,
        [row_start, col_start, row_end, col_end]: [usize; 4],
    ) -> Result<DefinedName, NameRefusal> {
        if !self.is_live(sheet) {
            return Err(NameRefusal::Sheet);
        }
        let cells = &self.sheets[sheet].cells;
        if row_start > row_end
            || col_start > col_end
            || row_end >= cells.row_count()
            || col_end >= cells.n_cols()
        {
            return Err(NameRefusal::Range);
        }

        Ok(DefinedName::Range(NamedRangeRef {
            name: name.to_owned(),
            scope,
            sheet,
            row_start: u32_from_usize(row_start),
            col_start: u32_from_usize(col_start),
            row_end: u32_from_usize(row_end),
            col_end: u32_from_usize(col_end),
        }))
    }

    /// Lets the formulas read these names. It goes through the workbook's formulas and
    /// recalculates, so many new names are inserted first and bound once.
    pub(crate) fn bind_inserted_names(&mut self, names: &[NameId]) {
        let has_formulas = |data: &SheetData| !data.formulas.is_empty();
        if self.sheets.iter().any(has_formulas) {
            self.rebind_name_users(names);
        } else {
            self.bind_names_family(names);
            // The definitions themselves use names, which are new entries too.
            self.bindings.names.settled();
        }

        self.recompute_all_sheets();
    }

    /// The scope of a new defined name `name`: `None` for the workbook (a
    /// negative `scope`), else the live sheet handle.
    fn defined_name_scope(
        &self,
        name: &str,
        scope: i32,
    ) -> Result<Option<SheetHandle>, NameRefusal> {
        // A linked workbook's name holds its workbook: `[Budget.xlsx]!Total`.
        let is_name = match parse(name) {
            Ok(Ast::Name(_)) => true,
            Ok(Ast::Detached(reference)) => matches!(reference.target, Ast::Name(_)),
            _ => false,
        };
        if name.is_empty() || !is_name {
            return Err(NameRefusal::Spelling);
        }
        if self.bindings.tables.named(name).is_some() {
            return Err(NameRefusal::Table);
        }
        match u32::try_from(scope).map(SheetHandle::from_raw) {
            Err(_) => Ok(None),
            Ok(sheet) if self.is_live(sheet) => Ok(Some(sheet)),
            Ok(_) => Err(NameRefusal::Sheet),
        }
    }
}
