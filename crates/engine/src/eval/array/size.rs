//! The largest size an array expression can have, read from the formula
//! alone. Every error is left to the evaluation to report.
//!
//! The walk is as deep as the formula, which the parser limits.

use crate::calc::{Ast, Func, OperatorChain, Shape};
use crate::eval::clipped_range::ClippedRange;
use crate::eval::expand_let_ast;
use crate::eval::lift::lifts;
use crate::eval::matrix::{optional_ast, range_from_ast, SPILL_MAX_COLS, SPILL_MAX_ROWS};
use crate::eval::reference_list::{has_several_positions, may_be_reference_list};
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

/// The size of `count` columns of an array, which `chosen` name. A column that
/// isn't there is `#VALUE!` for any size.
fn chosen_columns_bound(array: Extent, chosen: &[Ast], count: usize) -> SizeBound {
    let is_there = |column: &Ast| {
        static_integer(Some(column))
            .and_then(|number| usize::try_from(number.unsigned_abs()).ok())
            .is_none_or(|number| number <= array.columns)
    };
    if chosen.iter().all(is_there) {
        SizeBound::exactly(array.rows, count)
    } else {
        SizeBound::UNKNOWN
    }
}

fn chosen_argument(call: &Ast) -> Option<&Ast> {
    let Ast::Func(Func::Choose, arguments, _) = call else {
        return None;
    };

    let index = usize::try_from(static_integer(arguments.first())?).ok()?;
    arguments.get(index).filter(|_| index > 0)
}

/// A number of rows or columns that a function is asked for.
fn requested_count(arguments: &[Ast], index: usize) -> WrittenCount {
    // 2.9999999 can count as 3, which only the evaluation decides.
    if matches!(optional_ast(arguments, index), Some(Ast::Num(size)) if size.fract() != 0.0) {
        return WrittenCount::Computed;
    }
    WrittenCount::of(arguments, index)
}

/// Which arguments of `func` set the rows and the columns of its array.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "no other function is given the size of its array"
)]
const fn size_arguments(func: Func) -> Option<[usize; 2]> {
    match func {
        Func::Sequence => Some([0, 1]),
        Func::Offset => Some([3, 4]),
        Func::Analysis(id) => crate::eval::analysis::size_arguments(id),
        _ => None,
    }
}

/// The smallest extent that covers each of `extents`, and at least one cell.
fn covering(extents: impl Iterator<Item = Extent>) -> Extent {
    extents.fold(Extent::CELL, |so_far, next| Extent {
        rows: so_far.rows.max(next.rows),
        columns: so_far.columns.max(next.columns),
    })
}

fn sequence_bound(arguments: &[Ast]) -> SizeBound {
    let count = |index: usize| match requested_count(arguments, index) {
        WrittenCount::Number(count) => Some(count),
        WrittenCount::Omitted => Some(1),
        WrittenCount::Computed => None,
    };
    let counts = (count(0), count(1));
    let (Some(requested_rows), Some(requested_columns)) = counts else {
        return SizeBound::UNKNOWN;
    };

    Extent::requested(requested_rows, requested_columns)
        .map_or(SizeBound::UNKNOWN, |Extent { rows, columns }| {
            SizeBound::exactly(rows, columns)
        })
}

impl CellStore {
    /// How many rows or columns the arguments after the first of CHOOSEROWS or
    /// CHOOSECOLS name, when the formula tells it. A list counts with each entry;
    /// one that may fail as a whole has a single entry then, so it tells nothing.
    fn chosen_count(&self, chosen: &[Ast], sheet: SheetHandle) -> Option<usize> {
        chosen
            .iter()
            .map(|argument| self.argument_bound(argument, sheet).certain())
            .try_fold(0, |count: usize, list| count.checked_add(list?.cells()))
    }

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

    /// The most rows and the most columns that the array of `ast` can have, each on its
    /// own, when its `bound` doesn't tell the size. `None` if it does.
    pub(in crate::eval) fn largest_open_extent(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        bound: SizeBound,
    ) -> Option<Extent> {
        if bound.known().is_some() {
            return None;
        }
        bound
            .largest()
            .or_else(|| Some(self.unbounded_extent(ast, sheet)))
    }

    fn largest_extent(&self, ast: &Ast, sheet: SheetHandle) -> Extent {
        let largest = self.argument_bound(ast, sheet).largest();
        largest.unwrap_or_else(|| self.unbounded_extent(ast, sheet))
    }

    /// The largest extent of an array without a bound. Only a number that is calculated
    /// leaves a direction open, as in `SEQUENCE(A1)`. What INDIRECT leads to isn't
    /// foreseen, and counts as one cell.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node gives one cell, or a size that is known"
    )]
    fn unbounded_extent(&self, ast: &Ast, sheet: SheetHandle) -> Extent {
        let of = |part: &Ast| self.largest_extent(part, sheet);
        match ast {
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
                covering([left, right].into_iter().map(|side| of(side)))
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => of(inner),
            Ast::Chain(chain, _) => covering(chain.operands().map(of)),
            Ast::LetSlot { expression, .. } => of(expression),
            Ast::DefinedName(used, _) => {
                let read = self.name_scope(sheet).read(*used);
                let named = read.with_formula(|formula| self.unbounded_extent(formula, sheet));
                named.unwrap_or(Extent::CELL)
            }
            Ast::Func(func, arguments, _) => self.unbounded_call(*func, arguments, sheet),
            _ => Extent::CELL,
        }
    }

    fn unbounded_call(&self, func: Func, arguments: &[Ast], sheet: SheetHandle) -> Extent {
        let of = |part: &Ast| self.largest_extent(part, sheet);
        let Some([rows, columns]) = size_arguments(func) else {
            // It can turn or stack what it is given.
            let most = covering(arguments.iter().map(of));
            let side = most.rows.max(most.columns);
            return Extent {
                rows: side,
                columns: side,
            };
        };

        let source = if rows == 0 {
            Extent::CELL
        } else {
            arguments.first().map_or(Extent::CELL, of)
        };
        let most =
            |index: usize, omitted: usize, limit: usize| match requested_count(arguments, index) {
                WrittenCount::Number(count) => {
                    usize::try_from(count.unsigned_abs()).unwrap_or(limit)
                }
                WrittenCount::Omitted => omitted,
                WrittenCount::Computed => limit,
            };
        let one = Extent {
            rows: most(rows, source.rows, SPILL_MAX_ROWS),
            columns: most(columns, source.columns, SPILL_MAX_COLS),
        };
        // A list of references as the source, and an array of positions, which stand
        // before the size, give one reference for each entry.
        let shapes = Shapes::top(self.name_scope(sheet));
        let list = arguments
            .first()
            .filter(|source| rows > 0 && may_be_reference_list(source, shapes));
        let positions = arguments.iter().take(rows).skip(1);
        let listed = list.into_iter().chain(positions).map(of);
        covering(std::iter::once(one).chain(listed))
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
        if let Some(extent) = bound.known_values() {
            check(extent)?;
        }

        Ok(())
    }

    fn operator_bound(&self, left: &Ast, right: &Ast, sheet: SheetHandle) -> SizeBound {
        self.argument_bound(left, sheet)
            .covering(self.argument_bound(right, sheet))
            .unless_argument_fails()
    }

    fn chain_bound(&self, chain: &OperatorChain, sheet: SheetHandle) -> SizeBound {
        chain
            .operands()
            .fold(SizeBound::CELL, |covered, operand| {
                covered.covering(self.argument_bound(operand, sheet))
            })
            .unless_argument_fails()
    }

    /// For arguments that are one error value when they are refused.
    pub(in crate::eval) fn broadcast_bound<'a>(
        &self,
        arguments: impl IntoIterator<Item = &'a Ast>,
        sheet: SheetHandle,
    ) -> SizeBound {
        let mut covered = SizeBound::CELL;
        for argument in arguments {
            let bound = self.argument_bound(argument, sheet).or_unknown();
            covered = covered.covering(bound);
        }

        covered.unless_argument_fails()
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node tells nothing about its size"
    )]
    pub(in crate::eval) fn size_bound(&self, ast: &Ast, sheet: SheetHandle) -> SizeBound {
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

    fn range_bound(&self, range: CellRange) -> SizeBound {
        let Ok(clipped) = ClippedRange::of(self, range) else {
            return SizeBound::UNKNOWN;
        };
        let stored = Extent {
            rows: clipped.rows,
            columns: clipped.columns,
        };
        let written = self.written_size(range, stored);
        if stored == written && !clipped.is_past_edge {
            SizeBound::exactly(written.rows, written.columns)
        } else {
            SizeBound::past_sheet(written)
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
            // As many entries as there are positions, whatever its source holds.
            Func::Take | Func::Drop | Func::TrimRange
                if has_several_positions(func, arguments, Shapes::top(self.name_scope(sheet))) =>
            {
                SizeBound::UNKNOWN
            }
            Func::AnchorArray => self.size_bound(&self.spill_reference(arguments, sheet), sheet),
            Func::Sort => self.argument_bound(source, sheet),
            Func::Filter | Func::Unique | Func::TrimRange => {
                self.argument_bound(source, sheet).or_smaller()
            }
            Func::Index => self.size_bound(source, sheet).or_smaller(),
            Func::FormulaText | Func::IsFormula => self.size_bound(first_area(source), sheet),
            Func::Row | Func::Column => self.coordinates_bound(func == Func::Row, source, sheet),
            Func::Transpose => self
                .argument_bound(source, sheet)
                .and_then(|extent| SizeBound::exactly(extent.columns, extent.rows)),
            Func::Take => self.cut_bound(Cut::Take, arguments, sheet),
            Func::Drop => self.cut_bound(Cut::Drop, arguments, sheet),
            // They can bring a source that is too large within the limit.
            Func::ChooseRows | Func::ChooseCols => {
                let chosen = &arguments[1..];
                let Some(count) = self.chosen_count(chosen, sheet) else {
                    return SizeBound::UNKNOWN;
                };

                let array = self.argument_bound(source, sheet).or_unknown();
                array.and_then(|extent| match func {
                    Func::ChooseRows => SizeBound::exactly(count, extent.columns),
                    _ => chosen_columns_bound(extent, chosen, count),
                })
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

    fn cut_bound(&self, cut: Cut, arguments: &[Ast], sheet: SheetHandle) -> SizeBound {
        let kept = |size: usize, index: usize| match WrittenCount::of(arguments, index) {
            WrittenCount::Number(count) => cut.kept(size, Some(count)).ok().map(|kept| kept.len()),
            WrittenCount::Omitted | WrittenCount::Computed => Some(size),
        };

        let bound = self
            .argument_bound(&arguments[0], sheet)
            .or_unknown()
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
