//! The range operator between references that are not the two ends of one
//! written range (`A1:A2:A3`, `A1:INDEX(B1:B9,3)`), and the trim references
//! (`A1:.B9`, `A1.:B9`, `A1.:.B9`).
//!
//! Both are references whose cells are known only during evaluation, as
//! OFFSET's are, so they take the same paths: formula cells resolve them
//! into plain references before evaluation (`resolve_spill_refs`), and
//! every reader of a reference resolves them where it meets one. Unlike
//! OFFSET they are not volatile: a formula depends on every cell either
//! can cover (`ReadSet`), so an edit there recalculates it.

use crate::calc::{Ast, Func, TrimEdges};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, ReadSet, Value, KIND_EMPTY};

use super::areas::intersected_cell;
use super::matrix::{intersection_range, range_from_ast};
use super::place::current_formula_origin;
use super::range_view::RangeView;
use super::reference::is_runtime_reference;
use super::{expand_let_ast, range_union, sheet_envelopes, EvalAt, EvalPass, ExpandedLet};

/// The smallest range around `reads`, the reads of a range operator's
/// operands, on each sheet they touch: a formula with the operator depends
/// on it. Whatever the operands give at run time lies inside the cells they
/// read (`A1:INDEX(B1:B9,3)` covers `A1:B3`), and the operator covers every
/// cell between them, read or not.
pub(crate) fn read_envelopes(reads: &ReadSet) -> impl Iterator<Item = CellRange> {
    let cells = reads
        .cells
        .iter()
        .map(|cell| CellRange::new(cell.sheet, cell.row, cell.column, cell.row, cell.column));
    sheet_envelopes(cells.chain(reads.ranges.iter().copied())).into_iter()
}

/// `covered` grown to cover `range` too; `#VALUE!` when they lie on
/// different sheets, as Excel's range operator gives.
fn cover(covered: Option<CellRange>, range: CellRange) -> Result<CellRange, FormulaError> {
    match covered {
        None => Ok(range),
        Some(so_far) if so_far.sheet == range.sheet => Ok(range_union(so_far, range)),
        Some(_) => Err(FormulaError::Value),
    }
}

/// The index of the first position in `positions` where `filled` holds.
fn first_filled(
    positions: impl Iterator<Item = usize>,
    mut filled: impl FnMut(usize) -> Result<bool, FormulaError>,
) -> Result<Option<usize>, FormulaError> {
    for position in positions {
        if filled(position)? {
            return Ok(Some(position));
        }
    }
    Ok(None)
}

impl CellStore {
    /// The smallest range around the references that the range operator's
    /// `operands` give now, as Excel covers `A1:A2:A5` with `A1:A5`.
    pub(super) fn range_operator_range(
        &self,
        operands: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        let mut covered = None;
        for operand in operands {
            covered = Some(cover(covered, self.operand_reference(operand, at, pass)?)?);
        }
        covered.ok_or(FormulaError::Value)
    }

    /// The reference one operand of the range operator gives now: a written
    /// or named reference, a union's bounding range, or the reference that
    /// a call returns (INDEX, OFFSET, INDIRECT, IF, CHOOSE, IFS, SWITCH,
    /// XLOOKUP, LET, a LAMBDA call, `@`, `A1#`). An operand that gives a value is
    /// its error, or `#VALUE!`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node and call gives a value, which evaluation tells apart; listing the other Ast and Func variants adds nothing"
    )]
    pub(super) fn operand_reference(
        &self,
        operand: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        let names = self.name_scope(at.sheet);
        if let Some(range) = range_from_ast(operand, names) {
            return Ok(range);
        }
        #[cfg(feature = "analysis")]
        if let Some(range) =
            super::analysis::lambda::parameter_reference(pass.results.call_frame(), operand)
        {
            return Ok(range);
        }
        let Ast::Func(func, arguments, _) = operand else {
            return match operand {
                Ast::InvalidRef | Ast::SheetCell(..) | Ast::SheetRange(..) => {
                    Err(FormulaError::Ref)
                }
                Ast::LetSlot { expression, .. } => {
                    self.operand_reference(expression, at.deeper(), pass)
                }
                #[cfg(feature = "analysis")]
                Ast::UnknownFunc(call) if call.name == super::analysis::lambda::CALL => {
                    super::analysis::lambda::call_reference(
                        self,
                        &call.args,
                        at.deeper(),
                        pass,
                        &mut |body, inner, pass| self.operand_reference(body, inner, pass),
                    )
                }
                value => Err(self.value_error(value, at, pass)),
            };
        };
        match *func {
            runtime if is_runtime_reference(runtime) => {
                self.runtime_range(runtime, arguments, at.deeper(), pass)
            }
            Func::AnchorArray => range_from_ast(&self.spill_reference(arguments, at.sheet), names)
                .ok_or(FormulaError::Ref),
            Func::Union => {
                let mut covered = None;
                for area in arguments {
                    covered = Some(cover(
                        covered,
                        self.operand_reference(area, at.deeper(), pass)?,
                    )?);
                }
                covered.ok_or(FormulaError::Value)
            }
            Func::Intersect => intersection_range(arguments, names),
            Func::Single => {
                let [inner] = &**arguments else {
                    return Err(FormulaError::Value);
                };
                let range = self.operand_reference(inner, at.deeper(), pass)?;
                let (row, column) =
                    intersected_cell(range, current_formula_origin()).ok_or(FormulaError::Value)?;
                Ok(CellRange::new(range.sheet, row, column, row, column))
            }
            Func::Let => {
                let ExpandedLet { ast, slots } = expand_let_ast(arguments)?;
                let enclosing = pass.results.let_frame_mut().open_expanded(slots);
                let reference = self.operand_reference(&ast, at.deeper(), pass);
                pass.results.let_frame_mut().close_expanded(enclosing);
                reference
            }
            Func::Index => self.index_reference(arguments, at, pass),
            Func::XLookup => self.xlookup_reference(arguments, at, pass),
            branching => match self.returned_argument(branching, arguments, at, pass) {
                Some(Ok(returned)) => self.operand_reference(returned, at.deeper(), pass),
                Some(Err(Value::Error(error))) => Err(error),
                Some(Err(_)) => Err(FormulaError::Value),
                None => Err(self.value_error(operand, at, pass)),
            },
        }
    }

    /// The cell, row or column of XLOOKUP's return range at the position
    /// where it finds its key, as Excel's XLOOKUP returns a reference when
    /// that argument is one; its `if_not_found` reference when the key is
    /// missing. A return range must be as long as the lookup array, or as
    /// tall (as wide) for a lookup column (row), which gives a whole row
    /// (column) of it.
    fn xlookup_reference(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        let found = self.xlookup_position(arguments, at, pass)?;
        let Some(position) = found.position else {
            return match arguments.get(3) {
                Some(fallback) if !matches!(fallback, Ast::Missing) => {
                    self.operand_reference(fallback, at.deeper(), pass)
                }
                _ => Err(FormulaError::Na),
            };
        };
        let returned = self.operand_reference(&arguments[2], at.deeper(), pass)?;
        let offset = u32_from_usize(position);
        let rows = returned.row_end - returned.row_start + 1;
        let columns = returned.col_end - returned.col_start + 1;
        let length = u32_from_usize(found.len);
        if found.down && rows == length {
            let row = returned.row_start + offset;
            Ok(CellRange::new(
                returned.sheet,
                row,
                returned.col_start,
                row,
                returned.col_end,
            ))
        } else if !found.down && columns == length {
            let column = returned.col_start + offset;
            Ok(CellRange::new(
                returned.sheet,
                returned.row_start,
                column,
                returned.row_end,
                column,
            ))
        } else {
            Err(FormulaError::Value)
        }
    }

    /// The error of an operand that gives a value where a reference must
    /// be: its own error, such as `#NAME?` for an unknown name, or else
    /// `#VALUE!`.
    fn value_error(&self, operand: &Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> FormulaError {
        match self.eval_ast(operand, at.sheet, pass, at.depth + 1) {
            Value::Error(error) => error,
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                FormulaError::Value
            }
        }
    }

    /// The range a trim reference covers now: its written range without the
    /// blank rows and columns at `edges`. Only an empty cell is blank; a
    /// formula is not, even one that returns "" (verified in Excel
    /// 16.0.20625, where TRIMRANGE trims such a cell and `:.` keeps it). A
    /// range without a value is `#REF!`, as in Excel.
    pub(super) fn trimmed_range(
        &self,
        arguments: &[Ast],
        edges: TrimEdges,
        sheet: SheetHandle,
    ) -> Result<CellRange, FormulaError> {
        let [written] = arguments else {
            return Err(FormulaError::Value);
        };
        // A written range is `#REF!` once an edit deleted it, or while its
        // sheet is not one of this workbook's.
        let range = range_from_ast(written, self.name_scope(sheet)).ok_or(FormulaError::Ref)?;
        // A range that starts past the sheet's cells has no value either.
        let view = RangeView::clipped(self, range, 0)?;
        let (rows, columns) = view.shape();
        let cells = &view.data.cells;
        let filled = |row: usize, column: usize| {
            let (sheet_row, sheet_col) = (view.row_start + row, view.col_start + column);
            if !cells.is_loaded(sheet_row, sheet_col) {
                return Err(FormulaError::Loading);
            }
            Ok(cells.kind_at(cells.index(sheet_row, sheet_col)) != KIND_EMPTY)
        };
        let row_filled = |row| first_filled(0..columns, |column| filled(row, column));
        let first_row = first_filled(0..rows, |row| Ok(row_filled(row)?.is_some()))?
            .ok_or(FormulaError::Ref)?;
        let last_row = first_filled(
            (first_row..rows).rev(),
            |row| Ok(row_filled(row)?.is_some()),
        )?
        .unwrap_or(first_row);
        let column_filled = |column| first_filled(first_row..=last_row, |row| filled(row, column));
        let first_col =
            first_filled(0..columns, |column| Ok(column_filled(column)?.is_some()))?.unwrap_or(0);
        let last_col = first_filled((first_col..columns).rev(), |column| {
            Ok(column_filled(column)?.is_some())
        })?
        .unwrap_or(first_col);

        let (leading, trailing) = (edges.leading(), edges.trailing());
        let pick = |trim: bool, offset: usize, written: u32, base: u32| {
            if trim {
                base + u32_from_usize(offset)
            } else {
                written
            }
        };
        Ok(CellRange::new(
            range.sheet,
            pick(leading, first_row, range.row_start, range.row_start),
            pick(leading, first_col, range.col_start, range.col_start),
            pick(trailing, last_row, range.row_end, range.row_start),
            pick(trailing, last_col, range.col_end, range.col_start),
        ))
    }
}
