use crate::store::CellStore;

/// The store of a workbook whose formulas may still wait as text. Until they are read, their cells
/// look like plain values, so only what shows cells may see them like that.
#[derive(Debug)]
pub(super) struct OpenedStore(CellStore);

impl OpenedStore {
    pub(super) const fn new(store: CellStore) -> Self {
        Self(store)
    }

    /// For showing cells. It reads no formula.
    pub(super) const fn shown(&self) -> &CellStore {
        &self.0
    }

    /// Reads at most `count` of the formulas that wait, and says whether others still do.
    pub(super) fn bind_some(&mut self, count: usize) -> bool {
        self.0.bind_some(count)
    }

    /// For everything else. It reads the formulas that wait.
    pub(super) fn bound(&mut self) -> &mut CellStore {
        self.0.bind_formulas();
        &mut self.0
    }

    pub(super) fn into_bound(mut self) -> CellStore {
        self.0.bind_formulas();
        self.0
    }
}
