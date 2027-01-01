use sheetwrite_document::NameNotes;

use super::from_document::is_linked;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameRefusal {
    Spelling,
    Table,
    Sheet,
    Formula,
    Range,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefusedName {
    pub index: usize,
    pub reason: NameRefusal,
}

impl CellStore {
    /// Binds the formulas that use them and recalculates once. Returns the names it could not set.
    pub fn set_names(&mut self, names: &[NameInput<'_>]) -> Vec<RefusedName> {
        let mut set = Vec::with_capacity(names.len());
        let mut refused = Vec::new();
        for (index, input) in names.iter().enumerate() {
            match self.insert_name(input, NameNotes::default()) {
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
        let removed = if is_linked(name) {
            let key = workbook_name_key(name);
            let name_scope = u32::try_from(scope).ok().map(SheetHandle::from_raw);
            self.bindings.names.settled().remove(name_scope, &key)
        } else {
            self.take_name(name, scope)
        };
        let Some(id) = removed else {
            return false;
        };

        self.rebind_name_users(&[id]);
        self.recompute_all_sheets();
        true
    }
}

impl CellStore {
    /// `scope` is a sheet handle, or a negative number for the workbook.
    pub(crate) fn has_name(&self, name: &str, scope: i32) -> bool {
        let name_scope = u32::try_from(scope).ok().map(SheetHandle::from_raw);
        let key = workbook_name_key(name);
        self.bindings.names.get(name_scope, &key).is_some()
    }

    pub(crate) fn insert_name(
        &mut self,
        input: &NameInput<'_>,
        notes: NameNotes,
    ) -> Result<NameId, NameRefusal> {
        let scope = self.defined_name_scope(input.name, input.scope)?;
        if !is_linked(input.name) {
            return self.put_name(input, notes);
        }

        let definition = match input.target {
            NameTarget::Formula(source) => self.linked_cells(input.name, source)?,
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

    pub(super) fn name_formula(
        &self,
        name: &str,
        source: &str,
    ) -> Result<DefinedName, NameRefusal> {
        let tree = self.name_tree(source)?;
        let definition = Definition::parsed(name.to_owned(), source.to_owned(), tree);
        Ok(DefinedName::Formula(Box::new(definition)))
    }

    /// Of another workbook, only cells have saved values.
    fn linked_cells(&self, name: &str, source: &str) -> Result<DefinedName, NameRefusal> {
        let tree = self.name_tree(source)?;
        let (sheet, [row_start, col_start, row_end, col_end]) =
            if let Ast::AbsCell(sheet, row, column, _) = tree {
                (sheet.handle, [row, column, row, column])
            } else if let Ast::AbsRange(sheet, r0, c0, r1, c1, _) = tree {
                (sheet.handle, [r0, c0, r1, c1])
            } else {
                return Err(NameRefusal::Formula);
            };

        Ok(DefinedName::Range(NamedRangeRef {
            name: name.to_owned(),
            scope: None,
            sheet,
            row_start,
            col_start,
            row_end,
            col_end,
        }))
    }

    fn name_tree(&self, source: &str) -> Result<Ast, NameRefusal> {
        parse_name(source)
            .ok()
            .and_then(|ast| self.resolve_sheets(ast).ok())
            .map(|ast| self.bind_qualified_names(ast))
            .ok_or(NameRefusal::Formula)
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
        if row_start > row_end || col_start > col_end || !cells.is_inside(row_end, col_end) {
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
            self.bind_names(names);
            // The definitions themselves use names, which are new entries too.
            self.bindings.names.settled();
        }

        self.recompute_all_sheets();
    }

    /// Returns `None` for the workbook (a negative `scope`), else the live sheet handle.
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
