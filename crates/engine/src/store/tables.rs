//! Tables: the registry, and rebinding the formulas that use a table when
//! it changes.

mod from_document;
mod header_text;
mod saved_headers;

pub(in crate::store) use header_text::header_text;

use sheetwrite_base::{same_name, Axis, LineShift};
use sheetwrite_document::{
    ColumnId, DocumentObject, DocumentRefusal, HeaderText, MadeBy, ObjectChange, ObjectChanges,
    ObjectId, ObjectKey, ObjectScope, ObjectType, Table as TableInDocument,
    TableColumn as ColumnInDocument, TableColumns, TableName,
};

use super::lost_formulas::CellBefore;
use super::names::Bindings;
use super::*;
use crate::convert::usize_from_u32;
use crate::spill::SpillRange;
use crate::tables::TableEdit;
pub(super) use from_document::tables_among;

const MAX_TABLES: usize = 1_024;

/// Why a table isn't set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TableRefusal {
    TooMany,
    Name,
    /// It's gone, or the table is on another one.
    Sheet,
    BeyondSheet,
    Document(DocumentRefusal),
}

impl TableRefusal {
    pub(crate) const fn message(&self) -> &'static str {
        match self {
            Self::TooMany => "The workbook has too many tables.",
            Self::Name => "Formulas can't read its name.",
            Self::Sheet
            | Self::Document(DocumentRefusal::Tab(_) | DocumentRefusal::NoSuchSheet(_)) => {
                "Its sheet isn't there."
            }
            Self::Document(DocumentRefusal::SheetWithoutCells(_)) => "A dashboard has no cells.",
            Self::BeyondSheet => "It's larger than its sheet.",
            Self::Document(DocumentRefusal::Object(refusal)) => refusal.message(),
        }
    }
}

/// What a formula reads whose table is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WithoutTable {
    /// The same cells, by a plain reference: when a change to objects removes the table, as
    /// turning it into cells, undoing a new one or going back to an older version do.
    ItsCells,
    /// `#REF!`: when a move takes the table away, with its cells or under others.
    Nothing,
}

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

/// `reference` of a formula in row `row`, made when the table was `previous`,
/// as a reference to the same columns of the table `names` holds now, found
/// by their stable ids. `None` when the table or a column is gone.
fn refreshed_reference(
    names: NameScope<'_>,
    previous: &Table,
    reference: &StructuredRef,
    row: u32,
) -> Option<StructuredRef> {
    let table = names.tables().get(reference.table)?;
    let columns = reference.columns().try_map(|column| {
        let id = &previous.column_at(u32::from(column))?.id;
        table.columns.iter().find(|candidate| candidate.id == *id)
    })?;
    let spelled = (reference.section, reference.form);
    Some(table.reference(reference.table, columns, spelled, row))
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

/// `None` when an id or a name is empty, too long or there twice.
fn table_columns(ids: &[String], names: &[String]) -> Option<TableColumns> {
    let columns = ids.iter().zip(names).map(|(id, name)| {
        Some(ColumnInDocument {
            id: ColumnId::new(id)?,
            name: HeaderText::new(name)?,
            formula: None,
            hidden_total: None,
        })
    });

    (ids.len() == names.len())
        .then(|| columns.collect::<Option<Vec<_>>>())
        .flatten()
        .and_then(TableColumns::new)
}

impl CellStore {
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "takes its JavaScript export's flat arguments"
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
        made_by: MadeBy,
    ) -> bool {
        if row_start > row_end || col_start > col_end {
            return false;
        }

        let corners = [row_start, col_start, row_end, col_end].map(crate::convert::u32_from_usize);
        let [first_row, first_column, last_row, last_column] = corners;
        let described = (|| {
            Some(TableInDocument {
                id: ObjectId::new(id)?,
                name: TableName::new(name)?,
                area: area_between((first_row, first_column), (last_row, last_column))?,
                hides_header: !header_row,
                has_totals: totals_row,
                had_totals: false,
                columns: table_columns(&column_ids, &column_names)?,
                last_removed_number: None,
                style: None,
                filter: None,
                sort_keys: None,
            })
        })();
        let Some(table) = described else {
            return false;
        };

        let on_sheet = SheetHandle::from_raw(sheet);
        let whole = match self.table_with_id(on_sheet, id) {
            Some(before) => table.with_the_rest_of(before),
            None => table,
        };
        self.put_table(on_sheet, whole, made_by).is_ok()
    }

    /// Puts the table on the sheet, new or in place of the one with its id.
    pub(crate) fn put_table(
        &mut self,
        sheet: SheetHandle,
        table: TableInDocument,
        made_by: MadeBy,
    ) -> Result<(), TableRefusal> {
        let tables = &self.bindings.tables;
        let known_on = tables.with_id(table.id.as_str()).map(|(_, own)| own.sheet);
        if known_on.is_none() && tables.len() >= MAX_TABLES {
            return Err(TableRefusal::TooMany);
        }
        if known_on.is_some_and(|own| own != sheet) || !self.is_live(sheet) {
            return Err(TableRefusal::Sheet);
        }
        if !matches!(parse(table.name.as_str()), Ok(Ast::Name(_))) {
            return Err(TableRefusal::Name);
        }

        let cells = &self.sheets[sheet].cells;
        let last = table.area.last();
        if !cells.is_inside(
            usize_from_u32(last.row.index()),
            usize_from_u32(last.col.index()),
        ) {
            return Err(TableRefusal::BeyondSheet);
        }

        let scope = self.scope_of_sheet(sheet).ok_or(TableRefusal::Sheet)?;
        let object = DocumentObject::Table(Box::new(table));
        let key = ObjectKey::of(&object, &scope);
        let changes = ObjectChanges::of_one(&scope, object).into();
        self.change_document(changes, made_by, WithoutTable::ItsCells)
            .map_err(TableRefusal::Document)?;
        self.recompute_all_sheets();
        if known_on.is_none() {
            self.check_headers_of(key);
        }

        Ok(())
    }

    pub(crate) fn table_on(&self, sheet: SheetHandle, name: &str) -> Option<&TableInDocument> {
        let (_, found) = self.bindings.tables.named(name)?;
        self.table_with_id(sheet, &found.id)
    }

    fn table_with_id(&self, sheet: SheetHandle, id: &str) -> Option<&TableInDocument> {
        let key = self.table_key(sheet, id)?;
        let DocumentObject::Table(table) = self.document().objects().object(&key)? else {
            return None;
        };

        Some(table)
    }

    pub fn has_table(&self, id: &str) -> bool {
        self.bindings.tables.with_id(id).is_some()
    }

    pub fn remove_table(&mut self, id: &str) -> bool {
        let known_on = self
            .bindings
            .tables
            .with_id(id)
            .map(|(_, table)| table.sheet);
        let Some(key) = known_on.and_then(|sheet| self.table_key(sheet, id)) else {
            return false;
        };

        let is_removed =
            ObjectChanges::new(vec![ObjectChange::Remove(key)]).is_some_and(|changes| {
                self.change_document(changes.into(), MadeBy::ThisPerson, WithoutTable::ItsCells)
                    .is_ok()
            });
        if is_removed {
            self.recompute_all_sheets();
        }

        is_removed
    }

    fn scope_of_sheet(&self, sheet: SheetHandle) -> Option<ObjectScope> {
        self.tabs.id(sheet).cloned().map(ObjectScope::Sheet)
    }

    fn table_key(&self, sheet: SheetHandle, id: &str) -> Option<ObjectKey> {
        Some(ObjectKey {
            scope: self.scope_of_sheet(sheet)?,
            object_type: ObjectType::Table,
            id: ObjectId::new(id)?,
        })
    }
}

impl CellStore {
    /// Has the formulas follow the tables among changed objects. Returns those that
    /// changing the tables back doesn't restore, such as `Sales[Units]` after that column
    /// left the table.
    pub(super) fn tables_have_changed(
        &mut self,
        before: &ObjectChanges,
        without: WithoutTable,
    ) -> Vec<CellBefore> {
        let keys = tables_among(before);
        let users = self.users_of_reduced_tables(&keys);
        let edits = self.read_changed_tables(&keys);
        self.after_table_edits(&edits, without);

        self.changed_since(users)
    }

    /// Those whose cells hold something else by now.
    pub(crate) fn changed_since(&self, mut before: Vec<CellBefore>) -> Vec<CellBefore> {
        let text_now = |at: AbsCellKey| {
            let (row, column) = at.local();
            self.formula_source(at.sheet.raw(), usize_from_u32(row), usize_from_u32(column))
        };
        before.retain(|cell| text_now(cell.at).as_ref() != Some(&cell.source));
        before
    }

    /// For a move whose objects are in their new places, but not yet its cells.
    pub(crate) fn users_of_tables_reduced_along(&self) -> Vec<CellBefore> {
        self.objects_changed_along().map_or_else(Vec::new, |moved| {
            self.users_of_reduced_tables(&tables_among(&moved.previous))
        })
    }

    /// Before the tables are read again: the formulas are written with their names.
    fn users_of_reduced_tables(&self, keys: &[ObjectKey]) -> Vec<CellBefore> {
        let reduced = keys.iter().filter_map(|key| {
            let (slot, table) = self.bindings.tables.with_id(key.id.as_str())?;
            let after = self.table_from_document(key);
            let is_whole = after.is_some_and(|now| now.has_all_of(table));
            (!is_whole).then_some(slot)
        });

        self.table_users_as_written(reduced)
    }

    /// The formulas that use the tables in `slots`, with their text.
    fn table_users_as_written(&self, slots: impl Iterator<Item = u16>) -> Vec<CellBefore> {
        let names = self.written_names();
        let users = slots.flat_map(|slot| self.formula_slots.table_users(slot, true));

        users
            .filter_map(|formula| {
                let entry = self.formula_slots.get(formula)?;

                Some(CellBefore {
                    at: self.formula_slots.location(formula)?,
                    source: entry.source(&names).into_owned(),
                })
            })
            .collect()
    }

    /// Follow edits of tables: refresh the cells of the formulas that use them, by
    /// stable column id, and bind the formulas whose table reference waited
    /// for a table. Only those formulas change; their reads are patched in
    /// the dependency index and they recalculate. A defined name's formula
    /// uses tables through expansions the index does not list, so the users
    /// of such names are bound again too.
    pub(super) fn after_table_edits(&mut self, edits: &[TableEdit], without: WithoutTable) {
        if edits.is_empty() {
            return;
        }

        for TableEdit { slot, previous } in edits {
            self.recheck_spills_at(*slot, previous.as_ref());
            if let Some(table) = previous {
                self.refresh_table_users(*slot, table, without);
            }
        }
        // The formulas holding a table reference that no table bound may
        // bind now. Their text stays as typed.
        let waiting = self.formula_slots.unbound_table_users();
        self.rebind_table_users(waiting, &|entry, location, names| {
            entry.bind_tables(location, names)
        });
        // A formula that used the name of a new table before the table was
        // there holds it as an undefined name.
        let mut changed = Vec::new();
        for TableEdit { slot, .. } in edits {
            let Bindings { names, tables } = &mut self.bindings;
            changed.extend(tables.get(*slot).and_then(|table| {
                let key = workbook_name_key(&table.name);
                names.settled().id(&key)
            }));
        }

        self.add_names_over_tables(&mut changed);
        self.rebind_name_users(&changed);
        self.invalidate_table_pivots();
    }

    pub(super) fn read_last_moved_tables(&mut self) -> Vec<TableEdit> {
        let Some(moved) = self.objects_changed_along() else {
            return Vec::new();
        };

        self.read_changed_tables(&tables_among(&moved.previous))
    }

    /// The tables that whole lines have moved, for [`Self::move_with_objects`]: the
    /// references in the formulas name the columns where they are now.
    ///
    /// Adds the formulas to `lost_cells` that lose a table without losing cells, such as
    /// `Sales[#Totals]` of a table without totals.
    pub(super) fn read_shifted_tables(
        &mut self,
        sheet: SheetHandle,
        shift: LineShift,
        lost_cells: &mut Vec<CellBefore>,
    ) -> Vec<TableEdit> {
        self.note_users_of_lost_tables(sheet, shift, lost_cells);
        let mut edits = self.read_last_moved_tables();
        let edited: FxHashSet<_> = edits.iter().map(|edit| edit.slot).collect();
        // Rows that trade places inside a table don't change it. But the references of
        // formulas are ranges, whose edge goes along with a moved row.
        let is_move = matches!(shift, LineShift::Move(_));

        let tables = &self.bindings.tables;
        edits.retain(|edit| tables.get(edit.slot).is_none());
        edits.extend(tables.iter().filter_map(|(slot, table)| {
            let is_stale = edited.contains(&slot) || (is_move && table.sheet == sheet);

            is_stale.then(|| TableEdit {
                slot,
                previous: Some(table.clone()),
            })
        }));

        edits
    }

    /// Before the tables are read again: the formulas are written with their names.
    fn note_users_of_lost_tables(
        &self,
        sheet: SheetHandle,
        shift: LineShift,
        lost_cells: &mut Vec<CellBefore>,
    ) {
        let Some(moved) = self.objects_changed_along() else {
            return;
        };

        let keys = tables_among(&moved.previous);
        let gone = keys
            .iter()
            .filter(|key| self.document().objects().object(key).is_none())
            .filter_map(|key| self.bindings.tables.with_id(key.id.as_str()));
        let back = shift.reversed();
        let place_before = |mut at: AbsCellKey| {
            if at.sheet == sheet {
                let line = match shift.axis() {
                    Axis::Row => &mut at.row,
                    Axis::Column => &mut at.column,
                };
                *line = back.carry_line(*line).unwrap_or(*line);
            }

            at
        };

        let users = self.table_users_as_written(gone.map(|(slot, _)| slot));
        lost_cells.extend(users.into_iter().map(|cell| CellBefore {
            at: place_before(cell.at),
            ..cell
        }));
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
    fn refresh_table_users(&mut self, slot: u16, previous: &Table, without: WithoutTable) {
        // Its cells can be gone with their sheet.
        let reads_cells = without == WithoutTable::ItsCells
            && self.bindings.tables.get(slot).is_none()
            && self.is_live(previous.sheet);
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
        self.rebind_table_users(users, &|entry, location, names| {
            let refresh = |reference: &StructuredRef| {
                let plain = reads_cells.then(|| reference.as_plain());
                let refreshed = || refreshed_reference(names, previous, reference, location.row);
                plain
                    .or_else(|| refreshed().map(Ast::Structured))
                    .unwrap_or(Ast::InvalidRef)
            };
            entry.refresh_table(slot, names, &refresh)
        });
        let names = NameScope::new(&self.bindings, SheetHandle::NONE).written(self.tabs.names());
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
