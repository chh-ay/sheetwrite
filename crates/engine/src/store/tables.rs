//! Tables: the registry, and rebinding the formulas that use a table when
//! it changes.

mod from_document;

use sheetwrite_base::{Axis, LineShift};
use sheetwrite_document::{
    ColumnId, DocumentObject, HeaderText, MadeBy, ObjectChange, ObjectChanges, ObjectId, ObjectKey,
    ObjectScope, ObjectType, Table as TableInDocument, TableColumn as ColumnInDocument,
    TableColumns, TableName,
};

use super::lost_formulas::CellBefore;
use super::names::Bindings;
use super::*;
use crate::calc::same_name;
use crate::spill::SpillRange;
use crate::tables::TableEdit;
pub(super) use from_document::tables_among;

const MAX_TABLES: usize = 1_024;
/// The document allows a whole cell's text. What Excel does with a longer header isn't recorded.
const COLUMN_NAME_UNITS_MAX: usize = 255;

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

/// `A1` or `R1C1`, also past the end of a sheet. A saved table can't be named so either.
fn reads_as_cell(name: &str) -> bool {
    let is_number = |digits: &str| {
        !digits.starts_with('0')
            && !digits.is_empty()
            && digits.bytes().all(|digit| digit.is_ascii_digit())
    };
    let lower = name.to_ascii_lowercase();
    let numbers = lower
        .strip_prefix('r')
        .and_then(|rest| rest.split_once('c'));
    let column = lower.trim_end_matches(|character: char| character.is_ascii_digit());

    numbers.is_some_and(|(row, column)| is_number(row) && is_number(column))
        || (1..=3).contains(&column.len())
            && column.bytes().all(|letter| letter.is_ascii_lowercase())
            && lower.strip_prefix(column).is_some_and(is_number)
}

/// `None` when an id or a name is empty, too long or there twice.
fn table_columns(ids: &[String], names: &[String]) -> Option<TableColumns> {
    let columns = ids.iter().zip(names).map(|(id, name)| {
        Some(ColumnInDocument {
            id: ColumnId::new(id)?,
            name: HeaderText::new(name)?,
            total: None,
        })
    });
    let fits = |name: &String| name.encode_utf16().count() <= COLUMN_NAME_UNITS_MAX;

    (ids.len() == names.len() && names.iter().all(fits))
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
        let handle = SheetHandle::from_raw(sheet);
        let tables = &self.bindings.tables;
        let known_on = tables.with_id(id).map(|(_, table)| table.sheet);
        if (known_on.is_none() && tables.len() >= MAX_TABLES)
            || known_on.is_some_and(|sheet| sheet != handle)
            || !self.is_live(handle)
            || row_start > row_end
            || col_start > col_end
            || row_end >= self.sheets[handle].cells.row_count()
            || col_end >= self.sheets[handle].cells.n_cols()
            || !matches!(parse(name), Ok(Ast::Name(_)))
            || reads_as_cell(name)
            // The document doesn't have the defined names yet.
            || self.bindings.names.defines(&workbook_name_key(name))
        {
            return false;
        }

        let corners = [row_start, col_start, row_end, col_end].map(crate::convert::u32_from_usize);
        let [first_row, first_column, last_row, last_column] = corners;
        let checked = (|| {
            Some(TableInDocument {
                id: ObjectId::new(id)?,
                name: TableName::new(name)?,
                area: area_between((first_row, first_column), (last_row, last_column))?,
                hides_header: !header_row,
                has_totals: totals_row,
                columns: table_columns(&column_ids, &column_names)?,
                style: None,
                filter: None,
                sort_keys: None,
            })
        })();
        let Some((table, scope)) = checked.zip(self.scope_of_sheet(handle)) else {
            return false;
        };

        let put = ObjectChange::Put {
            scope,
            object: DocumentObject::Table(Box::new(table)),
        };
        self.change_tables(vec![put], made_by)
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

        self.change_tables(vec![ObjectChange::Remove(key)], MadeBy::ThisPerson)
    }

    /// Whether the document takes the changes. Then everything is calculated.
    fn change_tables(&mut self, list: Vec<ObjectChange>, made_by: MadeBy) -> bool {
        let made = ObjectChanges::new(list)
            .is_some_and(|changes| self.change_document_objects(changes, made_by).is_ok());
        if made {
            self.recompute_all_sheets();
        }

        made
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
    /// Has the formulas follow the tables among changed objects.
    pub(super) fn tables_have_changed(&mut self, before: &ObjectChanges) {
        let edits = self.read_changed_tables(&tables_among(before));
        self.after_table_edits(&edits);
    }

    /// Follow edits of tables: refresh the cells of the formulas that use them, by
    /// stable column id, and bind the formulas whose table reference waited
    /// for a table. Only those formulas change; their reads are patched in
    /// the dependency index and they recalculate. A defined name's formula
    /// uses tables through expansions the index does not list, so the users
    /// of such names are bound again too.
    pub(super) fn after_table_edits(&mut self, edits: &[TableEdit]) {
        if edits.is_empty() {
            return;
        }

        for TableEdit { slot, previous } in edits {
            self.recheck_spills_at(*slot, previous.as_ref());
            if let Some(table) = previous {
                self.refresh_table_users(*slot, table);
                self.rename_table_in_named_formulas(*slot, table);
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
        let Some(moved) = self.last_moved_objects() else {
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
        let Some(moved) = self.last_moved_objects() else {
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
        let names = self.written_names();

        let users = gone.flat_map(|(slot, _)| self.formula_slots.table_users(slot, true));
        lost_cells.extend(users.filter_map(|formula| {
            let entry = self.formula_slots.get(formula)?;

            Some(CellBefore {
                at: place_before(self.formula_slots.location(formula)?),
                source: entry.source(&names).into_owned(),
            })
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
        self.rebind_table_users(users, &|entry, location, names| {
            let refresh = |reference: &StructuredRef| {
                refreshed_reference(names, previous, reference, location.row)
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
