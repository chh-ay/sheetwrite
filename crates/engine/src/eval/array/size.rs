//! The largest size an array expression can have, read from the formula
//! alone. Every error is left to the evaluation to report.
//!
//! The walk is as deep as the formula, which the parser limits.

use crate::calc::{Ast, Func, OperatorChain, Shape};
use crate::convert::usize_from_u32;
use crate::eval::expand_let_ast;
use crate::eval::lift::lifts;
use crate::eval::matrix::{optional_ast, range_from_ast};
use crate::eval::shape::{Extent, SizeBound};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaResult};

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
    let count = |index: usize| match WrittenCount::of(arguments, index) {
        WrittenCount::Number(count) => Some(count),
        WrittenCount::Omitted => Some(1),
        WrittenCount::Computed => None,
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

        if let Ast::DefinedName(id, _) = ast {
            let read = names.read(*id);
            if let Some(bound) = read.with_formula(|formula| self.spill_bound(formula, sheet)) {
                return bound;
            }
        }

        ast_produces_array(ast, Shapes::top(names)).then(|| self.size_bound(ast, sheet))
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
            Ast::DefinedName(id, _) => names
                .read(*id)
                .with_formula(|formula| self.size_bound(formula, sheet))
                .unwrap_or(SizeBound::UNKNOWN),
            Ast::Array(array) => SizeBound::exactly(array.rows(), array.columns()),
            _ => SizeBound::UNKNOWN,
        }
    }

    /// Reading a range stops at the sheet's last row and column.
    fn range_bound(&self, range: CellRange) -> SizeBound {
        let Some(data) = self.sheets.get(range.sheet.index()) else {
            return SizeBound::UNKNOWN;
        };

        let length = |start: u32, end: u32, count: usize| {
            (usize_from_u32(end) + 1)
                .min(count)
                .checked_sub(usize_from_u32(start))
        };

        match (
            length(range.row_start, range.row_end, data.cells.row_count()),
            length(range.col_start, range.col_end, data.cells.n_cols()),
        ) {
            (Some(rows @ 1..), Some(columns @ 1..)) => SizeBound::exactly(rows, columns),
            _ => SizeBound::UNKNOWN,
        }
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
            Func::Unique | Func::TrimRange => self.argument_bound(source, sheet).or_smaller(),
            Func::Filter => {
                let kept = self.argument_bound(source, sheet).or_smaller();
                match optional_ast(arguments, 2) {
                    Some(if_empty) => kept.covering(self.argument_bound(if_empty, sheet)),
                    None => kept,
                }
            }
            Func::Index => self.size_bound(source, sheet).or_smaller(),
            Func::FormulaText | Func::IsFormula => self.size_bound(first_area(source), sheet),
            Func::Transpose => self
                .argument_bound(source, sheet)
                .and_then(|extent| SizeBound::exactly(extent.columns, extent.rows)),
            Func::Take => self.cut_bound(Cut::Take, arguments, sheet),
            Func::Drop => self.cut_bound(Cut::Drop, arguments, sheet),
            Func::ChooseRows | Func::ChooseCols => {
                self.chosen_bound(func, source, &arguments[1..], sheet)
            }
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

    /// A list chooses a row or column with each of its elements.
    fn chosen_bound(
        &self,
        func: Func,
        source: &Ast,
        choices: &[Ast],
        sheet: SheetHandle,
    ) -> SizeBound {
        let chosen: Option<usize> = choices
            .iter()
            .map(|choice| self.argument_bound(choice, sheet).known())
            .map(|extent| extent.map(Extent::cells))
            .sum();
        let Some(count) = chosen else {
            return SizeBound::UNKNOWN;
        };

        self.argument_bound(source, sheet)
            .and_then(|Extent { rows, columns }| {
                if func == Func::ChooseRows {
                    SizeBound::exactly(count, columns)
                } else {
                    SizeBound::exactly(rows, count)
                }
            })
    }

    fn cut_bound(&self, cut: Cut, arguments: &[Ast], sheet: SheetHandle) -> SizeBound {
        let kept = |size: usize, index: usize| match WrittenCount::of(arguments, index) {
            WrittenCount::Number(count) => cut.kept(size, Some(count)).ok().map(|kept| kept.len()),
            WrittenCount::Omitted | WrittenCount::Computed => Some(size),
        };

        let bound =
            self.argument_bound(&arguments[0], sheet)
                .and_then(
                    |Extent { rows, columns }| match (kept(rows, 1), kept(columns, 2)) {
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
