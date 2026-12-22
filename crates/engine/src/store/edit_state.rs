use crate::transfer::{Reader, TransferResult, Writer};

/// How a write changes its cell, and what recalculates after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteMode {
    /// What a file or a data source holds. The whole sheet recalculates.
    Load,
    /// An edit that someone else made. What reads the cell recalculates.
    PeerEdit,
    /// An edit of this store, with the revision from [`EditState::cell_revision`].
    Edit { revision: Option<u64> },
    /// One cell of an edited range. The caller has taken the spills off the range
    /// and marks it for recalculation as a whole.
    RangeEdit { revision: Option<u64> },
}

impl WriteMode {
    /// `None` for a write that doesn't have to be saved.
    pub(super) const fn revision(self) -> Option<u64> {
        match self {
            Self::Load | Self::PeerEdit => None,
            Self::Edit { revision } | Self::RangeEdit { revision } => revision,
        }
    }
}

/// What is open on a store until [`super::CellStore::commit_sources`].
#[derive(Debug, Default)]
pub(crate) struct EditState {
    /// Loads can be nested.
    open_loads: u16,
    /// Whether the open loads apply an edit that someone else made.
    is_peer_edit: bool,
    last_revision: u64,
    /// The revision that all writes of the open edit share.
    open_revision: Option<u64>,
}

impl EditState {
    pub(super) const fn begin_edit(&mut self) -> u64 {
        let revision = self.next_revision();
        self.open_revision = Some(revision);
        revision
    }

    pub(super) const fn end_edit(&mut self) {
        self.open_revision = None;
    }

    pub(super) const fn begin_load(&mut self) {
        self.open_loads = self.open_loads.saturating_add(1);
    }

    pub(super) const fn begin_peer_edit(&mut self) {
        self.begin_load();
        self.is_peer_edit = true;
    }

    /// Ends the innermost load. Returns how it wrote, or `None` when none is open.
    pub(super) const fn end_load(&mut self) -> Option<WriteMode> {
        let ended = self.load_mode();
        self.open_loads = self.open_loads.saturating_sub(1);
        if self.open_loads == 0 {
            self.is_peer_edit = false;
        }

        ended
    }

    /// Also true while an edit of someone else applies.
    pub(crate) const fn is_loading(&self) -> bool {
        self.open_loads > 0
    }

    pub(super) const fn has_open_edit(&self) -> bool {
        self.open_revision.is_some()
    }

    pub(super) const fn is_idle(&self) -> bool {
        !self.is_loading() && !self.has_open_edit()
    }

    /// The revision that marks a cell as edited and not saved yet. `None` while a
    /// load is open, because what it writes is saved already.
    pub(crate) const fn cell_revision(&mut self) -> Option<u64> {
        if self.is_loading() {
            return None;
        }

        Some(match self.open_revision {
            Some(revision) => revision,
            None => self.next_revision(),
        })
    }

    /// How a block of cells is written now. A single cell that the host sets is
    /// always an [`WriteMode::Edit`], also while a load is open.
    pub(super) const fn block_mode(&mut self) -> WriteMode {
        match self.load_mode() {
            Some(mode) => mode,
            None => WriteMode::Edit {
                revision: self.cell_revision(),
            },
        }
    }

    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        Ok(Self {
            last_revision: input.u64()?,
            ..Self::default()
        })
    }

    /// Only an idle store is transferred, so nothing is open.
    pub(super) fn write_transfer(&self, out: &mut Writer) {
        out.u64(self.last_revision);
    }

    const fn load_mode(&self) -> Option<WriteMode> {
        match (self.is_loading(), self.is_peer_edit) {
            (false, _) => None,
            (true, false) => Some(WriteMode::Load),
            (true, true) => Some(WriteMode::PeerEdit),
        }
    }

    /// Never 0, which is no revision.
    const fn next_revision(&mut self) -> u64 {
        self.last_revision = self.last_revision.wrapping_add(1);
        if self.last_revision == 0 {
            self.last_revision = 1;
        }

        self.last_revision
    }
}
