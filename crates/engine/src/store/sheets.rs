//! Sheets: adding, naming, ordering and removing them, and binding the
//! formulas that wait for a sheet name.

use super::*;
use crate::calc::{SHEET_COLS, SHEET_ROWS};
use crate::cell_area::cell_at;
use crate::cells::CellStorage;
use crate::convert::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Axis, CellPos, Col, Row};
use sheetwrite_document::{Problem, SheetId};

impl CellStore {
    /// Fails when the sheet is too large to hold.
    pub fn new_sheet(&mut self, n_cols: usize, row_count: usize) -> Result<u32, String> {
        self.recompute_with_sheet(|store| store.add_sheet_for(n_cols, row_count, None))
    }

    /// Like [`Self::new_sheet`], for a caller that is about to fill `cells` of its cells.
    pub fn new_sheet_to_fill(
        &mut self,
        n_cols: usize,
        row_count: usize,
        cells: usize,
    ) -> Result<u32, String> {
        self.recompute_with_sheet(|store| store.add_sheet_for(n_cols, row_count, Some(cells)))
    }

    fn recompute_with_sheet(
        &mut self,
        add: impl FnOnce(&mut Self) -> Result<SheetHandle, String>,
    ) -> Result<u32, String> {
        let sheet = add(self)?;
        self.recompute_with_volatile_sheets(Vec::new());

        Ok(sheet.raw())
    }

    /// Fails when the chunk size isn't supported.
    pub fn new_paged_sheet(
        &mut self,
        n_cols: usize,
        row_count: usize,
        chunk_rows: usize,
        byte_budget: usize,
        max_dirty_cells: usize,
    ) -> Result<u32, String> {
        let shape = PagedShape {
            n_cols,
            row_count,
            chunk_rows,
            byte_budget,
            max_dirty_cells,
        };
        let sheet = self.try_add_paged_sheet(shape)?;
        self.recompute_with_volatile_sheets(Vec::new());

        Ok(sheet.raw())
    }

    /// Like [`Self::new_paged_sheet`], but does not recalculate volatile
    /// formulas.
    pub(crate) fn try_add_paged_sheet(&mut self, shape: PagedShape) -> Result<SheetHandle, String> {
        check_sheet_size(shape.row_count, shape.n_cols)?;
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

        Ok(self.tabs.add())
    }

    pub fn set_sheet_name(&mut self, sheet: u32, id: &str, name: &str) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let Some(sheet_id) = SheetId::new(id) else {
            return false;
        };
        let holder = self.tabs.with_id(&sheet_id);
        if holder.is_some_and(|sheet_with_id| sheet_with_id != handle) {
            return false;
        }
        let Some(name_key) = self.tabs.admitted_name_key(handle, name) else {
            return false;
        };
        let earlier = self.tabs.id(handle);
        if !self.objects.name_sheet(&sheet_id, earlier, name) {
            return false;
        }

        self.tabs.rename(handle, sheet_id, name, name_key);
        let affected = self.bind_pending_sheet_formulas(name);
        if self.bind_names_awaiting_sheet(name) {
            self.recompute_all_sheets();
        } else {
            self.recompute_with_volatile_sheets(affected);
        }

        true
    }

    pub fn rename_sheet(&mut self, sheet: u32, id: &str, name: &str) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let Some(sheet_id) = self
            .tabs
            .id(handle)
            .filter(|held| held.as_str() == id)
            .cloned()
        else {
            return false;
        };
        let Some(name_key) = self.tabs.admitted_name_key(handle, name) else {
            return false;
        };
        if !self.objects.name_sheet(&sheet_id, None, name) {
            return false;
        }

        let mut affected = Vec::new();

        for (formula_sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if !self.tabs.is_live(formula_sheet) {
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

        let changes_only_case = sheet_name_key(&self.tabs.names()[handle]) == name_key;
        let old_name = self.tabs.rename(handle, sheet_id, name, name_key);
        if changes_only_case {
            self.respell_changed_formulas(&affected);
        }
        self.objects.rename_sheet_in_formulas(&old_name, name);
        let respelled = self.read_names_changed_along();
        self.bind_names(&respelled);
        for pending_sheet in self.bind_pending_sheet_formulas(name) {
            if !affected.contains(&pending_sheet) {
                affected.push(pending_sheet);
            }
        }
        self.graph.invalidate();

        if self.bind_names_awaiting_sheet(name) {
            self.recompute_all_sheets();
        } else {
            self.recompute_with_volatile_sheets(affected);
        }

        true
    }

    pub fn remove_sheet(&mut self, sheet: u32) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if !self.is_live(handle) {
            return false;
        }

        let mut affected = Vec::new();

        for (formula_sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if formula_sheet == handle || !self.tabs.is_live(formula_sheet) {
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

        // While the sheet still has its id, which its own names are found by.
        let removed_name = self.tabs.names()[handle].clone();
        if let Some(sheet_id) = self.tabs.id(handle).cloned() {
            self.objects.remove_sheet(sheet_id, &removed_name);
        }
        let mut changed_names = self.read_names_changed_along();
        // The names of a linked workbook, which the document doesn't have.
        self.bindings.names.settled().retain(&mut |name, scope, definition| {
            let removed = scope == Some(handle)
                || matches!(definition, names::DefinedName::Range(range) if range.sheet == handle);
            if removed {
                changed_names.push(name);
            }
            !removed
        });

        // The references to these tables are on the removed sheet, so the
        // walk above already made them `#REF!`.
        if self.bindings.tables.remove_on_sheet(handle) {
            self.add_names_over_tables(&mut changed_names);
        }

        self.tabs.remove(handle);
        for id in self.sheets[handle].formulas.ids() {
            let _ = self.formula_slots.retire(id);
        }
        self.sheets[handle] = SheetData::empty();
        self.conditional_rules.remove_sheet(handle);
        self.forget_pivot_sheet(handle);
        for span_sheet in self.refresh_sheet_spans() {
            if !affected.contains(&span_sheet) {
                affected.push(span_sheet);
            }
        }
        self.graph.invalidate();

        if changed_names.is_empty() {
            self.recompute_with_volatile_sheets(affected);
        } else {
            self.rebind_name_users(&changed_names);
            self.recompute_all_sheets();
        }

        self.strings.request_collection();

        true
    }

    pub fn revive_sheet(&mut self, retired: u32) {
        let handle = SheetHandle::from_raw(retired);
        // The slot's own entries are a removed sheet's: empty data, no name.
        self.sheets.swap_remove(handle.index());
        self.tabs.revive(handle);
    }

    pub fn set_sheet_order(&mut self, order: &[u32]) -> bool {
        match self.tabs.reorder(order) {
            None => return false,
            Some(false) => return true,
            Some(true) => {}
        }

        let affected = self.refresh_sheet_spans();
        self.recompute_with_volatile_sheets(affected);
        true
    }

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

    pub fn formulas_awaiting_sheet(&self, name: &str) -> Vec<u32> {
        self.formula_slots
            .unresolved_sheet_users(&sheet_name_key(name))
            .into_iter()
            .filter_map(|formula| self.formula_slots.location(formula))
            .flat_map(|at| [at.sheet.raw(), at.row, at.column])
            .collect()
    }

    /// The last one that the sheet can have: Excel's, or that of its data source.
    pub(crate) fn last_cell(&self, sheet: SheetHandle) -> Option<CellPos> {
        if self.sheets[sheet].cells.is_datasource_paged() {
            return self.last_stored_cell(sheet.raw());
        }

        Some(CellPos {
            row: Row::new(Axis::Row.length() - 1)?,
            col: Col::new(Axis::Column.length() - 1)?,
        })
    }

    /// `None` for a sheet without cells.
    pub(crate) fn last_stored_cell(&self, sheet: u32) -> Option<CellPos> {
        let last = |count: usize| u32::try_from(count.checked_sub(1)?).ok();

        Some(CellPos {
            row: Row::new(last(self.row_count(sheet))?)?,
            col: Col::new(last(self.col_count(sheet))?)?,
        })
    }

    /// The last row and the last column with a value or a format, each for itself, so the cell
    /// can be blank. As in Excel, the format of a whole column counts for the column and not for
    /// its rows, and one that reaches the sheet's last column only for the columns before it. A1
    /// for an unused sheet. Nobody knows what rows hold that aren't loaded, so with some of them
    /// it is the sheet's last cell.
    pub(crate) fn last_used_cell(&self, sheet_id: &SheetId) -> Result<CellPos, Problem> {
        let sheet = self.sheet_with_id(sheet_id)?;
        let Some(end) = self.last_stored_cell(sheet.raw()) else {
            return Ok(CellPos::A1);
        };
        let cells = &self.sheets[sheet].cells;
        let (row_count, column_count) = (cells.row_count(), cells.n_cols());
        let (used_rows, used_columns) =
            if cells.range_fully_loaded(0, 0, row_count - 1, column_count - 1) {
                cells.used_size(0..column_count, |_| true)
            } else {
                (row_count, column_count)
            };

        let settings = self.objects.document().settings(sheet_id);
        let columns = settings.into_iter().flat_map(|own| own.columns.iter());
        let formatted = columns.filter(|(_, column)| column.format.is_some());
        let last_format = formatted.last().map_or(0, |(lines, _)| {
            if lines.last() + 1 == Axis::Column.length() {
                lines.first().saturating_sub(1)
            } else {
                lines.last()
            }
        });
        let last = |count: usize| u32_from_usize(count.saturating_sub(1));
        let column = last(used_columns).max(last_format);
        Ok(cell_at(last(used_rows), column).unwrap_or(end))
    }

    /// 0 for a sheet that doesn't exist.
    pub fn row_count(&self, sheet: u32) -> usize {
        let handle = SheetHandle::from_raw(sheet);
        self.sheets
            .get(handle.index())
            .map_or(0, |data| data.cells.row_count())
    }

    /// 0 for a sheet that doesn't exist.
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
        self.add_sheet_for(n_cols, row_count, None)
    }

    /// `expected_cells` is how many cells the caller is about to fill, when it knows.
    pub(crate) fn add_sheet_for(
        &mut self,
        n_cols: usize,
        row_count: usize,
        expected_cells: Option<usize>,
    ) -> Result<SheetHandle, String> {
        check_sheet_size(row_count, n_cols)?;
        let cells = n_cols.saturating_mul(row_count);
        let stays_sparse = expected_cells.is_some_and(|expected| is_sparse(expected, cells));
        let sheet = if !stays_sparse && self.dense_cells_fit(None, cells) {
            SheetData::try_new(n_cols, row_count)?
        } else {
            SheetData::try_new_local(n_cols, row_count)?
        };
        self.sheets.push(sheet);

        Ok(self.tabs.add())
    }

    /// Moves a dense sheet to local pages, as growing past the dense cap does.
    #[cfg(test)]
    pub(crate) fn convert_sheet_to_local_paged(&mut self, sheet: SheetHandle) {
        self.sheets[sheet]
            .cells
            .convert_to_local_paged()
            .expect("a small sheet converts");
    }

    /// How many cells of the workbook have content or a format of their own. Sheets
    /// with a data source don't count, because they only hold what is in view.
    pub fn stored_cells(&self) -> usize {
        self.own_cells()
            .map(|cells| cells.stored_cells(0..cells.row_count(), 0..cells.n_cols()))
            .sum()
    }

    /// At least as many as [`Self::stored_cells`], without a look at the cells.
    pub fn stored_cells_at_most(&self) -> usize {
        self.own_cells().map(CellStorage::cells_with_room).sum()
    }

    fn own_cells(&self) -> impl Iterator<Item = &CellStorage> {
        SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(sheet, data)| self.tabs.is_live(sheet) && !data.cells.is_datasource_paged())
            .map(|(_, data)| &data.cells)
    }

    /// Moves the sheets in pages that have filled up to dense cells while there is
    /// room, because formulas read those fastest.
    pub(super) fn move_filled_sheets_to_dense(&mut self) {
        for sheet in SheetHandle::all(&self.sheets) {
            let cells = &self.sheets[sheet].cells;
            if !cells.is_worth_dense_cells() || !self.tabs.is_live(sheet) {
                continue;
            }

            let cell_count = cells.row_count().saturating_mul(cells.n_cols());
            if self.dense_cells_fit(Some(sheet), cell_count) {
                // Without memory for it, the sheet stays in its pages.
                _ = self.sheets[sheet].cells.convert_to_dense();
            }
        }
    }

    /// Whether dense sheets fit the dense-cell limit with one sheet, `sheet`
    /// when it exists already, holding `cells` cells densely.
    pub(super) fn dense_cells_fit(&self, sheet: Option<SheetHandle>, cells: usize) -> bool {
        cells <= self.dense_cells_left(sheet)
    }

    /// How many dense cells `sheet` can have beside those of the others.
    pub(super) fn dense_cells_left(&self, sheet: Option<SheetHandle>) -> usize {
        let others = SheetHandle::enumerate(self.sheets.iter())
            .filter(|&(other, _)| Some(other) != sheet && self.tabs.is_live(other))
            .map(|(_, data)| data.cells.dense_cells())
            .fold(0usize, usize::saturating_add);
        self.limits.dense_cells_left(others)
    }

    /// Writes the formulas of `sheets` that an edit has marked again, after a
    /// rename that changed only the case of a name.
    fn respell_changed_formulas(&mut self, sheets: &[SheetHandle]) {
        for &sheet in sheets {
            let names = NameScope::new(&self.bindings, sheet).written(self.tabs.names());
            self.sheets[sheet]
                .formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| entry.respell(&names));
        }
    }

    /// Parses the formulas again that wait for a sheet called `name`, which
    /// the workbook has now, and returns the sheets that hold them.
    fn bind_pending_sheet_formulas(&mut self, name: &str) -> Vec<SheetHandle> {
        let mut affected = Vec::new();
        for formula in self
            .formula_slots
            .unresolved_sheet_users(&sheet_name_key(name))
        {
            let Some(at) = self.formula_slots.location(formula) else {
                continue;
            };
            if let Some(entry) = self.rebound_entry(formula, at, true) {
                self.replace_bound_formula(at, entry);
            }
            if !affected.contains(&at.sheet) {
                affected.push(at.sheet);
            }
        }
        affected
    }

    pub(crate) fn is_live(&self, sheet: SheetHandle) -> bool {
        self.tabs.is_live(sheet)
    }

    /// A sheet's id is no name: a formula that read one would mean another sheet
    /// once a sheet takes that name.
    pub(crate) fn sheet_called(&self, name: &str) -> Option<SheetHandle> {
        self.tabs.called(name)
    }

    /// Binds the sheet references of a tree parsed outside a cell, such as a
    /// defined name or a measure, in place. Returns `#REF!` when the tree
    /// reads cells of a local sheet that does not exist.
    pub(super) fn resolve_sheets(&self, mut ast: Ast) -> Result<Ast, FormulaError> {
        bind_sheet_refs(&mut ast, &|name| self.sheet_called(name), &|span| {
            place_span(span, &self.tab_order())
        });
        if has_unresolved_local_cells(&ast) {
            return Err(FormulaError::Ref);
        }
        Ok(ast)
    }

    /// Live sheet handles in tab order.
    pub(crate) fn tab_order(&self) -> Cow<'_, [SheetHandle]> {
        self.tabs.order()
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
            if !self.tabs.is_live(sheet) {
                continue;
            }
            let names = NameScope::new(&self.bindings, sheet);
            let refreshed: Vec<_> = data
                .formulas
                .iter(&self.formula_slots)
                .filter(|(_, entry)| entry.ast.as_ref().is_some_and(ast_contains_sheet_span))
                .filter_map(|(key, entry)| {
                    replaced_sheet_spans(entry, key, &order, self.tabs.names(), names)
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

/// Whether pages take clearly less memory than `cells` dense ones, when only
/// `expected` of them get filled. A small sheet isn't worth the difference.
const fn is_sparse(expected: usize, cells: usize) -> bool {
    const SMALL_SHEET: usize = 1 << 16;
    cells > SMALL_SHEET && expected < cells.div_euclid(4)
}

/// Refuses a sheet with more rows or columns than Excel's has. References end
/// there, so nothing could name the cells past it. Also refuses one with more
/// places than a cell index can count, which has 32 bits in WebAssembly.
pub(super) fn check_sheet_size(rows: usize, columns: usize) -> Result<(), String> {
    let (most_rows, most_columns) = (usize_from_u32(SHEET_ROWS), usize_from_u32(SHEET_COLS));
    if rows > most_rows || columns > most_columns {
        return Err(format!(
            "{columns} columns by {rows} rows is larger than Excel's sheet, {most_columns} by {most_rows}"
        ));
    }

    // In WebAssembly the product itself can be more than a `usize` holds.
    let places = rows.checked_mul(columns).map(u32::try_from);
    if !matches!(places, Some(Ok(_))) {
        return Err(format!(
            "Its cells reach down to row {rows} and across {columns} columns. Sheetwrite can't hold \
             a sheet that is so long and so wide at once"
        ));
    }

    Ok(())
}
