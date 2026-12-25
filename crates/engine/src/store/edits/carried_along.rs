//! Names, tables and the places of pivots, which move along with the cells. The change
//! back doesn't restore what a removal cut off them: they aren't objects of the document
//! yet, so an undo leaves them to their owner. An edit that is taken back has to leave
//! them as they were.

use crate::store::names::KeptNames;
use crate::store::pivots::shown::PivotPlace;
use crate::store::CellStore;
use crate::tables::TableSlots;

/// As they were before one move. It goes through all of them, as the move does.
pub(super) struct CarriedAlong {
    names: KeptNames,
    tables: TableSlots,
    pivots: Vec<PivotPlace>,
}

impl CarriedAlong {
    pub(super) fn of(store: &CellStore) -> Self {
        let pivots = store.pivots.as_deref();

        Self {
            names: store.bindings.names.kept(),
            tables: store.bindings.tables.clone(),
            pivots: pivots.map_or_else(Vec::new, |registry| registry.places()),
        }
    }

    /// For cells that are in their places again.
    pub(super) fn restore(self, store: &mut CellStore) {
        store.bindings.names.restore(self.names);
        store.bindings.tables = self.tables;
        if let Some(registry) = store.pivots.as_deref_mut() {
            registry.restore_places(self.pivots);
        }
    }
}
