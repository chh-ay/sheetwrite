//! Sheets: adding, naming, ordering and removing them, and binding the
//! formulas that wait for a sheet name.

use super::*;
use crate::calc::{SHEET_COLS, SHEET_ROWS};
use crate::convert::usize_from_u32;

#[wasm_bindgen]
impl CellStore {
    /// Allocate a sheet grid and return its numeric handle.
    #[wasm_bindgen(js_name = addSheet)]
    pub fn add_sheet(&mut self, n_cols: usize, row_count: usize) -> u32 {
        match self.try_add_sheet(n_cols, row_count) {
            Ok(sheet) => {
                self.recompute_with_volatile_sheets(Vec::new());
                sheet.raw()
            }
            Err(error) => wasm_bindgen::throw_str(&error),
        }
    }

    /// Allocate a logical sheet whose cell chunks materialize on page load or edit.
    #[wasm_bindgen(js_name = addPagedSheet)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet's shape and budgets as numbers, without building an object per call"
    )]
    pub fn add_paged_sheet(
        &mut self,
        n_cols: usize,
        row_count: usize,
        chunk_rows: usize,
        byte_budget: usize,
        max_dirty_cells: usize,
    ) -> u32 {
        let shape = PagedShape {
            n_cols,
            row_count,
            chunk_rows,
            byte_budget,
            max_dirty_cells,
        };
        match self.try_add_paged_sheet(shape) {
            Ok(sheet) => {
                self.recompute_with_volatile_sheets(Vec::new());
                sheet.raw()
            }
            Err(error) => wasm_bindgen::throw_str(&error),
        }
    }

    /// Like [`Self::add_paged_sheet`], but returns an error, such as an
    /// unsupported chunk size, instead of throwing a JavaScript exception, and
    /// does not recalculate volatile formulas.
    pub(crate) fn try_add_paged_sheet(&mut self, shape: PagedShape) -> Result<SheetHandle, String> {
        check_sheet_size(shape.row_count, shape.n_cols)?;
        let sheet = SheetHandle::from_index(self.sheets.len());
        // Zero asks for the default page and dirty overlay sizes.
        self.sheets.push(SheetData::new_paged(PagedShape {
            chunk_rows: if shape.chunk_rows == 0 {
                DEFAULT_PAGE_CHUNK_ROWS
            } else {
                shape.chunk_rows
            },
            max_dirty_cells: if shape.max_dirty_cells == 0 {
                DEFAULT_MAX_PAGED_DIRTY_CELLS
            } else {
                shape.max_dirty_cells
            },
            ..shape
        })?);
        self.sheet_names.push(String::new());
        self.sheet_alive.push(true);
        if let Some(order) = &mut self.sheet_order {
            order.push(sheet);
        }

        Ok(sheet)
    }

    /// Gives the live `sheet` its stable `id` and display `name`, replacing
    /// earlier ones. Returns false, changing nothing, when another sheet holds
    /// `id` or the name is refused (see `admitted_sheet_name_key`).
    #[wasm_bindgen(js_name = setSheetName)]
    pub fn set_sheet_name(&mut self, sheet: u32, id: &str, name: &str) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if self
            .sheet_ids
            .get(id)
            .is_some_and(|holder| *holder != handle)
        {
            return false;
        }
        let Some(name_key) = self.admitted_sheet_name_key(handle, name) else {
            return false;
        };
        if !self.objects.name_sheet(handle, id) {
            return false;
        }

        self.sheet_ids.retain(|_, held| *held != handle);
        self.sheet_lookup.retain(|_, held| *held != handle);
        self.sheet_names[handle] = name.to_owned();
        self.sheet_ids.insert(id.to_owned(), handle);
        self.sheet_lookup.insert(name_key, handle);
        let affected = self.bind_pending_sheet_formulas(id, name);
        if !affected.is_empty() {
            self.recompute_seed_sheets(&affected);
        }

        true
    }

    /// Rename a live stable sheet handle and rewrite every resolved formula AST
    /// reference. Returns false, changing nothing, when `id` is not the sheet's
    /// or the name is refused (see `admitted_sheet_name_key`).
    #[wasm_bindgen(js_name = renameSheet)]
    pub fn rename_sheet(&mut self, sheet: u32, id: &str, name: &str) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if self.sheet_ids.get(id) != Some(&handle) {
            return false;
        }
        let Some(name_key) = self.admitted_sheet_name_key(handle, name) else {
            return false;
        };

        let mut affected = Vec::new();

        for (formula_sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if !self.sheet_alive[formula_sheet] {
                continue;
            }

            let mut changed = false;
            let names = NameScope::new(&self.bindings, formula_sheet);
            data.formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| {
                    changed |= entry.rename_sheet(handle, name, names);
                });

            if changed {
                data.formulas.mark_all_dirty();
                affected.push(formula_sheet);
            }
        }

        self.sheet_lookup.retain(|_, held| *held != handle);
        let old_name = std::mem::replace(&mut self.sheet_names[handle], name.to_owned());
        if sheet_name_key(&old_name) == name_key {
            self.respell_changed_formulas(&affected);
        }
        self.sheet_lookup.insert(name_key, handle);
        self.rename_sheet_in_named_formulas(handle, &old_name, name);
        for pending_sheet in self.bind_pending_sheet_formulas(id, name) {
            if !affected.contains(&pending_sheet) {
                affected.push(pending_sheet);
            }
        }
        self.graph.invalidate();

        self.recompute_with_volatile_sheets(affected);

        true
    }

    /// Tombstone a stable sheet handle and invalidate every formula reference to it.
    #[wasm_bindgen(js_name = removeSheet)]
    pub fn remove_sheet(&mut self, sheet: u32) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if !self.is_live(handle) {
            return false;
        }

        let mut affected = Vec::new();

        for (formula_sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if formula_sheet == handle || !self.sheet_alive[formula_sheet] {
                continue;
            }

            let mut changed = false;
            let names = NameScope::new(&self.bindings, formula_sheet);
            data.formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| {
                    changed |= entry.invalidate_sheet(handle, names);
                });

            if changed {
                data.formulas.mark_all_dirty();
                affected.push(formula_sheet);
            }
        }

        let mut changed_names = Vec::new();
        self.bindings.names.settled().retain(&mut |scope, spelling, definition| {
            let removed = scope == Some(handle)
                || matches!(definition, names::DefinedName::Range(range) if range.sheet == handle);
            if removed {
                changed_names.push(workbook_name_key(spelling));
            }
            !removed
        });
        self.remove_sheet_from_named_formulas(handle, &mut changed_names);
        self.bindings
            .names
            .forget_qualifying_sheet(handle, &mut changed_names);

        // The references to these tables are on the removed sheet, so the
        // walk above already made them `#REF!`.
        let tables_before = self.bindings.tables.len();
        self.bindings
            .tables
            .retain_mut(|table| table.sheet != handle);
        if self.bindings.tables.len() != tables_before {
            self.add_names_over_tables(&mut changed_names);
        }

        self.sheet_ids.retain(|_, held| *held != handle);
        self.sheet_lookup.retain(|_, held| *held != handle);
        self.sheet_names[handle].clear();
        for id in self.sheets[handle].formulas.ids() {
            let _ = self.formula_slots.retire(id);
        }
        self.sheets[handle] = SheetData::empty();
        // A cell reference into the removed sheet has no target left.
        self.drop_invalid_references();
        self.conditional_rules.remove_sheet(handle);
        self.objects.remove_sheet(handle);
        self.sheet_alive[handle] = false;
        self.forget_pivot_sheet(handle);
        if let Some(order) = &mut self.sheet_order {
            order.retain(|&tab| tab != handle);
        }
        for span_sheet in self.refresh_sheet_spans() {
            if !affected.contains(&span_sheet) {
                affected.push(span_sheet);
            }
        }
        self.graph.invalidate();

        if changed_names.is_empty() {
            self.recompute_with_volatile_sheets(affected);
        } else {
            self.rebind_name_users(changed_names);
            self.recompute_all_sheets();
        }

        self.strings.request_collection();

        true
    }

    /// Gives the sheet added last the handle of the removed sheet `retired`
    /// and drops its own. The host calls it, before it names the sheet, when
    /// it adds back a sheet it removed: undoing the removal, or applying
    /// another client's restore. A sheet then keeps one handle for as long as
    /// the store lives, so what still holds the handle (a range snapshot's
    /// references, a conditional format's formula, the host's maps) reads the
    /// same sheet again.
    #[wasm_bindgen(js_name = reviveSheet)]
    pub fn revive_sheet(&mut self, retired: u32) {
        let handle = SheetHandle::from_raw(retired);
        // The added sheet is the last tab, with or without a stored order.
        let mut tabs = self.tab_order().into_owned();
        if let Some(tab) = tabs.last_mut() {
            *tab = handle;
        }
        self.sheet_order = Some(Box::new(tabs));

        // The slot's own entries are a removed sheet's: empty data, no name.
        self.sheets.swap_remove(handle.index());
        self.sheet_names.pop();
        self.sheet_alive.swap_remove(handle.index());
    }

    /// Set the workbook tab order: every live sheet handle exactly once.
    /// 3-D references such as `Sheet1:Sheet3!A1` span the tabs between their
    /// endpoints, so formulas whose span changed are re-placed, their
    /// dependencies patched, and their results recomputed. Rejects an order
    /// that omits, repeats or adds a handle.
    #[wasm_bindgen(js_name = setSheetOrder)]
    pub fn set_sheet_order(&mut self, order: &[u32]) -> bool {
        let mut seen = vec![false; self.sheet_alive.len()];
        let current = self.tab_order();
        let valid = order.len() == current.len()
            && order.iter().all(|&raw| {
                let tab = SheetHandle::from_raw(raw);
                let fresh = self.is_live(tab) && !seen[tab];
                if fresh {
                    seen[tab] = true;
                }
                fresh
            });
        if !valid {
            return false;
        }
        if order
            .iter()
            .copied()
            .eq(current.iter().map(|tab| tab.raw()))
        {
            return true;
        }

        let tabs = order.iter().copied().map(SheetHandle::from_raw).collect();
        self.sheet_order = Some(Box::new(tabs));
        let affected = self.refresh_sheet_spans();
        self.recompute_with_volatile_sheets(affected);
        true
    }

    /// Row and column pairs of the formulas on `sheet` that hold a 3-D
    /// reference. A tab move can rewrite their text, so the host records
    /// their sources before the move to undo it exactly.
    #[wasm_bindgen(js_name = sheetSpanFormulaCells)]
    pub fn sheet_span_formula_cells(&self, sheet: u32) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        data.formulas
            .iter(&self.formula_slots)
            .filter(|(_, entry)| entry.ast.as_ref().is_some_and(ast_contains_sheet_span))
            .flat_map(|(cell, _)| <[u32; 2]>::from(cell))
            .collect()
    }

    /// Rows in `sheet`; 0 when there is no such sheet.
    ///
    /// @enginePublic Engine hosts can read sheet dimensions without core metadata.
    #[wasm_bindgen(js_name = rowCount)]
    pub fn row_count(&self, sheet: u32) -> usize {
        let handle = SheetHandle::from_raw(sheet);
        self.sheets
            .get(handle.index())
            .map_or(0, |data| data.cells.row_count())
    }

    /// Columns in `sheet`; 0 when there is no such sheet.
    ///
    /// @enginePublic Engine hosts can read sheet dimensions without core metadata.
    #[wasm_bindgen(js_name = colCount)]
    pub fn col_count(&self, sheet: u32) -> usize {
        let handle = SheetHandle::from_raw(sheet);
        self.sheets
            .get(handle.index())
            .map_or(0, |data| data.cells.n_cols())
    }
}

impl CellStore {
    pub(crate) fn try_add_sheet(
        &mut self,
        n_cols: usize,
        row_count: usize,
    ) -> Result<SheetHandle, String> {
        check_sheet_size(row_count, n_cols)?;
        let cells = n_cols.saturating_mul(row_count);
        let sheet = if self.dense_cells_fit(None, cells) {
            SheetData::try_new(n_cols, row_count)?
        } else if self.local_paged_cells_fit(None, cells) {
            SheetData::try_new_local(n_cols, row_count)?
        } else {
            return Err(format!(
                "local sheet resource limit exceeded: {n_cols} columns by {row_count} rows passes {} cells across the workbook",
                self.local_paged_cell_limit
            ));
        };
        let handle = SheetHandle::from_index(self.sheets.len());
        self.sheets.push(sheet);
        self.sheet_names.push(String::new());
        self.sheet_alive.push(true);
        if let Some(order) = &mut self.sheet_order {
            order.push(handle);
        }
        Ok(handle)
    }

    /// Moves a dense sheet to local pages, as growing past the dense cap does.
    #[cfg(test)]
    pub(crate) fn convert_sheet_to_local_paged(&mut self, sheet: SheetHandle) {
        self.sheets[sheet]
            .cells
            .convert_to_local_paged()
            .expect("a small sheet converts");
    }

    /// Whether dense sheets fit the dense-cell limit with one sheet, `sheet`
    /// when it exists already, holding `cells` cells densely.
    pub(super) fn dense_cells_fit(&self, sheet: Option<SheetHandle>, cells: usize) -> bool {
        let others = SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(other, data)| {
                Some(other) != sheet && self.sheet_alive[other] && !data.cells.is_paged()
            })
            .map(|(_, data)| data.cells.row_count().saturating_mul(data.cells.n_cols()))
            .fold(0usize, usize::saturating_add);
        others.saturating_add(cells) <= self.dense_cell_limit
    }

    /// Whether local sheets fit the local-cell limit with one sheet,
    /// `sheet` when it exists already, holding `cells` logical cells.
    pub(super) fn local_paged_cells_fit(&self, sheet: Option<SheetHandle>, cells: usize) -> bool {
        let others = SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(other, _)| Some(other) != sheet && self.sheet_alive[other])
            .map(|(_, data)| data.cells.local_paged_cells())
            .fold(0usize, usize::saturating_add);
        others.saturating_add(cells) <= self.local_paged_cell_limit
    }

    /// Writes the formulas of `sheets` that an edit has marked again, after a
    /// rename that changed only the case of a name.
    fn respell_changed_formulas(&mut self, sheets: &[SheetHandle]) {
        for &sheet in sheets {
            let names = NameScope::new(&self.bindings, sheet).written(&self.sheet_names);
            self.sheets[sheet]
                .formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| entry.respell(&names));
        }
    }

    /// The one rule for naming a sheet: the sheet is live and the name is
    /// nonempty and held by no other sheet, case-insensitively. Returns the
    /// name's lookup key when admitted.
    fn admitted_sheet_name_key(&self, sheet: SheetHandle, name: &str) -> Option<String> {
        if name.is_empty() || !self.is_live(sheet) {
            return None;
        }

        let name_key = sheet_name_key(name);
        let held_by_other = self
            .sheet_lookup
            .get(&name_key)
            .is_some_and(|holder| *holder != sheet);
        (!held_by_other).then_some(name_key)
    }

    /// Binds the formulas that wait for a sheet with this `id` or `name`, and
    /// returns the sheets that hold them. Only formulas whose retained tree
    /// names the sheet are visited, through the unresolved-sheet index. The
    /// index holds stable formula ids, so it stays correct when formulas move
    /// between cells.
    fn bind_pending_sheet_formulas(&mut self, id: &str, name: &str) -> Vec<SheetHandle> {
        let keys = [sheet_name_key(name), sheet_name_key(id)];
        let users = self.formula_slots.unresolved_sheet_users(&keys);
        if users.is_empty() {
            return Vec::new();
        }
        let order = self.tab_order().into_owned();
        let mut affected = Vec::new();
        for formula in users {
            let Some(location) = self.formula_slots.location(formula) else {
                continue;
            };
            let sheet = location.sheet;
            let Some(entry) = self.sheet_bound_entry(formula, location, &order) else {
                continue;
            };
            let data = &mut self.sheets[sheet];
            self.graph.replace_entry(
                &mut data.formulas,
                &mut self.formula_slots,
                location,
                Some(entry),
            );
            data.formulas.mark_cell_dirty(location.local());
            if !affected.contains(&sheet) {
                affected.push(sheet);
            }
        }
        affected
    }

    /// The entry of `formula` at `location` with the sheet names it holds
    /// unresolved bound to the sheets that now have them; `None` when none
    /// changed.
    fn sheet_bound_entry(
        &mut self,
        formula: FormulaId,
        location: AbsCellKey,
        order: &[SheetHandle],
    ) -> Option<FormulaEntry> {
        let entry = self.formula_slots.get_mut(formula)?;
        let ids = &self.sheet_ids;
        let lookup = &self.sheet_lookup;
        let names = NameScope::new(&self.bindings, location.sheet);
        crate::eval::place::with_formula_origin((location.row, location.column), || {
            entry.bind_sheets(
                names,
                &|name| {
                    ids.get(name)
                        .or_else(|| lookup.get(&sheet_name_key(name)))
                        .copied()
                },
                &|span| place_span(span, order),
            )
        })
    }

    /// Whether `sheet` names a sheet that exists and has not been removed.
    /// Handles come from the host and from formulas bound before a removal,
    /// so one may name no sheet.
    pub(crate) fn is_live(&self, sheet: SheetHandle) -> bool {
        self.sheet_alive.get(sheet.index()) == Some(&true)
    }

    /// Resolve a sheet id or case-insensitive name to its stable handle.
    pub(super) fn sheet_handle(&self, name: &str) -> Option<SheetHandle> {
        self.sheet_ids
            .get(name)
            .or_else(|| self.sheet_lookup.get(&sheet_name_key(name)))
            .copied()
    }

    /// Binds the sheet references of a tree parsed outside a cell, such as a
    /// defined name or a measure, in place. Returns `#REF!` when the tree
    /// names a local sheet that does not exist.
    pub(super) fn resolve_sheets(&self, mut ast: Ast) -> Result<Ast, FormulaError> {
        bind_sheet_refs(&mut ast, &|name| self.sheet_handle(name), &|span| {
            place_span(span, &self.tab_order())
        });
        if has_unresolved_local_sheets(&ast) {
            return Err(FormulaError::Ref);
        }
        Ok(ast)
    }

    /// Live sheet handles in tab order.
    pub(crate) fn tab_order(&self) -> Cow<'_, [SheetHandle]> {
        match &self.sheet_order {
            Some(order) => Cow::Borrowed(order.as_slice()),
            None => Cow::Owned(
                SheetHandle::all(&self.sheet_alive)
                    .filter(|&handle| self.sheet_alive[handle])
                    .collect(),
            ),
        }
    }

    /// Re-places every 3-D reference after the tab order changed or a sheet
    /// was removed. Both are rare structural edits that already walk every
    /// formula, so the scan keeps no per-store index of 3-D formulas. A
    /// changed formula is replaced through the dependency index, which
    /// patches only that formula's reads, and is marked dirty. Returns the
    /// sheets whose formulas changed.
    fn refresh_sheet_spans(&mut self) -> Vec<SheetHandle> {
        let mut affected = Vec::new();
        let order = self.tab_order().into_owned();

        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if !self.sheet_alive[sheet] {
                continue;
            }
            let names = NameScope::new(&self.bindings, sheet);
            let refreshed: Vec<_> = data
                .formulas
                .iter(&self.formula_slots)
                .filter(|(_, entry)| entry.ast.as_ref().is_some_and(ast_contains_sheet_span))
                .filter_map(|(key, entry)| {
                    replaced_sheet_spans(entry, key, &order, &self.sheet_names, names)
                        .map(|placed| (key, placed))
                })
                .collect();

            if !refreshed.is_empty() {
                affected.push(sheet);
            }
            for (key, entry) in refreshed {
                self.graph.replace_entry(
                    &mut data.formulas,
                    &mut self.formula_slots,
                    AbsCellKey::from_local(sheet, key),
                    Some(entry),
                );
                data.formulas.mark_cell_dirty(key);
            }
        }

        affected
    }
}

/// A copy of the formula at `key` with its 3-D references placed again by
/// the tab `order`; `None` when none of them changed.
fn replaced_sheet_spans(
    entry: &FormulaEntry,
    key: CellKey,
    order: &[SheetHandle],
    sheet_names: &[String],
    names: NameScope<'_>,
) -> Option<FormulaEntry> {
    let mut placed = entry.clone();
    let changed = crate::eval::place::with_formula_origin(key, || {
        placed.refresh_sheet_spans(order, sheet_names, names)
    });
    changed.then_some(placed)
}

/// Refuses a sheet with more rows or columns than Excel's has. References end
/// there, so nothing could name the cells past it.
pub(super) fn check_sheet_size(rows: usize, columns: usize) -> Result<(), String> {
    let (most_rows, most_columns) = (usize_from_u32(SHEET_ROWS), usize_from_u32(SHEET_COLS));
    if rows > most_rows || columns > most_columns {
        return Err(format!(
            "{columns} columns by {rows} rows is larger than Excel's sheet, {most_columns} by {most_rows}"
        ));
    }
    Ok(())
}
