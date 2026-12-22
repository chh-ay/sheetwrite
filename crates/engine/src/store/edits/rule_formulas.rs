//! The formulas of protected ranges and validation rules: which cells they name,
//! and what a lock says about a cell.

use sheetwrite_base::{Area, CellError};
use sheetwrite_document::{
    Formula, FormulaReference, FormulaReferences, LockState, ReferenceEnd, ReferenceLines, SheetId,
};

use crate::calc::{sheet_name_needs_quotes, Ast, Func, RangeFlags, RefFlags, SheetRef};
use crate::formula_rewrite::write_references;
use crate::formula_slots::FormulaResults;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::Value;
use crate::window::{same_across_row, CoveredCell, FormulaRule};

/// References mean the same on every sheet; one without a sheet's name comes back
/// without one.
const ANY_SHEET: SheetHandle = SheetHandle::from_raw(0);

impl FormulaReferences for CellStore {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        let Some(mut ast) = self.parse_formula_entry(formula, ANY_SHEET, 0, 0).ast else {
            return formula.to_owned();
        };

        if self.replace_references(&mut ast, replace) {
            write_references(formula, &ast, &self.written_names())
        } else {
            formula.to_owned()
        }
    }
}

impl CellStore {
    /// Returns whether a reference changed.
    fn replace_references(
        &self,
        node: &mut Ast,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> bool {
        let Some(before) = self.reference_of(node) else {
            return node.fold_children_mut(&mut |child| self.replace_references(child, replace));
        };

        let after = replace(before.clone());
        let is_changed = after.as_ref() != Some(&before);
        if is_changed {
            let written = after.and_then(|reference| self.node_of(&reference, node));
            *node = written.unwrap_or(Ast::InvalidRef);
        }

        is_changed
    }

    /// `None` for a node that isn't a cell or an area of one sheet here.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node names no single area of this workbook"
    )]
    fn reference_of(&self, node: &Ast) -> Option<FormulaReference> {
        let (sheet, [first_row, first_column, last_row, last_column], flags) = match *node {
            Ast::Cell(row, column, flags) => (None, [row, column, row, column], both(flags)),
            Ast::Range(r0, c0, r1, c1, flags) => (None, [r0, c0, r1, c1], flags),
            Ast::AbsCell(sheet, row, column, flags) => {
                (Some(sheet), [row, column, row, column], both(flags))
            }
            Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => (Some(sheet), [r0, c0, r1, c1], flags),
            _ => return None,
        };
        let sheet_id = match sheet {
            None => None,
            Some(named) => Some(self.id_of_sheet(named.handle)?),
        };
        let end = |line: u32, is_absolute: bool| ReferenceEnd {
            line,
            is_relative: !is_absolute,
        };

        Some(FormulaReference {
            sheet_id,
            rows: ReferenceLines {
                first: end(first_row, flags.start.row_abs()),
                last: end(last_row, flags.end.row_abs()),
            },
            columns: ReferenceLines {
                first: end(first_column, flags.start.col_abs()),
                last: end(last_column, flags.end.col_abs()),
            },
        })
    }

    /// The reference as a node of the same kind as `before`. `None` when its sheet
    /// is gone.
    fn node_of(&self, reference: &FormulaReference, before: &Ast) -> Option<Ast> {
        let FormulaReference {
            sheet_id,
            rows,
            columns,
        } = reference;
        let flags = |row: ReferenceEnd, column: ReferenceEnd| {
            RefFlags::new(!row.is_relative, !column.is_relative)
        };
        let end = flags(rows.last, columns.last);
        let sheet = match sheet_id {
            None => None,
            Some(id) => Some(SheetRef {
                handle: self.sheet_with_id(id)?,
            }),
        };

        // The name is written with the quotes that the first end asks for.
        let needs_quotes = sheet
            .and_then(|named| self.tabs.names().get(named.handle.index()))
            .is_some_and(|name| sheet_name_needs_quotes(name));
        let start = flags(rows.first, columns.first).with_quoted(needs_quotes);

        let is_cell = matches!(before, Ast::Cell(..) | Ast::AbsCell(..));
        let (r0, c0) = (rows.first.line, columns.first.line);
        let (r1, c1) = (rows.last.line, columns.last.line);
        let range_flags = RangeFlags { start, end };
        Some(match (sheet, is_cell) {
            (None, true) => Ast::Cell(r0, c0, start),
            (None, false) => Ast::Range(r0, c0, r1, c1, range_flags),
            (Some(named), true) => Ast::AbsCell(named, r0, c0, start),
            (Some(named), false) => Ast::AbsRange(named, r0, c0, r1, c1, range_flags),
        })
    }

    pub(crate) fn id_of_sheet(&self, handle: SheetHandle) -> Option<SheetId> {
        let mut sheets = self.tabs.by_id().iter();
        let (id, _) = sheets.find(|(_, held)| **held == handle)?;
        SheetId::new(id)
    }

    pub(crate) fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<SheetHandle> {
        self.tabs.by_id().get(sheet_id.as_str()).copied()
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

const fn both(flags: RefFlags) -> RangeFlags {
    RangeFlags {
        start: flags,
        end: flags,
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
