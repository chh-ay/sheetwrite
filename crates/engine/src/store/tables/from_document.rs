//! The document holds the tables, and decides where they go when cells move. Here is
//! what formulas need of them, which is read again when a table changes.

use sheetwrite_document::document::DocumentObject;
use sheetwrite_document::document::ObjectChanges;
use sheetwrite_document::document::ObjectKey;
use sheetwrite_document::document::ObjectScope;
use sheetwrite_document::document::ObjectType;
use sheetwrite_document::table::Table as TableInDocument;

use crate::sheet::sheet_handle::SheetHandle;
use crate::store::tables::table_slots::Table;
use crate::store::tables::table_slots::TableColumn;
use crate::store::tables::table_slots::TableEdit;
use crate::store::CellStore;

fn table_in(object: &DocumentObject) -> Option<&TableInDocument> {
    if let DocumentObject::Table(table) = object {
        Some(table)
    } else {
        None
    }
}

/// The tables among objects that have changed.
pub(in crate::store) fn tables_among(before: &ObjectChanges) -> Vec<ObjectKey> {
    let keys = before.iter().map(|(key, _)| key);

    keys.filter(|key| key.object_type == ObjectType::Table)
        .cloned()
        .collect()
}

impl CellStore {
    /// Reads tables again from the document. Leaves out those that are as before.
    pub(in crate::store) fn read_changed_tables(&mut self, keys: &[ObjectKey]) -> Vec<TableEdit> {
        let mut edits = Vec::with_capacity(keys.len());
        let mut gone = Vec::new();

        for key in keys {
            let Some(table) = self.table_from_document(key) else {
                gone.push(key);
                continue;
            };

            let known = self.bindings.tables.with_id(&table.id);
            if known.is_some_and(|(_, before)| *before == table) {
                continue;
            }

            edits.extend(self.bindings.tables.put(table));
        }

        // Last: a table that was cut to another sheet is there already.
        for key in gone {
            let sheet = self.sheet_of_table(key);
            let tables = &mut self.bindings.tables;
            let known = tables.with_id(key.id.as_str());
            let left = known.filter(|(_, table)| Some(table.sheet) == sheet);
            if let Some(slot) = left.map(|(slot, _)| slot) {
                let previous = tables.remove(slot);
                edits.push(TableEdit { slot, previous });
            }
        }

        edits
    }

    /// For a store whose document was read as a whole. No formula is there yet.
    pub(in crate::store) fn read_all_tables(&mut self) {
        let sheets = SheetHandle::enumerate(self.tabs.names().iter());
        let ids = sheets.filter_map(|(sheet, _)| self.tabs.id(sheet));
        let scopes = ids.cloned().map(ObjectScope::Sheet);
        let keys: Vec<_> = scopes
            .flat_map(|scope| {
                let tables = self.document().objects().iter(&scope, ObjectType::Table);
                let keys: Vec<_> = tables.map(|table| ObjectKey::of(table, &scope)).collect();
                keys
            })
            .collect();

        self.read_changed_tables(&keys);
    }

    fn table_from_document(&self, key: &ObjectKey) -> Option<Table> {
        let table = self.document().objects().object(key).and_then(table_in)?;
        let (first, last) = (table.area.first(), table.area.last());
        let columns = table.columns.as_slice().iter();
        let places = first.col.index()..;

        Some(Table {
            id: table.id.as_str().to_owned(),
            name: table.name.as_str().to_owned(),
            sheet: self.sheet_of_table(key)?,
            row_start: first.row.index(),
            col_start: first.col.index(),
            row_end: last.row.index(),
            col_end: last.col.index(),
            header_row: !table.hides_header,
            totals_row: table.has_totals,
            columns: columns
                .zip(places)
                .map(|(column, place)| TableColumn {
                    id: column.id.as_str().to_owned(),
                    name: column.name.as_str().to_owned(),
                    column: place,
                })
                .collect(),
        })
    }

    /// `None` when the sheet is gone.
    fn sheet_of_table(&self, key: &ObjectKey) -> Option<SheetHandle> {
        match &key.scope {
            ObjectScope::Sheet(sheet_id) => self.tabs.with_id(sheet_id),
            ObjectScope::Workbook => None,
        }
    }
}
