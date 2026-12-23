//! Names, tables and the places of pivots, which move along with the cells. The change
//! back doesn't restore what a removal cut off them: they aren't objects of the document
//! yet, so an undo leaves them to their owner. An edit that is taken back has to leave
//! them as they were.

use crate::store::names::KeptNames;
use crate::store::pivots::shown::PivotPlace;
use crate::store::CellStore;
use crate::tables::Table;

/// As they were before one move. It goes through all of them, as the move does.
pub(super) struct CarriedAlong {
    names: KeptNames,
    tables: Vec<(u16, Table)>,
    pivots: Vec<PivotPlace>,
}

impl CarriedAlong {
    pub(super) fn of(store: &CellStore) -> Self {
        let tables = store.bindings.tables.iter();
        let pivots = store.pivots.as_deref();

        Self {
            names: store.bindings.names.kept(),
            tables: tables.map(|(slot, table)| (slot, table.clone())).collect(),
            pivots: pivots.map_or_else(Vec::new, |registry| registry.places()),
        }
    }

    /// For cells that are in their places again, with the formulas that they had. Those
    /// that use a table or a name are bound to what this brings back.
    pub(super) fn restore(self, store: &mut CellStore) {
        for (slot, table) in self.tables {
            if store.bindings.tables.get(slot) != Some(&table) {
                let current = store.bindings.tables.restore(slot, table);
                store.after_table_edit(slot, current.as_ref());
            }
        }

        store.restore_names(self.names);
        if let Some(registry) = store.pivots.as_deref_mut() {
            registry.restore_places(self.pivots);
        }
    }
}
