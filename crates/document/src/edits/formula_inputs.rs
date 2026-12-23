//! What the formulas of locks and rules read, so that a list of edits is made as far
//! as an answer about its next edit depends on it.

use sheetwrite_base::{Area, Axis};

use crate::areas::Areas;
use crate::edits::changed_cells::ChangedCells;
use crate::edits::closed_cells::lock_of_each_cell;
use crate::edits::workbook::{EditedWorkbook, ProtectedWorkbook};
use crate::formula::Formula;
use crate::ids::SheetId;
use crate::moved_cells::FollowsCells;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::validation_rule::ValidationRule;

pub(super) enum FormulaInputs {
    Cells(Vec<SheetArea>),
    /// They are calculated, or the formula doesn't name them.
    AnyCell,
}

/// `None` for a range that no other cell opens or closes.
pub(super) fn inputs_of_lock(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
) -> Option<FormulaInputs> {
    let lock = lock_of_each_cell(workbook, range).ok()?;
    Some(inputs_of(workbook, sheet_id, &range.areas, lock))
}

/// One entry for each formula of the rule.
pub(super) fn inputs_of_rule(
    workbook: &dyn EditedWorkbook,
    sheet_id: &SheetId,
    rule: &ValidationRule,
) -> Vec<FormulaInputs> {
    let mut formulas = Vec::new();
    rule.with_formulas(None, &mut |formula| {
        formulas.push(formula.clone());
        formula.clone()
    });

    formulas
        .iter()
        .map(|formula| inputs_of(workbook, sheet_id, &rule.areas, formula))
        .collect()
}

fn inputs_of(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    own: &Areas,
    formula: &Formula,
) -> FormulaInputs {
    if !workbook.names_all_it_reads(formula) {
        return FormulaInputs::AnyCell;
    }

    let references = workbook
        .formula_references()
        .references_from(formula, own.first_cell());
    let mut read = Vec::new();
    for cells in own.as_slice() {
        for reference in &references {
            let ends = [cells.first(), cells.last()].map(|at| reference.seen_from(at).area());
            // Past the end of the sheet a reference goes on at its start.
            let all_cells = match ends {
                [Some(first), Some(last)] => between(first, last),
                _ => None,
            };
            let Some(area) = all_cells else {
                return FormulaInputs::AnyCell;
            };

            read.push(SheetArea {
                sheet_id: reference.sheet_id.as_ref().unwrap_or(sheet_id).clone(),
                area,
            });
        }
    }

    if read
        .iter()
        .any(|cells| workbook.has_calculated_cells(cells))
    {
        FormulaInputs::AnyCell
    } else {
        FormulaInputs::Cells(read)
    }
}

/// `None` when `last` starts before `first`.
fn between(first: Area, last: Area) -> Option<Area> {
    let is_in_order = [Axis::Row, Axis::Column].into_iter().all(|axis| {
        let (one, other) = (first.lines(axis), last.lines(axis));
        one.first() <= other.first() && one.last() <= other.last()
    });

    is_in_order.then(|| Area::new(first.first(), last.last()))
}

impl FormulaInputs {
    /// `changed` has at least one cell.
    pub(super) fn can_change_with(&self, changed: &mut ChangedCells) -> bool {
        match self {
            Self::AnyCell => true,
            Self::Cells(read) => read.iter().any(|cells| changed.meet(cells)),
        }
    }
}
