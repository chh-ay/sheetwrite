//! Tables: the registry, and rebinding the formulas that use a table when
//! it changes.

use super::*;
use crate::spill::SpillRange;
use crate::tables::same_name;

const MAX_TABLES: usize = 1_024;
const MAX_TABLE_COLUMNS: usize = 16_384;
// Name and id lengths count UTF-16 code units, as the TypeScript table limits
// `maxNameLength` and `maxIdLength` do; Excel allows 255 characters a name.
const MAX_TABLE_NAME_UNITS: usize = 255;
const MAX_TABLE_ID_UNITS: usize = 128;

/// Makes the new entry of the formula in the cell it is given after a table
/// edit, reading the tables (and the defined names) of the formula's sheet as
/// they are now; `None` leaves it unchanged.
type TableRebind<'a> =
    dyn Fn(&mut FormulaEntry, AbsCellKey, NameScope<'_>) -> Option<FormulaEntry> + 'a;

/// Whether an edit gave the table or one of its columns the same name in
/// another case.
fn only_case_differs(previous: &Table, table: &Table) -> bool {
    let respelled = |old: &str, new: &str| old != new && same_name(old, new);
    respelled(&previous.name, &table.name)
        || table.columns.iter().any(|column| {
            previous
                .columns
                .iter()
                .any(|old| old.id == column.id && respelled(&old.name, &column.name))
        })
}

/// `reference`, made when the table in `slot` was `previous`, as a reference
/// to the same column of the table `names` holds now, found by its stable
/// id. `None` when the table or that column is gone.
fn refreshed_reference(
    names: NameScope<'_>,
    slot: u16,
    previous: &Table,
    reference: &StructuredRef,
) -> Option<StructuredRef> {
    let table = names.tables().get(slot)?;
    let column_id = &previous.column_at(reference.column)?.id;
    let column = table
        .columns
        .iter()
        .find(|column| column.id == *column_id)?;
    let refreshed = table.reference(slot, column, reference.section, reference.row_start)?;
    Some(StructuredRef {
        qualified: reference.qualified,
        ..refreshed
    })
}

/// Whether an edit of a table from `previous` to `table` only added rows
/// around its data, keeping its sheet, columns, names, header and totals:
/// the rows a `[@Column]` reads are still in the table, so only the
/// formulas that read whole sections need new cells.
fn rows_only_grew(previous: &Table, table: &Table) -> bool {
    let same_columns = previous.columns.len() == table.columns.len()
        && previous
            .columns
            .iter()
            .zip(&table.columns)
            .all(|(before, after)| {
                before.id == after.id && before.name == after.name && before.column == after.column
            });
    same_columns
        && previous.name == table.name
        && previous.sheet == table.sheet
        && previous.header_row == table.header_row
        && previous.totals_row == table.totals_row
        && table.row_start <= previous.row_start
        && table.row_end >= previous.row_end
}

/// The columns of a table whose first column is `col_start`, one for each
/// id and name; `None` when an id or name is empty, over-long or repeated,
/// or a name holds a character a structured reference cannot write.
fn table_columns(
    column_ids: Vec<String>,
    column_names: Vec<String>,
    col_start: usize,
) -> Option<Vec<TableColumn>> {
    let mut ids = FxHashSet::with_capacity_and_hasher(column_ids.len(), FxBuildHasher);
    let mut names = FxHashSet::with_capacity_and_hasher(column_names.len(), FxBuildHasher);
    let mut columns = Vec::with_capacity(column_ids.len());
    for (column_index, (column_id, column_name)) in
        column_ids.into_iter().zip(column_names).enumerate()
    {
        let column_key = workbook_name_key(&column_name);
        if column_id.is_empty()
            || column_id.encode_utf16().count() > MAX_TABLE_ID_UNITS
            || column_name.is_empty()
            || column_name.encode_utf16().count() > MAX_TABLE_NAME_UNITS
            || column_name.contains(['[', ']', ','])
            || column_name.starts_with(['@', '#'])
            || !ids.insert(workbook_name_key(&column_id))
            || !names.insert(column_key)
        {
            return None;
        }
        columns.push(TableColumn {
            id: column_id,
            name: column_name,
            column: col_start as u32 + column_index as u32,
        });
    }
    Some(columns)
}

#[wasm_bindgen]
impl CellStore {
    /// Add the table `id`, or replace it, over the cells
    /// `row_start..=row_end`, `col_start..=col_end` of `sheet`: one column
    /// per entry of `column_ids`, named by `column_names`, with an optional
    /// header row and totals row. The formulas that use the table, or that
    /// waited for a table of this name, are bound again. Rejects an empty
    /// or over-long id or name, a name that is not formula-safe or that a
    /// defined name or another table has, a removed sheet, a range outside
    /// the sheet or whose width differs from the column count, repeated
    /// column ids or names, and a range that overlaps another table.
    #[wasm_bindgen(js_name = setTable)]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "wasm-bindgen export: JS passes flat scalars, typed arrays and booleans"
    )]
    pub fn set_table(
        &mut self,
        id: &str,
        name: &str,
        sheet: u32,
        row_start: usize,
        col_start: usize,
        row_end: usize,
        col_end: usize,
        header_row: bool,
        totals_row: bool,
        column_ids: Vec<String>,
        column_names: Vec<String>,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let existing = self.bindings.tables.with_id(id).map(|(slot, _)| slot);
        if (existing.is_none() && self.bindings.tables.len() >= MAX_TABLES)
            || id.is_empty()
            || id.encode_utf16().count() > MAX_TABLE_ID_UNITS
            || name.is_empty()
            || name.encode_utf16().count() > MAX_TABLE_NAME_UNITS
            || column_ids.is_empty()
            || column_ids.len() > MAX_TABLE_COLUMNS
            || column_ids.len() != column_names.len()
            || !self.is_live(handle)
            || row_start > row_end
            || col_start > col_end
            || row_end >= self.sheets[handle].cells.row_count()
            || col_end >= self.sheets[handle].cells.n_cols()
            || col_end - col_start + 1 != column_ids.len()
            || (header_row && totals_row && row_start == row_end)
            || !matches!(parse(name), Ok(Ast::Name(_)))
        {
            return false;
        }
        let name_key = workbook_name_key(name);
        if self.bindings.names.defines(&name_key) {
            return false;
        }
        if self
            .bindings
            .tables
            .named(name)
            .is_some_and(|(_, table)| table.id != id)
        {
            return false;
        }
        let Some(columns) = table_columns(column_ids, column_names, col_start) else {
            return false;
        };
        let definition = Table {
            id: id.to_owned(),
            name: name.to_owned(),
            sheet: handle,
            row_start: row_start as u32,
            col_start: col_start as u32,
            row_end: row_end as u32,
            col_end: col_end as u32,
            header_row,
            totals_row,
            columns,
        };
        if self.bindings.tables.iter().any(|(_, other)| {
            other.id != id
                && other.sheet == definition.sheet
                && definition.row_start <= other.row_end
                && definition.row_end >= other.row_start
                && definition.col_start <= other.col_end
                && definition.col_end >= other.col_start
        }) {
            return false;
        }
        let (slot, previous) = match existing {
            Some(slot) => (slot, self.bindings.tables.replace(slot, definition)),
            None => (self.bindings.tables.insert(definition), None),
        };
        self.after_table_edit(slot, previous.as_ref());
        self.invalidate_table_pivots();
        self.recompute_all_sheets();
        true
    }

    /// Remove the table `id`. Its references in formulas become `#REF!`.
    /// Returns whether the table existed.
    #[wasm_bindgen(js_name = removeTable)]
    pub fn remove_table(&mut self, id: &str) -> bool {
        let Some(slot) = self.bindings.tables.with_id(id).map(|(slot, _)| slot) else {
            return false;
        };
        let removed = self.bindings.tables.remove(slot);
        self.after_table_edit(slot, removed.as_ref());
        self.invalidate_table_pivots();
        self.recompute_all_sheets();
        true
    }
}

impl CellStore {
    /// Follow an edit of the table in `slot`, which held `replaced` (`None`
    /// for a new table): refresh the cells of the formulas that use it, by
    /// stable column id, and bind the formulas whose table reference waited
    /// for a table. Only those formulas change; their reads are patched in
    /// the dependency index and they recalculate. A defined name's formula
    /// uses tables through expansions the index does not list, so the users
    /// of such names are bound again too.
    pub(super) fn after_table_edit(&mut self, slot: u16, replaced: Option<&Table>) {
        self.recheck_spills_at(slot, replaced);

        if let Some(previous) = replaced {
            self.refresh_table_users(slot, previous);
        }
        // The formulas holding a table reference that no table bound may
        // bind now. Their text stays as typed.
        let waiting = self.formula_slots.unbound_table_users();
        self.rebind_table_users(waiting, &|entry, location, names| {
            entry.bind_tables(location, names)
        });
        let mut changed = Vec::new();
        self.add_names_over_tables(&mut changed);
        self.rebind_name_users(changed);
    }

    /// Whether a spill over `range` of `sheet` starts in a table or reaches
    /// one, which Excel refuses. A result of one cell is no spill.
    pub(crate) fn spill_meets_table(&self, sheet: SheetHandle, range: SpillRange) -> bool {
        !range.is_anchor_only()
            && self.bindings.tables.iter().any(|(_, table)| {
                table.sheet == sheet
                    && table.row_start <= range.row_end
                    && table.row_end >= range.anchor.0
                    && table.col_start <= range.col_end
                    && table.col_end >= range.anchor.1
            })
    }

    /// Recalculates the spills that meet the table in `slot`, or met it when
    /// it was `replaced`: a table blocks them only while it is there.
    fn recheck_spills_at(&mut self, slot: u16, replaced: Option<&Table>) {
        let current = self.bindings.tables.get(slot);

        for table in replaced.into_iter().chain(current) {
            let cells = DirtyRect {
                row_start: table.row_start,
                col_start: table.col_start,
                row_end: table.row_end,
                col_end: table.col_end,
            };
            let data = &mut self.sheets[table.sheet];
            let mut anchors = Vec::new();

            data.spill
                .for_each_anchor_intersecting(&[cells], |anchor| anchors.push(anchor));
            data.formulas.mark_cells_dirty(anchors);
        }
    }

    /// Refreshes the cells of the formulas that use the table in `slot`,
    /// which was `previous`, by stable column id.
    fn refresh_table_users(&mut self, slot: u16, previous: &Table) {
        let own_rows = !self
            .bindings
            .tables
            .get(slot)
            .is_some_and(|table| rows_only_grew(previous, table));
        let users = self.formula_slots.table_users(slot, own_rows);
        let respelled = self
            .bindings
            .tables
            .get(slot)
            .is_some_and(|table| only_case_differs(previous, table));
        let renamed = if respelled { users.clone() } else { Vec::new() };
        self.rebind_table_users(users, &|entry, _, names| {
            let refresh =
                |reference: &StructuredRef| refreshed_reference(names, slot, previous, reference);
            entry.refresh_table(slot, names, &refresh)
        });
        let names = NameScope::new(&self.bindings, SheetHandle::NONE).written(&self.sheet_names);
        for formula in renamed {
            if let Some(entry) = self.formula_slots.get_mut(formula) {
                entry.respell(&names);
            }
        }
    }

    /// Give each of `formulas` the entry `rebind` makes of it, if any, through
    /// [`Self::replace_bound_formula`].
    /// Out of line, so the two table passes share one copy of the loop.
    #[inline(never)]
    fn rebind_table_users(&mut self, formulas: Vec<FormulaId>, rebind: &TableRebind<'_>) {
        for formula in formulas {
            let Some(location) = self.formula_slots.location(formula) else {
                continue;
            };
            let names = NameScope::new(&self.bindings, location.sheet);
            let origin = (location.row, location.column);
            let rebound = self.formula_slots.get_mut(formula).and_then(|entry| {
                crate::eval::place::with_formula_origin(origin, || rebind(entry, location, names))
            });
            if let Some(entry) = rebound {
                self.replace_bound_formula(location, entry);
            }
        }
    }
}
