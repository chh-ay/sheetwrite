//! The formulas of protected ranges and validation rules: whether they name all
//! they read, and what a lock says about a cell.

use sheetwrite_base::{Area, CellError};
use sheetwrite_document::{Formula, LockState, SheetId};

use crate::calc::{Ast, Func};
use crate::formula_slots::FormulaResults;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::Value;
use crate::window::{same_across_row, CoveredCell, FormulaRule};

/// References mean the same on every sheet; one without a sheet's name comes back
/// without one.
const ANY_SHEET: SheetHandle = SheetHandle::from_raw(0);

impl CellStore {
    pub(crate) fn id_of_sheet(&self, handle: SheetHandle) -> Option<SheetId> {
        self.objects.sheet_id(handle).cloned()
    }

    pub(crate) fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<SheetHandle> {
        self.sheet_ids.get(sheet_id.as_str()).copied()
    }

    /// See [`sheetwrite_document::EditedWorkbook::names_all_it_reads`].
    pub(crate) fn names_all_it_reads(&self, formula: &Formula) -> bool {
        let entry = self.parse_formula_entry(formula.as_str(), ANY_SHEET, 0, 0);
        entry.ast.as_ref().is_some_and(names_all)
    }

    /// See [`sheetwrite_document::EditedWorkbook::is_same_across_row`].
    pub(crate) fn is_same_across_row(&self, formula: &Formula) -> bool {
        let entry = self.parse_formula_entry(formula.as_str(), ANY_SHEET, 0, 0);
        entry.ast.as_ref().is_some_and(same_across_row)
    }

    /// See [`sheetwrite_document::EditedWorkbook::lock_states`]. It reads the stored
    /// results, so calculate first: a formula that waits looks like a blank cell,
    /// which could open a locked one.
    pub(crate) fn lock_states(
        &self,
        sheet: SheetHandle,
        lock: &Formula,
        written_at: (u32, u32),
        area: Area,
    ) -> Vec<LockState> {
        let Some(formula) = FormulaRule::new(self, lock.as_str(), sheet) else {
            return Vec::new();
        };

        let (first, last) = (area.first(), area.last());
        let mut results = FormulaResults::default();
        let columns = first.col.index()..=last.col.index();
        columns
            .flat_map(|column| (first.row.index()..=last.row.index()).map(move |row| (row, column)))
            .map(|cell| {
                let covered = CoveredCell::new(cell, written_at);
                lock_state(formula.result_at(self, sheet, covered, &mut results))
            })
            .collect()
    }
}

fn lock_state(result: Value) -> LockState {
    match result {
        Value::Blank | Value::Bool(false) | Value::Number(0.0) => LockState::Open,
        Value::Bool(true) | Value::Number(_) => LockState::Locked,
        Value::Text(_) => LockState::Text,
        Value::Error(CellError::Loading | CellError::GettingData) => LockState::NotLoaded,
        Value::Error(error) => LockState::Error(error),
    }
}

/// Whether the references are all that the formula reads. Only what is known to be
/// safe passes, so a new function closes a range until someone adds it here.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a node that nobody has checked isn't safe"
)]
fn names_all(node: &Ast) -> bool {
    match node {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Array(_)
        | Ast::Cell(..)
        | Ast::AbsCell(..) => true,
        Ast::Func(function, arguments, _) if reads_whole_ranges(*function) => {
            arguments.iter().all(|argument| {
                matches!(argument, Ast::Range(..) | Ast::AbsRange(..)) || names_all(argument)
            })
        }
        Ast::Func(function, ..) if reads_single_cells(*function) => all_children_name_all(node),
        Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..) => all_children_name_all(node),
        // Outside such a function, a range stands for its cell in the formula's own
        // row or column.
        _ => false,
    }
}

fn all_children_name_all(node: &Ast) -> bool {
    !node.any_child(&mut |child| !names_all(child))
}

/// Functions that take a range as a whole and read nothing beside it. `SUMIF`
/// isn't one: its sum range can be shorter than what it adds up.
pub(super) const fn reads_whole_ranges(function: Func) -> bool {
    matches!(
        function,
        Func::Sum
            | Func::Average
            | Func::Min
            | Func::Max
            | Func::Count
            | Func::CountA
            | Func::CountBlank
            | Func::CountIf
            | Func::CountIfs
            | Func::And
            | Func::Or
            | Func::Xor
            | Func::Match
            | Func::VLookup
            | Func::HLookup
    )
}

pub(super) const fn reads_single_cells(function: Func) -> bool {
    matches!(
        function,
        Func::If
            | Func::Ifs
            | Func::IfError
            | Func::IfNa
            | Func::Switch
            | Func::Not
            | Func::True
            | Func::False
            | Func::IsBlank
            | Func::IsNumber
            | Func::IsText
            | Func::IsLogical
            | Func::IsError
            | Func::IsErr
            | Func::IsNa
            | Func::Abs
            | Func::Round
            | Func::RoundUp
            | Func::RoundDown
            | Func::Int
            | Func::Mod
            | Func::Sign
            | Func::Len
            | Func::Left
            | Func::Right
            | Func::Mid
            | Func::Upper
            | Func::Lower
            | Func::Trim
            | Func::Exact
            | Func::Find
            | Func::Search
            | Func::Value
            | Func::Date
            | Func::Day
            | Func::Month
            | Func::Year
            | Func::Today
            | Func::Now
    )
}

#[cfg(test)]
mod tests;
