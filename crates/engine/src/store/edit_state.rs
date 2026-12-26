use crate::cells::{NEEDS_NO_ROOM, TAKEN_BACK};
use crate::transfer::{Reader, TransferResult, Writer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteMode {
    /// What a file or a data source holds. The whole sheet recalculates.
    Load,
    /// An edit that someone else made. What reads the cell recalculates.
    PeerEdit,
    /// An edit of this store, with the revision from [`EditState::next_cell_revision`].
    /// Without one, the cell is set while a load is open and counts as saved.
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

/// What runs on a store until [`super::CellStore::commit_sources`] ends it.
#[derive(Clone, Copy, Debug, Default)]
enum Running {
    #[default]
    Idle,
    /// All writes of the edit share its revision, by which the host confirms
    /// that they are saved. That of undo and redo has the bit [`NEEDS_NO_ROOM`], and
    /// that of a rollback is [`TAKEN_BACK`].
    Edit { revision: u64 },
    /// `depth` loads, one inside the other. An edit can need cells that the engine
    /// doesn't hold yet: it loads them, and goes on when the load ends.
    Load {
        depth: u16,
        interrupted_edit: Option<u64>,
    },
    /// An edit that someone else made, and the loads inside it.
    PeerEdit { depth: u16 },
}

#[derive(Debug, Default)]
pub(crate) struct EditState {
    running: Running,
    last_revision: u64,
    /// How often [`super::CellStore::commit_sources`] ran. Every edit ends there, whoever
    /// made it, and every load.
    pub(super) commit_count: u32,
}

impl EditState {
    pub(super) const fn begin_edit(&mut self) -> u64 {
        debug_assert!(self.is_idle(), "an edit starts inside another or a load");
        let revision = self.next_revision();
        self.running = Running::Edit { revision };
        revision
    }

    pub(super) const fn begin_history_step(&mut self) -> u64 {
        let revision = self.begin_edit() | NEEDS_NO_ROOM;
        self.running = Running::Edit { revision };
        revision
    }

    pub(super) const fn begin_rollback(&mut self) {
        debug_assert!(self.is_idle(), "a rollback starts inside an edit or a load");
        self.running = Running::Edit {
            revision: TAKEN_BACK,
        };
    }

    /// Ends an edit that was taken back. The next one gets its revision.
    pub(super) const fn drop_edit(&mut self, revision: u64) {
        self.running = Running::Idle;
        self.repeat_edit(revision);
    }

    /// The next edit gets `revision`.
    pub(super) const fn repeat_edit(&mut self, revision: u64) {
        self.last_revision = (revision & !NEEDS_NO_ROOM).wrapping_sub(1);
    }

    pub(super) const fn end_edit(&mut self) {
        self.running = Running::Idle;
    }

    pub(super) const fn begin_load(&mut self) {
        self.running = match self.running {
            Running::Idle => Running::Load {
                depth: 1,
                interrupted_edit: None,
            },
            Running::Edit { revision } => Running::Load {
                depth: 1,
                interrupted_edit: Some(revision),
            },
            Running::Load {
                depth,
                interrupted_edit,
            } => Running::Load {
                depth: depth.saturating_add(1),
                interrupted_edit,
            },
            Running::PeerEdit { depth } => Running::PeerEdit {
                depth: depth.saturating_add(1),
            },
        };
    }

    pub(super) const fn begin_peer_edit(&mut self) {
        debug_assert!(
            self.is_idle(),
            "a peer's edit starts inside another or a load"
        );
        self.running = Running::PeerEdit { depth: 1 };
    }

    /// Whether [`Self::end_load`] ends the only open load, and no edit goes on after it.
    pub(super) const fn is_in_last_load(&self) -> bool {
        matches!(
            self.running,
            Running::Load {
                depth: 0 | 1,
                interrupted_edit: None,
            }
        )
    }

    /// Returns how the load wrote, or `None` when none is open.
    pub(super) const fn end_load(&mut self) -> Option<WriteMode> {
        let ended = self.load_mode();
        self.running = match self.running {
            Running::Load {
                depth: 0 | 1,
                interrupted_edit: Some(revision),
            } => Running::Edit { revision },
            Running::Load { depth: 0 | 1, .. } | Running::PeerEdit { depth: 0 | 1 } => {
                Running::Idle
            }
            Running::Load {
                depth,
                interrupted_edit,
            } => Running::Load {
                depth: depth - 1,
                interrupted_edit,
            },
            Running::PeerEdit { depth } => Running::PeerEdit { depth: depth - 1 },
            running @ (Running::Idle | Running::Edit { .. }) => running,
        };

        ended
    }

    /// A load and an edit of someone else write what is saved already.
    pub(crate) const fn writes_saved_cells(&self) -> bool {
        self.load_mode().is_some()
    }

    pub(super) const fn has_open_edit(&self) -> bool {
        matches!(
            self.running,
            Running::Edit { .. }
                | Running::Load {
                    interrupted_edit: Some(_),
                    ..
                }
        )
    }

    pub(super) const fn is_idle(&self) -> bool {
        matches!(self.running, Running::Idle)
    }

    /// The revision that marks a cell as edited and not saved yet: that of the open
    /// edit, or a new one. `None` for cells that are saved already.
    pub(crate) const fn next_cell_revision(&mut self) -> Option<u64> {
        match self.running {
            Running::Idle => Some(self.next_revision()),
            Running::Edit { revision } => Some(revision),
            Running::Load { .. } | Running::PeerEdit { .. } => None,
        }
    }

    /// How a block of cells is written now. A single cell that the host sets is
    /// always an [`WriteMode::Edit`], also while a load is open.
    pub(super) const fn block_mode(&mut self) -> WriteMode {
        match self.load_mode() {
            Some(mode) => mode,
            None => WriteMode::Edit {
                revision: self.next_cell_revision(),
            },
        }
    }

    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        Ok(Self {
            last_revision: input.u64()?,
            ..Self::default()
        })
    }

    pub(super) fn write_transfer(&self, out: &mut Writer) {
        out.u64(self.last_revision);
    }

    const fn load_mode(&self) -> Option<WriteMode> {
        match self.running {
            Running::Idle | Running::Edit { .. } => None,
            Running::Load { .. } => Some(WriteMode::Load),
            Running::PeerEdit { .. } => Some(WriteMode::PeerEdit),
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
