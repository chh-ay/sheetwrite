//! The workbook's tables, kept in numbered slots. A bound table reference in
//! a formula names its table by slot, so the table and column names live
//! once, here, and an edit of a table finds the formulas that use it through
//! the store's users index instead of walking every formula.

use std::cell::Cell;

use rustc_hash::FxHashMap;

use crate::calc::{
    same_name, RowSpan, StructuredRef, TableColumns, TableRefForm, TableRows, WrittenTableRef,
};
use crate::convert::{u16_from_u32, u16_from_usize};
use crate::sheet_handle::SheetHandle;
use crate::types::AbsCellKey;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TableColumn {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) column: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Table {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) sheet: SheetHandle,
    pub(crate) row_start: u32,
    pub(crate) col_start: u32,
    pub(crate) row_end: u32,
    pub(crate) col_end: u32,
    pub(crate) header_row: bool,
    pub(crate) totals_row: bool,
    pub(crate) columns: Vec<TableColumn>,
}

impl Table {
    /// The rows between the header row and the totals row, if any.
    pub(crate) fn body_rows(&self) -> Option<(u32, u32)> {
        let start = self.row_start + u32::from(self.header_row);
        let end = self.row_end.checked_sub(u32::from(self.totals_row))?;
        (start <= end).then_some((start, end))
    }

    /// The rows `section` covers; `row` is the formula's own row, which a
    /// `[@Column]` reads.
    fn section_rows(&self, section: TableRows, row: u32) -> RowSpan {
        let body = self.body_rows();
        let rows = match section {
            TableRows::Unwritten | TableRows::Data => body,
            TableRows::All => Some((self.row_start, self.row_end)),
            TableRows::Headers => self.header_row.then_some((self.row_start, self.row_start)),
            TableRows::Totals => self.totals_row.then_some((self.row_end, self.row_end)),
            TableRows::HeadersAndData => body.map(|(_, last)| (self.row_start, last)),
            TableRows::DataAndTotals => body.map(|(first, _)| (first, self.row_end)),
            TableRows::ThisRow => body
                .filter(|&(first, last)| (first..=last).contains(&row))
                .map(|_| (row, row)),
        };
        rows.map_or(RowSpan::NONE, |(first, last)| RowSpan::through(first, last))
    }

    /// Whether cell `at` is in the table, header and totals included.
    pub(crate) fn contains(&self, at: AbsCellKey) -> bool {
        at.sheet == self.sheet
            && (self.row_start..=self.row_end).contains(&at.row)
            && (self.col_start..=self.col_end).contains(&at.column)
    }

    pub(crate) fn column_named(&self, name: &str) -> Option<&TableColumn> {
        self.columns
            .iter()
            .find(|column| same_name(&column.name, name))
    }

    pub(crate) fn column_at(&self, column: u32) -> Option<&TableColumn> {
        self.columns
            .iter()
            .find(|table_column| table_column.column == column)
    }

    /// The reference to `columns` of this table, in slot `slot`, that a
    /// formula in row `row` writes as `form` with `section`.
    pub(crate) fn reference(
        &self,
        slot: u16,
        columns: TableColumns<&TableColumn>,
        (section, form): (TableRows, TableRefForm),
        row: u32,
    ) -> StructuredRef {
        let (first, last) = match columns {
            TableColumns::Whole => (self.col_start, self.col_end),
            TableColumns::One(only) => (only.column, only.column),
            TableColumns::Span(first, last) => (first.column, last.column),
        };
        StructuredRef {
            sheet: self.sheet,
            rows: self.section_rows(section, row),
            col_start: u16_from_u32(first),
            col_end: u16_from_u32(last),
            table: slot,
            section,
            form,
        }
    }
}

/// A table that was read again. The formulas that use it have to follow.
#[derive(Debug)]
pub(crate) struct TableEdit {
    pub(crate) slot: u16,
    /// The table whose columns the formulas name by their places; `None` for a new
    /// one.
    pub(crate) previous: Option<Table>,
}

/// Tables by slot. A removed table's slot stays with its id: an edit that is taken
/// back restores formulas that name the slot. Names are found by scanning the few
/// tables of a workbook, the last table found first, so a column of formulas that
/// name one table builds no name key, and the store needs no map by name.
#[derive(Clone, Default)]
pub(crate) struct TableSlots {
    slots: Vec<Option<Table>>,
    /// Of removed tables, too.
    slot_by_id: FxHashMap<String, u16>,
    last_named: Cell<Option<u16>>,
}

/// A table with the name of its sheet in place of the number, which another store can give to
/// another sheet.
pub(crate) struct TableInWords<'t> {
    sheet_name: &'t str,
    table: &'t Table,
}

impl PartialEq for TableInWords<'_> {
    fn eq(&self, other: &Self) -> bool {
        let Table {
            id,
            name,
            sheet: _, // compared by its name
            row_start,
            col_start,
            row_end,
            col_end,
            header_row,
            totals_row,
            columns,
        } = self.table;
        let there = other.table;
        self.sheet_name == other.sheet_name
            && (id, name, columns) == (&there.id, &there.name, &there.columns)
            && (row_start, col_start) == (&there.row_start, &there.col_start)
            && (row_end, col_end) == (&there.row_end, &there.col_end)
            && (header_row, totals_row) == (&there.header_row, &there.totals_row)
    }
}

impl TableSlots {
    /// The number of live tables.
    pub(crate) fn len(&self) -> usize {
        self.iter().count()
    }

    pub(crate) fn get(&self, slot: u16) -> Option<&Table> {
        self.slots.get(usize::from(slot))?.as_ref()
    }

    /// The table named `name`, compared as `workbook_name_key` compares.
    pub(crate) fn named(&self, name: &str) -> Option<(u16, &Table)> {
        let last = self
            .last_named
            .get()
            .and_then(|slot| Some((slot, self.get(slot)?)));
        if let Some(found) = last.filter(|(_, table)| same_name(&table.name, name)) {
            return Some(found);
        }
        let found = self
            .iter()
            .find(|(_, table)| same_name(&table.name, name))?;
        self.last_named.set(Some(found.0));
        Some(found)
    }

    pub(crate) fn with_id(&self, id: &str) -> Option<(u16, &Table)> {
        let slot = *self.slot_by_id.get(id)?;

        Some((slot, self.get(slot)?))
    }

    /// In the order of the ids, whatever slots they have.
    pub(crate) fn in_words<'t>(&'t self, sheet_names: &'t [String]) -> Vec<TableInWords<'t>> {
        let tables = self.iter().map(|(_, table)| TableInWords {
            sheet_name: &sheet_names[table.sheet],
            table,
        });
        let mut words: Vec<_> = tables.collect();
        words.sort_unstable_by(|one, other| one.table.id.cmp(&other.table.id));
        words
    }

    /// Live tables in slot order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (u16, &Table)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(slot, table)| Some((u16_from_usize(slot), table.as_ref()?)))
    }

    /// Bind the table reference `written`, for a formula in the cell `at`.
    /// An unqualified reference names the one table that holds the cell, and
    /// a `[@Column]` reads the cell's row. `None` when no table or column
    /// matches.
    pub(crate) fn bind(
        &self,
        written: &WrittenTableRef<'_>,
        at: AbsCellKey,
    ) -> Option<StructuredRef> {
        let (slot, table) = if let Some(name) = &written.table {
            self.named(name)?
        } else {
            let mut holding = self.iter().filter(|(_, table)| table.contains(at));
            let only = holding.next()?;
            if holding.next().is_some() {
                return None;
            }
            only
        };
        let columns = written
            .brackets
            .columns
            .as_ref()
            .try_map(|name| table.column_named(name))?;
        let spelled = (written.brackets.rows, TableRefForm::of(written));
        Some(table.reference(slot, columns, spelled, at.row))
    }

    /// Puts the table into the slot of its id; `None` when every slot belongs to
    /// another id.
    pub(crate) fn put(&mut self, table: Table) -> Option<TableEdit> {
        if let Some(&slot) = self.slot_by_id.get(&table.id) {
            let previous = self.slots[usize::from(slot)].replace(table);
            return Some(TableEdit { slot, previous });
        }

        let slot = u16::try_from(self.slots.len()).ok()?;
        self.slot_by_id.insert(table.id.clone(), slot);
        self.slots.push(Some(table));

        Some(TableEdit {
            slot,
            previous: None,
        })
    }

    pub(crate) fn remove(&mut self, slot: u16) -> Option<Table> {
        self.slots.get_mut(usize::from(slot))?.take()
    }

    /// Whether there was one.
    pub(crate) fn remove_on_sheet(&mut self, sheet: SheetHandle) -> bool {
        let mut had_one = false;
        for slot in &mut self.slots {
            had_one |= slot.take_if(|table| table.sheet == sheet).is_some();
        }

        had_one
    }
}
