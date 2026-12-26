//! Edits, the changes that they make, moved cells and undo.

pub(crate) mod change;
pub(crate) mod chosen;
pub(crate) mod edits;
pub(crate) mod kept_lines;
pub(crate) mod moved_cells;
pub(crate) mod undo_step;
pub(crate) mod undo_steps;

pub use change::after_earlier_lines::{AfterEarlier, EarlierLines};
pub use change::edit_part::{EditPart, InPlaceChange, MovePart};
pub use change::passed_edits::PassedEdit;
pub use change::row_sort::RowSort;
pub use change::{
    BlockCells, CellChange, Change, ChangeRefusal, MoveChange, NoRoom, ScatteredCells,
};
pub use chosen::Chosen;
pub use edits::allowed_change::{AllowedChange, AllowedUndo};
pub use edits::apply::{apply_edits, check_edits, EditOptions, OnRefusedCell, Permissions};
pub use edits::apply_undo::{apply_undo, StepAfter, UndoOptions};
pub use edits::cell_input::{CellInput, CellInputs};
pub use edits::cell_styles::CellStyles;
pub use edits::copied_parts::{CopiedContent, CopiedPart, CopiedParts, CopiedStyles};
pub use edits::edit::{
    edits_from_json, ClearedPart, ClearedParts, DeleteShift, DestinationMode, Edit, EditAction,
    FillKind, FillLists, FillRule, InsertShift,
};
pub use edits::problems::steps_lost;
pub use edits::result::{EditResult, EditStatus, NewPlace};
pub use edits::workbook::{
    CalculatedCells, CopiedCells, EditableWorkbook, EditedSheet, EditedWorkbook, LockState,
    NoCells, NoOrder, NoTyping, ProtectedWorkbook, RuleAnswer, RuleValue, SeriesCells, TriedCell,
    TypedCells, UndoList, UndoableWorkbook,
};
pub use kept_lines::KeptLines;
pub use moved_cells::{AfterMove, MadeBy, MoveRefusal, MovedCells};
pub use undo_step::already_closed::AlreadyClosed;
pub use undo_step::undo::{Undo, UndoPart};
pub use undo_step::{OthersChange, PassingChanges, UndoStep};
pub use undo_steps::others_cells::OthersCells;
pub use undo_steps::{
    ActionId, AfterRefusal, Direction, ListedStep, NewStep, NextTry, Outcome, Refusal, StepId,
    StepLimits, StepPart, TakenStep, UndoSteps,
};
