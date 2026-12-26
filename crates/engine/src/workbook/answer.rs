//! What every question to a workbook answers with when it can still wait for something.

use sheetwrite_document::SheetArea;

/// Whoever takes an unfinished answer for a finished one doesn't compile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Final(T),
    Unfinished { so_far: T, missing: Missing },
}

/// What an answer waits for, at least one area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    waiting: Vec<SheetArea>,
}

impl Missing {
    pub(crate) fn new(waiting: Vec<SheetArea>) -> Option<Self> {
        (!waiting.is_empty()).then_some(Self { waiting })
    }

    /// Each has a cell that isn't loaded, or a formula that waits for one or for its code.
    #[must_use]
    pub fn waiting(&self) -> &[SheetArea] {
        &self.waiting
    }
}
