//! Adds, reads and removes defined names.

use super::{DefinedName, Definition};
use crate::calc::{parse, parse_name, workbook_name_key, Ast, NamedRangeRef};
use crate::convert::u32_from_usize;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// A new defined name the workbook cannot take: it is not formula-safe, a
/// table has it, or its sheet is gone.
struct UnusableName;

impl CellStore {
    pub fn set_named_formula(&mut self, name: &str, scope: i32, source: &str) -> bool {
        let Some(key) = self.insert_named_formula(name, scope, source) else {
            return false;
        };

        self.bind_inserted_names(vec![key]);
        true
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn set_named_range(
        &mut self,
        name: &str,
        scope: i32,
        sheet: u32,
        row_start: usize,
        col_start: usize,
        row_end: usize,
        col_end: usize,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let corners = [row_start, col_start, row_end, col_end];
        let Some(key) = self.insert_named_range(name, scope, handle, corners) else {
            return false;
        };

        self.bind_inserted_names(vec![key]);
        true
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
        if !self
            .bindings
            .names
            .settled()
            .remove(u32::try_from(scope).ok().map(SheetHandle::from_raw), &key)
        {
            return false;
        }

        self.rebind_name_users(vec![key]);
        self.recompute_all_sheets();
        true
    }
}

impl CellStore {
    /// Defines a name for [`Self::bind_inserted_names`], and returns its key.
    pub(crate) fn insert_named_formula(
        &mut self,
        name: &str,
        scope: i32,
        source: &str,
    ) -> Option<String> {
        let name_scope = self.defined_name_scope(name, scope).ok()?;
        let ast = parse_name(source).ok()?;
        let resolved = self.resolve_sheets(ast).ok()?;

        let key = workbook_name_key(name);
        let definition = Definition::parsed(name.to_owned(), source.to_owned(), resolved);
        self.bindings.names.insert(
            name_scope,
            key.clone(),
            name,
            DefinedName::Formula(Box::new(definition)),
        );
        Some(key)
    }

    /// Defines a name for [`Self::bind_inserted_names`], and returns its key. `corners` has the
    /// first row and column, then the last ones.
    pub(crate) fn insert_named_range(
        &mut self,
        name: &str,
        scope: i32,
        sheet: SheetHandle,
        corners: [usize; 4],
    ) -> Option<String> {
        let [row_start, col_start, row_end, col_end] = corners;
        let name_scope = self.defined_name_scope(name, scope).ok()?;
        if !self.is_live(sheet)
            || row_start > row_end
            || col_start > col_end
            || row_end >= self.sheets[sheet].cells.row_count()
            || col_end >= self.sheets[sheet].cells.n_cols()
        {
            return None;
        }

        let key = workbook_name_key(name);
        let definition = NamedRangeRef {
            name: name.to_owned(),
            scope: name_scope,
            sheet,
            row_start: u32_from_usize(row_start),
            col_start: u32_from_usize(col_start),
            row_end: u32_from_usize(row_end),
            col_end: u32_from_usize(col_end),
        };
        self.bindings.names.insert(
            name_scope,
            key.clone(),
            name,
            DefinedName::Range(definition),
        );
        Some(key)
    }

    /// Lets the formulas read the names with these keys. It goes through all names, so many new
    /// ones are inserted first and bound once.
    pub(crate) fn bind_inserted_names(&mut self, keys: Vec<String>) {
        let has_formulas = |data: &SheetData| !data.formulas.is_empty();
        if self.sheets.iter().any(has_formulas) {
            self.rebind_name_users(keys);
        } else {
            self.bind_name_definitions();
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
    ) -> Result<Option<SheetHandle>, UnusableName> {
        if name.is_empty()
            || !matches!(parse(name), Ok(Ast::Name(_)))
            || self.bindings.tables.named(name).is_some()
        {
            return Err(UnusableName);
        }
        match u32::try_from(scope).map(SheetHandle::from_raw) {
            Err(_) => Ok(None),
            Ok(sheet) if self.is_live(sheet) => Ok(Some(sheet)),
            Ok(_) => Err(UnusableName),
        }
    }
}
