//! The document holds the tables, and decides where they go when cells move. Here is
//! what formulas need of them, which is read again when a table changes.

use sheetwrite_document::{
    DocumentObject, MovedObjects, ObjectChanges, ObjectKey, ObjectScope, ObjectType,
    OnDemandObject, Table as TableInDocument,
};

use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::tables::{Table, TableColumn};

/// A table that was read again. The formulas that use it have to follow, see
/// [`CellStore::after_table_edits`].
#[derive(Debug)]
pub(in crate::store) struct TableEdit {
    pub(super) slot: u16,
    /// The table whose columns the formulas name by their places; `None` for a new
    /// one.
    pub(super) previous: Option<Table>,
}

fn table_in(object: &DocumentObject) -> Option<&TableInDocument> {
    if let Some(OnDemandObject::Table(table)) = object.on_demand() {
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

            let put = self.bindings.tables.put(table);
            edits.extend(put.map(|(slot, previous)| TableEdit { slot, previous }));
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

    /// The tables that a move of cells has changed.
    pub(in crate::store) fn tables_moved_by(&self, moved: &MovedObjects) -> Vec<ObjectKey> {
        let mut keys = tables_among(&moved.previous);

        let lists = moved.shifted.iter().flat_map(|shifted| &shifted.lists);
        for (scope, object_type) in lists {
            if *object_type == ObjectType::Table {
                let tables = self.document().objects().iter(scope, ObjectType::Table);
                keys.extend(tables.map(|table| ObjectKey::of(table, scope)));
            }
        }

        keys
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
