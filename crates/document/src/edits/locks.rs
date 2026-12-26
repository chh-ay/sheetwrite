//! Who may change which cells. Every edit of this person, every undo and every edit that waited
//! for the server is asked here, and only what is allowed can be made: the constructors of
//! [`AllowedChange`](allowed_change::AllowedChange) and
//! [`AllowedUndo`](allowed_change::AllowedUndo) stay inside.

pub(crate) mod allowed_change;
pub(super) mod closed_cells;
pub(super) mod opened_cells;
