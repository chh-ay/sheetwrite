//! The largest size an array expression can have, read from the formula
//! alone. Every error is left to the evaluation to report.
//!
//! The walk is as deep as the formula, which the parser limits.

use crate::calc::{Ast, Func, OperatorChain, Shape};
use crate::convert::usize_from_u32;
use crate::eval::clipped_range::ClippedRange;
use crate::eval::expand_let_ast;
use crate::eval::lift::lifts;
use crate::eval::matrix::{optional_ast, range_from_ast};
use crate::eval::shape::{Extent, SizeBound};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaResult};
use sheetwrite_base::Axis;

use super::produces::{ast_produces_array, first_area, node_shape, static_integer, Shapes};
use super::Cut;

enum WrittenCount {
    Number(i64),
    Omitted,
    Computed,
}

impl WrittenCount {
    fn of(arguments: &[Ast], index: usize) -> Self {
        match optional_ast(arguments, index) {
            None => Self::Omitted,
            written => static_integer(written).map_or(Self::Computed, Self::Number),
        }
    }
}

fn chosen_argument(call: &Ast) -> Option<&Ast> {
    let Ast::Func(Func::Choose, arguments, _) = call else {
        return None;
    };

    let index = usize::try_from(static_integer(arguments.first())?).ok()?;
    arguments.get(index).filter(|_| index > 0)
}

fn sequence_bound(arguments: &[Ast]) -> SizeBound {
    let count = |index: usize| {
        // 2.9999999 can count as 3, which only the evaluation decides.
        if matches!(optional_ast(arguments, index), Some(Ast::Num(size)) if size.fract() != 0.0) {
            return None;
        }

        match WrittenCount::of(arguments, index) {
            WrittenCount::Number(count) => Some(count),
            WrittenCount::Omitted => Some(1),
            WrittenCount::Computed => None,
        }
    };

    let (Some(requested_rows), Some(requested_columns)) = (count(0), count(1)) else {
        return SizeBound::UNKNOWN;
    };

    Extent::requested(requested_rows, requested_columns)
        .map_or(SizeBound::UNKNOWN, |Extent { rows, columns }| {
            SizeBound::exactly(rows, columns)
        })
}

impl CellStore {
    /// `None` when the formula gives one value, which never depends on what a
    /// cell holds.
    pub(in crate::eval) fn spill_bound(&self, ast: &Ast, sheet: SheetHandle) -> Option<SizeBound> {
        let names = self.name_scope(sheet);
        if let Some(chosen) = chosen_argument(ast) {
            return self.spill_bound(chosen, sheet);
        }

        if let Ast::LetSlot { expression, .. } = ast {
            return self.spill_bound(expression, sheet);
        }

        if let Ast::Func(Func::Let, arguments, _) = ast {
            // A LET that is too long to write out can still give an array.
            if let Ok(expanded) = expand_let_ast(arguments) {
                return self.spill_bound(&expanded.ast, sheet);
            }
        }

        if let Ast::DefinedName(used, _) = ast {
            let read = names.read(*used);
            if let Some(bound) = read.with_formula(|formula| self.spill_bound(formula, sheet)) {
                return bound;
            }
        }

        ast_produces_array(ast, Shapes::top(names)).then(|| self.size_bound(ast, sheet))
    }

    /// The cells that `attempt`, a spill past the end of `sheet`, needs there. They can be more than
    /// it has now: `=A1:A15*1` reads 10 rows of a sheet with 10. `None` when Excel has no room for
    /// the spill either, as for `=A:A*2` below the first row.
    pub(crate) fn room_for_spill(
        &self,
        sheet: SheetHandle,
        attempt: SpillRange,
    ) -> Option<SpillRange> {
        let data = &self.sheets[sheet];
        let formula = data.formulas.get(attempt.anchor, &self.formula_slots);
        // A pivot table has no formula.
        let bound = formula
            .and_then(|entry| self.spill_bound(entry.ast.as_ref()?, sheet))
            .unwrap_or(SizeBound::UNKNOWN);

        let length = |axis: Axis| {
            let (first, end, sheet_length) = match axis {
                Axis::Row => (attempt.anchor.0, attempt.row_end, data.cells.row_count()),
                Axis::Column => (attempt.anchor.1, attempt.col_end, data.cells.n_cols()),
            };
            let read = usize_from_u32(end - first) + 1;
            // A whole column read from the first row fits however long the sheet is.
            if usize_from_u32(end) < sheet_length {
                return Some(read);
            }

            let most = usize_from_u32(axis.length() - first);
            bound.length_with_room(axis, read, most)
        };

        SpillRange::new(attempt.anchor, length(Axis::Row)?, length(Axis::Column)?)
    }

    pub(in crate::eval) fn argument_bound(&self, argument: &Ast, sheet: SheetHandle) -> SizeBound {
        if ast_produces_array(argument, Shapes::top(self.name_scope(sheet))) {
            return self.size_bound(argument, sheet);
        }

        // A LAMBDA parameter can still be an array.
        if node_shape(argument) == Shape::Scalar {
            SizeBound::CELL
        } else {
            SizeBound::UNKNOWN
        }
    }

    /// Runs `check`, a function's own limit, on the exact size of `argument`
    /// before anything is calculated, when the formula tells that size.
    pub(in crate::eval) fn check_known_size<T>(
        &self,
        argument: &Ast,
        sheet: SheetHandle,
        check: impl FnOnce(Extent) -> FormulaResult<T>,
    ) -> FormulaResult<()> {
        let bound = self.argument_bound(argument, sheet);
        bound.refuse_too_large()?;
        if let Some(extent) = bound.known() {
            check(extent)?;
        }

        Ok(())
    }

    pub(in crate::eval) fn operator_bound(
        &self,
        left: &Ast,
        right: &Ast,
        sheet: SheetHandle,
    ) -> SizeBound {
        self.argument_bound(left, sheet)
            .covering(self.argument_bound(right, sheet))
    }

    pub(in crate::eval) fn chain_bound(
        &self,
        chain: &OperatorChain,
        sheet: SheetHandle,
    ) -> SizeBound {
        chain.operands().fold(SizeBound::CELL, |covered, operand| {
            covered.covering(self.argument_bound(operand, sheet))
        })
    }

    /// For arguments that are one error value when they are refused.
    pub(in crate::eval) fn broadcast_bound<'a>(
        &self,
        arguments: impl IntoIterator<Item = &'a Ast>,
        sheet: SheetHandle,
    ) -> SizeBound {
        let mut covered = SizeBound::CELL;
        for argument in arguments {
            let bound = self.argument_bound(argument, sheet).or_error_value();
            covered = covered.covering(bound);
        }

        covered
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node tells nothing about its size"
    )]
    fn size_bound(&self, ast: &Ast, sheet: SheetHandle) -> SizeBound {
        let names = self.name_scope(sheet);
        if let Some(range) = range_from_ast(ast, names) {
            return self.range_bound(range);
        }

        match ast {
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
                self.operator_bound(left, right, sheet)
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
                self.argument_bound(inner, sheet)
            }
            Ast::Chain(chain, _) => self.chain_bound(chain, sheet),
            Ast::Func(func, arguments, _) => {
                if lifts(*func, arguments, Shapes::top(names)) {
                    return self.lifted_bound(*func, arguments, sheet);
                }

                self.call_bound(*func, arguments, sheet)
            }
            Ast::LetSlot { expression, .. } => self.size_bound(expression, sheet),
            Ast::DefinedName(used, _) => names
                .read(*used)
                .with_formula(|formula| self.size_bound(formula, sheet))
                .unwrap_or(SizeBound::UNKNOWN),
            Ast::Array(array) => SizeBound::exactly(array.rows(), array.columns()),
            _ => SizeBound::UNKNOWN,
        }
    }

    /// Reading a range stops at the sheet's last row and column.
    fn range_bound(&self, range: CellRange) -> SizeBound {
        ClippedRange::of(self, range).map_or(SizeBound::UNKNOWN, |clipped| {
            let read = Extent {
                rows: clipped.rows,
                columns: clipped.columns,
            };
            let written = Extent {
                rows: usize_from_u32(range.row_end - range.row_start) + 1,
                columns: usize_from_u32(range.col_end - range.col_start) + 1,
            };
            SizeBound::of_range(read, written)
        })
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other function gives no array, or one whose size only its evaluation tells"
    )]
    pub(in crate::eval) fn call_bound(
        &self,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
    ) -> SizeBound {
        let Some(source) = arguments.first() else {
            return SizeBound::UNKNOWN;
        };

        match func {
            Func::AnchorArray => self.size_bound(&self.spill_reference(arguments, sheet), sheet),
            Func::Sort => self.argument_bound(source, sheet),
            Func::Filter | Func::Unique | Func::TrimRange => {
                self.argument_bound(source, sheet).or_smaller()
            }
            Func::Index => self.size_bound(source, sheet).or_smaller(),
            Func::FormulaText | Func::IsFormula => self.size_bound(first_area(source), sheet),
            Func::Transpose => self
                .argument_bound(source, sheet)
                .and_then(&|extent| SizeBound::exactly(extent.columns, extent.rows)),
            Func::Take => self.cut_bound(Cut::Take, arguments, sheet),
            Func::Drop => self.cut_bound(Cut::Drop, arguments, sheet),
            Func::ChooseRows => self
                .argument_bound(source, sheet)
                .and_then(&|extent| SizeBound::exactly(arguments.len() - 1, extent.columns)),
            Func::ChooseCols => self
                .argument_bound(source, sheet)
                .and_then(&|extent| SizeBound::exactly(extent.rows, arguments.len() - 1)),
            Func::Sequence => sequence_bound(arguments),
            Func::Let => expand_let_ast(arguments).map_or(SizeBound::UNKNOWN, |expanded| {
                self.argument_bound(&expanded.ast, sheet)
            }),
            Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose => {
                self.branches_bound(func, arguments, sheet)
            }
            Func::Analysis(id) => crate::eval::analysis::size_bound(self, id, arguments, sheet),
            _ => SizeBound::UNKNOWN,
        }
    }

    fn cut_bound(&self, cut: Cut, arguments: &[Ast], sheet: SheetHandle) -> SizeBound {
        let kept = |size: usize, index: usize| match WrittenCount::of(arguments, index) {
            WrittenCount::Number(count) => cut.kept(size, Some(count)).ok().map(|kept| kept.len()),
            WrittenCount::Omitted | WrittenCount::Computed => Some(size),
        };

        let bound =
            self.argument_bound(&arguments[0], sheet)
                .and_then(
                    &|Extent { rows, columns }| match (kept(rows, 1), kept(columns, 2)) {
                        (Some(kept_rows), Some(kept_columns)) => {
                            SizeBound::exactly(kept_rows, kept_columns)
                        }
                        _ => SizeBound::UNKNOWN,
                    },
                );

        let is_computed =
            |index: usize| matches!(WrittenCount::of(arguments, index), WrittenCount::Computed);
        if is_computed(1) || is_computed(2) {
            bound.or_smaller()
        } else {
            bound
        }
    }
}
