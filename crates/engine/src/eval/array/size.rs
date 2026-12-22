//! The largest size an array expression can have, read from the formula
//! alone. Every error is left to the evaluation to report.

use crate::calc::{Ast, Func};
use crate::convert::usize_from_u32;
use crate::eval::expand_let_ast;
use crate::eval::lift::lifts;
use crate::eval::matrix::{optional_ast, range_from_ast};
use crate::eval::shape::{Extent, SizeBound};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::CellRange;

use super::produces::{ast_produces_array, first_area, static_integer, Shapes};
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
            SizeBound::at_most(rows, columns)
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
            let expanded = expand_let_ast(arguments).ok()?;
            return self.spill_bound(&expanded.ast, sheet);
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
            self.size_bound(argument, sheet)
        } else {
            SizeBound::CELL
        }
    }

    pub(in crate::eval) fn broadcast_bound<'a>(
        &self,
        arguments: impl IntoIterator<Item = &'a Ast>,
        sheet: SheetHandle,
    ) -> SizeBound {
        let mut covered = SizeBound::CELL;
        for argument in arguments {
            covered = covered.with(self.argument_bound(argument, sheet), |so_far, next| {
                SizeBound::at_most(so_far.rows.max(next.rows), so_far.columns.max(next.columns))
            });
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
                self.broadcast_bound([&**left, &**right], sheet)
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
                self.argument_bound(inner, sheet)
            }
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
            Ast::Array(array) => SizeBound::at_most(array.rows(), array.columns()),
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
            (Some(rows @ 1..), Some(columns @ 1..)) => SizeBound::at_most(rows, columns),
            _ => SizeBound::UNKNOWN,
        }
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other function gives no array, or one whose size only its evaluation tells"
    )]
    fn call_bound(&self, func: Func, arguments: &[Ast], sheet: SheetHandle) -> SizeBound {
        let Some(source) = arguments.first() else {
            return SizeBound::UNKNOWN;
        };

        match func {
            Func::AnchorArray => self.size_bound(&self.spill_reference(arguments, sheet), sheet),
            Func::Filter | Func::Sort | Func::Unique | Func::TrimRange => {
                self.argument_bound(source, sheet)
            }
            Func::Index => self.size_bound(source, sheet),
            Func::FormulaText | Func::IsFormula => self.size_bound(first_area(source), sheet),
            Func::Transpose => self
                .argument_bound(source, sheet)
                .and_then(|extent| SizeBound::at_most(extent.columns, extent.rows)),
            Func::Take => self.cut_bound(Cut::Take, arguments, sheet),
            Func::Drop => self.cut_bound(Cut::Drop, arguments, sheet),
            Func::ChooseRows => self
                .argument_bound(source, sheet)
                .and_then(|extent| SizeBound::at_most(arguments.len() - 1, extent.columns)),
            Func::ChooseCols => self
                .argument_bound(source, sheet)
                .and_then(|extent| SizeBound::at_most(extent.rows, arguments.len() - 1)),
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

        self.argument_bound(&arguments[0], sheet)
            .and_then(
                |Extent { rows, columns }| match (kept(rows, 1), kept(columns, 2)) {
                    (Some(kept_rows), Some(kept_columns)) => {
                        SizeBound::at_most(kept_rows, kept_columns)
                    }
                    _ => SizeBound::UNKNOWN,
                },
            )
    }
}
