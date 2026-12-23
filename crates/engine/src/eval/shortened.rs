//! Arrays that go on past a sheet's data, calculated without the long empty
//! end.
//!
//! `(A1:A1048576="x")*B1:B1048576` has 1,048,576 rows. On a sheet of 8 rows
//! all but the first 8 are calculated from empty cells, so they are equal.
//! `(A1:A9="x")*B1:B9` has one of them, its last. A function that would do the
//! same with a million copies of that row as with one takes the short copy.
//!
//! The proof is made from the formula alone, before anything is calculated:
//! every element has to come from the elements at its own place. Anything
//! else, such as `SORT` or a function this file doesn't know, is calculated
//! in full.

use super::array::ast_produces_array;
use super::clipped_range::ClippedRange;
use super::lift::ValueArgs;
use super::matrix::{range_from_ast, EvalMatrix};
use super::reference::range_ast;
use super::shape::Extent;
use super::value::{bool_from_value, number_from_value};
use super::{EvalAt, EvalPass, Shapes};
use crate::calc::{value_args, Ast, BinaryOperator, ChainStep, Func, Op, OperatorChain};
use crate::convert::u32_from_usize;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, Value};

/// What a function does with the last row, which stands for all later ones.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reduction {
    /// It adds the numbers up, so zeros change nothing.
    Sum,
    /// It reads the numbers, however many there are.
    Numbers,
    /// It gives the same for one value as for many equal ones.
    Extreme,
}

impl Reduction {
    /// What `func` does with each of these `arguments`, when their size
    /// doesn't matter to it.
    pub(super) fn of(func: Func, arguments: &[Ast]) -> Option<Self> {
        match func {
            Func::Sum => Some(Self::Sum),
            Func::SumProduct if arguments.len() == 1 => Some(Self::Sum),
            Func::Average | Func::Count => Some(Self::Numbers),
            Func::Max | Func::Min | Func::And | Func::Or => Some(Self::Extreme),
            _ => None,
        }
    }

    /// Whether more elements equal to `value` change nothing. An error ends
    /// each of these functions, or, in `COUNT`, isn't counted.
    fn ignores_copies_of(self, value: &Value) -> bool {
        match (self, value) {
            (Self::Extreme, _) | (_, Value::Text(_) | Value::Bool(_) | Value::Blank) => true,
            (_, Value::Error(_)) => true,
            (Self::Sum, Value::Number(number)) => *number == 0.0,
            (Self::Numbers, Value::Number(_)) => false,
        }
    }
}

/// One axis of the ranges in an argument, as they are found.
#[derive(Clone, Copy)]
struct Axis {
    /// The longest part of a range that has an end of its own: its data, or
    /// all of it when it doesn't go past the data.
    longest: usize,
    /// The most written lines.
    written: usize,
    /// Whether every range has that many lines, or one, which repeats.
    is_even: bool,
}

impl Axis {
    const EMPTY: Self = Self {
        longest: 1,
        written: 1,
        is_even: true,
    };

    fn add(&mut self, written: usize, stored: usize) {
        self.is_even &= written == 1 || self.written == 1 || written == self.written;
        self.longest = self.longest.max(stored);
        self.written = self.written.max(written);
    }

    /// One line more than any range has data stands for all that follow.
    const fn short(self) -> usize {
        self.longest + 1
    }

    const fn is_cut(self) -> bool {
        self.written > self.short()
    }
}

/// The walk that proves that an argument is calculated element by element.
struct Proof<'a> {
    store: &'a CellStore,
    shapes: Shapes<'a>,
    names: NameScope<'a>,
    rows: Axis,
    columns: Axis,
    /// Whether the argument has a list of `ROW`, whose elements differ where
    /// the cells are empty.
    has_list: bool,
}

impl Proof<'_> {
    fn holds(&mut self, ast: &Ast) -> bool {
        if let Some(range) = range_from_ast(ast, self.names) {
            return self.add_range(range);
        }
        if let Ast::Array(array) = ast {
            self.rows.add(array.rows(), array.rows());
            self.columns.add(array.columns(), array.columns());
            return true;
        }
        // One value, whatever it is calculated from.
        if !ast_produces_array(ast, self.shapes) {
            return true;
        }

        match ast {
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
                self.holds(left) && self.holds(right)
            }
            Ast::Neg(operand, _) | Ast::Pos(operand, _) | Ast::Percent(operand, _) => {
                self.holds(operand)
            }
            Ast::Chain(chain, _) => chain.operands().all(|operand| self.holds(operand)),
            Ast::Func(func, arguments, _) => self.call_holds(*func, arguments),
            _ => false,
        }
    }

    fn add_range(&mut self, range: CellRange) -> bool {
        let Ok(clipped) = ClippedRange::of(self.store, range) else {
            return false;
        };
        let Ok(size) = self.store.array_size(range) else {
            return false;
        };

        let stored = |count: usize| if clipped.is_past_edge { 0 } else { count };
        self.rows.add(size.rows, stored(clipped.rows));
        self.columns.add(size.columns, stored(clipped.columns));
        true
    }

    /// The list of `ROW(range)`: one column, however wide the range is.
    fn add_row_list(&mut self, range: CellRange) -> bool {
        self.has_list = true;
        self.add_range(CellRange {
            col_end: range.col_start,
            ..range
        })
    }

    fn call_holds(&mut self, func: Func, arguments: &[Ast]) -> bool {
        match func {
            Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch => {
                arguments.iter().all(|argument| self.holds(argument))
            }
            Func::Row => arguments
                .first()
                .and_then(|reference| range_from_ast(reference, self.names))
                .is_some_and(|range| self.add_row_list(range)),
            _ => {
                let one_value: ValueArgs = value_args(func);
                arguments.iter().enumerate().all(|(index, argument)| {
                    if one_value.takes(index) {
                        self.holds(argument)
                    } else {
                        !ast_produces_array(argument, self.shapes)
                    }
                })
            }
        }
    }
}

/// Which cells of each range a copy keeps.
#[derive(Clone, Copy)]
enum Kept {
    /// The first rows and columns.
    Start(Extent),
    /// The one cell at this row, counted from the start of each range.
    CellAt(usize),
}

impl Kept {
    fn of(self, range: CellRange) -> CellRange {
        let line = |start: u32, end: u32, offset: usize| {
            end.min(start.saturating_add(u32_from_usize(offset)))
        };

        match self {
            Self::Start(Extent { rows, columns }) => CellRange::new(
                range.sheet,
                range.row_start,
                range.col_start,
                line(range.row_start, range.row_end, rows - 1),
                line(range.col_start, range.col_end, columns - 1),
            ),
            Self::CellAt(row) => {
                let row = line(range.row_start, range.row_end, row);
                CellRange::new(range.sheet, row, range.col_start, row, range.col_start)
            }
        }
    }

    /// A copy of `ast`, for which [`Proof`] holds, with these cells of each
    /// range.
    fn copy(self, ast: &Ast, shapes: Shapes<'_>, names: NameScope<'_>) -> Ast {
        if let Some(range) = range_from_ast(ast, names) {
            return range_ast(self.of(range));
        }
        if !ast_produces_array(ast, shapes) {
            return ast.clone();
        }

        let copied = |part: &Ast| self.copy(part, shapes, names);
        match ast {
            Ast::Bin(op, left, right, shape) => {
                Ast::Bin(*op, Box::new(copied(left)), Box::new(copied(right)), *shape)
            }
            Ast::Cmp(op, left, right, shape) => {
                Ast::Cmp(*op, Box::new(copied(left)), Box::new(copied(right)), *shape)
            }
            Ast::Neg(operand, shape) => Ast::Neg(Box::new(copied(operand)), *shape),
            Ast::Pos(operand, shape) => Ast::Pos(Box::new(copied(operand)), *shape),
            Ast::Percent(operand, shape) => Ast::Percent(Box::new(copied(operand)), *shape),
            Ast::Chain(chain, shape) => {
                let step = |step: &ChainStep| match step {
                    ChainStep::Binary(op, operand) => ChainStep::Binary(*op, copied(operand)),
                    ChainStep::Neg => ChainStep::Neg,
                    ChainStep::Pos => ChainStep::Pos,
                    ChainStep::Percent => ChainStep::Percent,
                };
                Ast::Chain(
                    Box::new(OperatorChain {
                        first: copied(&chain.first),
                        steps: chain.steps.iter().map(step).collect(),
                    }),
                    *shape,
                )
            }
            Ast::Func(func, arguments, shape) => {
                Ast::Func(*func, arguments.iter().map(copied).collect(), *shape)
            }
            _ => ast.clone(),
        }
    }
}

/// An argument that a short copy can stand for.
struct Shortened<'a> {
    store: &'a CellStore,
    argument: &'a Ast,
    at: EvalAt,
    rows: Axis,
    columns: Axis,
}

impl Shortened<'_> {
    /// `None` when nothing in the argument goes far past the data, or when it
    /// isn't calculated element by element.
    fn of<'a>(
        store: &'a CellStore,
        argument: &'a Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Shortened<'a>> {
        let names = store.name_scope(at.sheet);
        let mut proof = Proof {
            store,
            shapes: pass.shapes(names),
            names,
            rows: Axis::EMPTY,
            columns: Axis::EMPTY,
            has_list: false,
        };
        if !proof.holds(argument) || !(proof.rows.is_cut() || proof.columns.is_cut()) {
            return None;
        }

        let Proof {
            rows,
            columns,
            has_list,
            ..
        } = proof;
        let shortened = Shortened {
            store,
            argument,
            at,
            rows,
            columns,
        };
        let has_one_end = !has_list
            || (columns.written == 1 && rows.is_even && shortened.ends_alike(argument, pass));

        has_one_end.then_some(shortened)
    }

    fn matrix(
        &self,
        kept: Kept,
        part: &Ast,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        let EvalAt { sheet, depth } = self.at;
        let names = self.store.name_scope(sheet);
        let copy = kept.copy(part, pass.shapes(names), names);
        self.store.eval_dynamic_array(&copy, sheet, pass, depth)
    }

    /// The value of `part` where the cells are empty.
    fn end_value(&self, part: &Ast, pass: &mut EvalPass<'_>) -> Option<Value> {
        let end = Kept::CellAt(self.rows.short() - 1);
        match self.matrix(end, part, pass) {
            Some(matrix) => matrix.ok().map(EvalMatrix::into_first),
            None => Some(
                self.store
                    .eval_ast(part, self.at.sheet, pass, self.at.depth),
            ),
        }
    }

    fn has_list(&self, ast: &Ast) -> bool {
        match ast {
            Ast::Func(Func::Row, ..) => true,
            Ast::Func(_, arguments, _) => arguments.iter().any(|part| self.has_list(part)),
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
                self.has_list(left) || self.has_list(right)
            }
            Ast::Neg(operand, _) | Ast::Pos(operand, _) | Ast::Percent(operand, _) => {
                self.has_list(operand)
            }
            Ast::Chain(chain, _) => chain.operands().any(|operand| self.has_list(operand)),
            _ => false,
        }
    }

    /// Whether `ast` gives one value for all rows past the data, although it
    /// has a `ROW` list: a row number times zero is zero, and an `IF` that is
    /// false there never looks at it.
    fn ends_alike(&self, ast: &Ast, pass: &mut EvalPass<'_>) -> bool {
        if !self.has_list(ast) {
            return true;
        }

        match ast {
            Ast::Bin(Op::Mul, left, right, _) => {
                self.product_ends_in_zero(&[left.as_ref(), right.as_ref()], pass)
            }
            Ast::Chain(chain, _) if is_product(chain) => {
                self.product_ends_in_zero(&chain.operands().collect::<Vec<_>>(), pass)
            }
            Ast::Func(Func::If, arguments, _) => self.branch_ends_alike(arguments, pass),
            _ => false,
        }
    }

    fn product_ends_in_zero(&self, factors: &[&Ast], pass: &mut EvalPass<'_>) -> bool {
        let mut has_zero = false;
        for factor in factors {
            if matches!(factor, Ast::Func(Func::Row, ..)) {
                continue;
            }
            if self.has_list(factor) {
                return false;
            }

            let end = self.end_value(factor, pass);
            let Some(Ok(number)) = end.as_ref().map(number_from_value) else {
                return false;
            };
            has_zero |= number == 0.0;
        }

        has_zero
    }

    fn branch_ends_alike(&self, arguments: &[Ast], pass: &mut EvalPass<'_>) -> bool {
        let [condition, branches @ ..] = arguments else {
            return false;
        };
        if self.has_list(condition) {
            return false;
        }

        let end = self.end_value(condition, pass);
        let Some(Ok(is_met)) = end.as_ref().map(bool_from_value) else {
            return false;
        };
        branches
            .get(usize::from(!is_met))
            .is_none_or(|branch| self.ends_alike(branch, pass))
    }
}

fn is_product(chain: &OperatorChain) -> bool {
    chain.steps.iter().all(|step| {
        matches!(
            step,
            ChainStep::Binary(BinaryOperator::Arithmetic(Op::Mul), _)
        )
    })
}

impl CellStore {
    /// The array `argument` of a function that does `reduction`, without the
    /// empty end that changes nothing for it. `None` when the argument has no
    /// such end; then the caller calculates it in full.
    pub(super) fn shortened_array(
        &self,
        reduction: Reduction,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalMatrix> {
        let shortened = Shortened::of(self, argument, at, pass)?;
        let Shortened { rows, columns, .. } = shortened;
        let extent = Extent {
            rows: rows.written.min(rows.short()),
            columns: columns.written.min(columns.short()),
        };
        let matrix = shortened
            .matrix(Kept::Start(extent), argument, pass)?
            .ok()?;
        if matrix.size() != extent {
            return None;
        }

        let last_row = matrix.values.chunks(matrix.columns).last()?;
        let last_column = matrix
            .values
            .chunks(matrix.columns)
            .filter_map(<[Value]>::last);
        let is_settled = (!rows.is_cut()
            || last_row
                .iter()
                .all(|value| reduction.ignores_copies_of(value)))
            && (!columns.is_cut()
                || last_column
                    .into_iter()
                    .all(|value| reduction.ignores_copies_of(value)));

        is_settled.then_some(matrix)
    }
}
