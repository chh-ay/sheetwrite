//! Edits, the changes that they make, moved cells and undo.

pub(crate) mod change;
pub(crate) mod chosen;
pub(crate) mod edits;
pub(crate) mod moved_cells;
pub(crate) mod undo_steps;

pub use change::after_earlier_lines::{AfterEarlier, EarlierLines};
pub use change::passed_edits::PassedEdit;
pub use change::row_sort::RowSort;
pub use change::{Change, ChangeRefusal, NoRoom, ScatteredCells, Undo};
pub use chosen::Chosen;
pub use edits::allowed_change::AllowedChange;
pub use edits::apply::{apply_edits, check_edits, EditOptions, OnRefusedCell, Permissions};
pub use edits::cell_input::{CellInput, CellInputs};
pub use edits::cell_styles::CellStyles;
pub use edits::copied_parts::{CopiedContent, CopiedPart, CopiedParts, CopiedStyles};
pub use edits::edit::{
    edits_from_json, ClearedPart, ClearedParts, DeleteShift, DestinationMode, Edit, EditAction,
    FillKind, FillLists, FillRule, InsertShift,
};
pub use edits::result::{
    EditEffects, EditResult, EditStatus, NewPlace, NewPlaces, OmittedCounts, Problems, WrittenCells,
};
pub use edits::workbook::{
    CalculatedCells, CopiedCells, EditableWorkbook, EditedSheet, EditedWorkbook, LockState,
    NoOrder, NoTyping, ProtectedWorkbook, RuleAnswer, RuleValue, TriedCell, TypedCells, UndoList,
};
pub use moved_cells::{AfterMove, MadeBy, MoveRefusal, MovedCells};
pub use undo_steps::kept_cells::{FormulaFollow, KeptCells, KeptContent, KeptPiece, WrittenAs};
pub use undo_steps::others_cells::OthersCells;
pub use undo_steps::{
    ActionId, AfterRefusal, Direction, ListedStep, NewStep, NextTry, OthersLines, Outcome,
    PartPlace, Refusal, StepId, StepLimits, StepPart, TakenStep, UndoSteps,
};
