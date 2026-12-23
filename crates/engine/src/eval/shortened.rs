//! Arrays that go on past a sheet's data, calculated without the long empty
//! end.
//!
//! `(A1:A1048576="x")*B1:B1048576` has 1,048,576 rows. On a sheet of 8 rows
//! all but the first 8 are calculated from empty cells, so they are equal.
//! `(A1:A9="x")*B1:B9` has one of them, its last. A function that would do the
//! same with a million copies of that row as with one takes the short copy.
//!
//! The proof is made from the formula alone, before anything is calculated:
//! every element has to come from the elements at its own place, or, for
//! functions such as `CHOOSECOLS` and `SORT`, from those in rows that stay
//! together. Anything else is calculated in full.

use super::analysis::{HSTACK_ID, SORTBY_ID};
use super::array::{ast_produces_array, written_range};
use super::clipped_range::ClippedRange;
use super::matrix::{range_from_ast, EvalMatrix, SPILL_MAX_COLS};
use super::reference::range_ast;
use super::shape::Extent;
use super::value::{bool_from_value, number_from_value};
use super::{EvalAt, EvalPass, Shapes};
use crate::calc::{value_args, Ast, BinaryOperator, ChainStep, Func, Op, OperatorChain};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FormulaError, Value};

/// What a function does with the last row, which stands for all later ones.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reduction {
    /// It adds the numbers up, so zeros change nothing.
    Sum,
    /// It reads the numbers, however many there are.
    Numbers,
    /// It joins the texts, where empty ones change nothing.
    Texts,
    /// It gives the same for one value as for many equal ones, such as `MAX`
    /// or a search from the top.
    Repeats,
}

impl Reduction {
    /// What `func` does with the argument at `index`, when its size doesn't
    /// matter.
    pub(super) fn of(func: Func, arguments: &[Ast], index: usize) -> Option<Self> {
        match func {
            Func::Sum => Some(Self::Sum),
            Func::SumProduct if arguments.len() == 1 => Some(Self::Sum),
            Func::Average | Func::Count => Some(Self::Numbers),
            Func::Max | Func::Min | Func::And | Func::Or => Some(Self::Repeats),
            Func::Concat => Some(Self::Texts),
            // The second argument says whether empty texts are left out.
            Func::TextJoin
                if index >= 2
                    && matches!(arguments.get(1), Some(Ast::Missing | Ast::Bool(true))) =>
            {
                Some(Self::Texts)
            }
            _ => None,
        }
    }

    /// Whether more elements equal to `value` change nothing. An error ends
    /// each of these functions, or, in `COUNT`, isn't counted.
    fn ignores_copies_of(self, value: &Value) -> bool {
        match (self, value) {
            (Self::Repeats, _) | (_, Value::Blank) => true,
            (Self::Texts, Value::Text(text)) => text.is_empty(),
            (Self::Texts, Value::Bool(_)) => false,
            (_, Value::Text(_) | Value::Bool(_)) => true,
            (_, Value::Error(_)) => true,
            (Self::Sum, Value::Number(number)) => *number == 0.0,
            (Self::Numbers | Self::Texts, Value::Number(_)) => false,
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

    /// Where a range ends before another one, `#N/A` begins, so a copy has to
    /// reach past that end. One line repeats and has none.
    fn add(&mut self, written: usize, stored: usize) {
        if written != self.written && written != 1 && self.written != 1 {
            self.is_even = false;
            self.longest = self.longest.max(written.min(self.written));
        }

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
    sheet: SheetHandle,
    shapes: Shapes<'a>,
    names: NameScope<'a>,
    rows: Axis,
    columns: Axis,
    /// Whether the argument has a list of `ROW`, whose elements differ where
    /// the cells are empty.
    has_list: bool,
}

/// Whether `func` moves or picks whole rows or columns, so that a copy has to
/// keep every column of its arguments.
const fn keeps_rows_together(func: Func) -> bool {
    matches!(
        func,
        Func::ChooseCols | Func::Sort | Func::Analysis(HSTACK_ID | SORTBY_ID)
    )
}

/// Whether every element of a call of `func` reads the argument at `index`
/// whole, such as the list of `COUNTIF(A:A,A:A)`, so that a copy keeps it.
fn is_shared(func: Func, index: usize) -> bool {
    let pairs_all = matches!(
        func,
        Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Row
    );
    !pairs_all && !value_args(func).takes(index)
}

impl Proof<'_> {
    fn holds(&mut self, ast: &Ast) -> bool {
        if let Some(range) = written_range(ast, self.names) {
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

    /// The number of columns of `part`, whose rows are kept together.
    fn add_rows_of(&mut self, part: &Ast) -> Option<usize> {
        let mut inner = Proof {
            rows: Axis::EMPTY,
            columns: Axis::EMPTY,
            ..*self
        };
        if !inner.holds(part) {
            return None;
        }

        self.rows.add(inner.rows.written, inner.rows.longest);
        self.rows.is_even &= inner.rows.is_even;
        self.has_list |= inner.has_list;
        Some(inner.columns.written)
    }

    /// A result with `columns` columns, none of which a copy leaves out.
    fn add_all_columns(&mut self, columns: usize) -> bool {
        self.columns.add(columns, columns);
        true
    }

    fn are_single_values(&self, arguments: &[Ast]) -> bool {
        arguments
            .iter()
            .all(|argument| !ast_produces_array(argument, self.shapes))
    }

    /// Whether the arguments of `func` that take one value are lists, so that
    /// it is called once for each element.
    fn is_called_per_element(&self, func: Func, arguments: &[Ast]) -> bool {
        self.store
            .lifted_bound(func, arguments, self.sheet)
            .known()
            .is_some_and(|size| size.cells() > 1)
    }

    fn chosen_columns_hold(&mut self, arguments: &[Ast]) -> bool {
        let [source, chosen @ ..] = arguments else {
            return false;
        };

        self.are_single_values(chosen)
            && self.add_rows_of(source).is_some()
            && self.add_all_columns(chosen.len())
    }

    fn stacked_columns_hold(&mut self, arguments: &[Ast]) -> bool {
        let columns: Option<usize> = arguments
            .iter()
            .map(|argument| self.add_rows_of(argument))
            .sum();
        columns.is_some_and(|columns| self.add_all_columns(columns))
    }

    /// `SORT` and `SORTBY` move rows, but empty ones stay at the end: they come
    /// last in either order. So `source` and the keys have to be ranges, whose
    /// ends are empty cells.
    fn sorted_holds(&mut self, source: &Ast, keys: &[&Ast]) -> bool {
        let are_ranges = std::iter::once(&source)
            .chain(keys)
            .all(|part| written_range(part, self.names).is_some());
        if !are_ranges {
            return false;
        }

        let Some(columns) = self.add_rows_of(source) else {
            return false;
        };
        keys.iter().all(|key| self.add_rows_of(key).is_some()) && self.add_all_columns(columns)
    }

    fn call_holds(&mut self, func: Func, arguments: &[Ast]) -> bool {
        match func {
            Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch => {
                arguments.iter().all(|argument| self.holds(argument))
            }
            Func::ChooseCols => self.chosen_columns_hold(arguments),
            Func::Analysis(HSTACK_ID) => self.stacked_columns_hold(arguments),
            Func::Sort => {
                let [source, options @ ..] = arguments else {
                    return false;
                };
                let sorts_rows =
                    matches!(options.get(2), None | Some(Ast::Missing | Ast::Bool(false)));
                sorts_rows && self.are_single_values(options) && self.sorted_holds(source, &[])
            }
            Func::Analysis(SORTBY_ID) => {
                let [source, rules @ ..] = arguments else {
                    return false;
                };
                let keys: Vec<&Ast> = rules.iter().step_by(2).collect();
                rules
                    .iter()
                    .skip(1)
                    .step_by(2)
                    .all(|order| !ast_produces_array(order, self.shapes))
                    && self.sorted_holds(source, &keys)
            }
            // Each element is another number.
            Func::RandBetween => false,
            Func::Row => arguments
                .first()
                .and_then(|reference| range_from_ast(reference, self.names))
                .is_some_and(|range| self.add_row_list(range)),
            _ => arguments.iter().enumerate().all(|(index, argument)| {
                if is_shared(func, index) {
                    !ast_produces_array(argument, self.shapes)
                        || self.is_called_per_element(func, arguments)
                } else {
                    self.holds(argument)
                }
            }),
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
    fn with_all_columns(self) -> Self {
        match self {
            Self::Start(Extent { rows, .. }) => Self::Start(Extent {
                rows,
                columns: SPILL_MAX_COLS,
            }),
            Self::CellAt(_) => self,
        }
    }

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
        if let Some(range) = written_range(ast, names) {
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
            Ast::Func(func, arguments, shape) if keeps_rows_together(*func) => {
                let kept = self.with_all_columns();
                let copies = arguments.iter().map(|part| kept.copy(part, shapes, names));
                Ast::Func(*func, copies.collect(), *shape)
            }
            Ast::Func(func, arguments, shape) => {
                let copies = arguments.iter().enumerate().map(|(index, part)| {
                    if is_shared(*func, index) {
                        part.clone()
                    } else {
                        copied(part)
                    }
                });
                Ast::Func(*func, copies.collect(), *shape)
            }
            _ => ast.clone(),
        }
    }
}

/// Expressions that short copies of one length can stand for.
struct Shortened<'a> {
    store: &'a CellStore,
    at: EvalAt,
    rows: Axis,
    columns: Axis,
}

impl<'a> Shortened<'a> {
    /// `None` when nothing in `parts` goes far past the data, or when one of
    /// them isn't calculated element by element.
    fn of(
        store: &'a CellStore,
        parts: &[&Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Self> {
        let names = store.name_scope(at.sheet);
        let mut proof = Proof {
            store,
            sheet: at.sheet,
            shapes: pass.shapes(names),
            names,
            rows: Axis::EMPTY,
            columns: Axis::EMPTY,
            has_list: false,
        };
        let holds = parts.iter().all(|part| proof.holds(part));
        if !holds || !(proof.rows.is_cut() || proof.columns.is_cut()) {
            return None;
        }

        let Proof {
            rows,
            columns,
            has_list,
            ..
        } = proof;
        let shortened = Self {
            store,
            at,
            rows,
            columns,
        };
        if !has_list {
            return Some(shortened);
        }

        // A condition with a random number would be drawn again for the copy.
        let drawn = store.random.state();
        let has_one_end = columns.written == 1
            && rows.is_even
            && parts.iter().all(|part| shortened.ends_alike(part, pass))
            && store.random.state() == drawn;
        has_one_end.then_some(shortened)
    }

    /// The part of each range that a copy keeps.
    fn kept(&self) -> Extent {
        Extent {
            rows: self.rows.written.min(self.rows.short()),
            columns: self.columns.written.min(self.columns.short()),
        }
    }

    /// The short copy of `part`, unless its size isn't that of the ranges.
    fn copy_of(&self, part: &Ast, pass: &mut EvalPass<'_>) -> Option<EvalMatrix> {
        let kept = self.kept();
        self.matrix(Kept::Start(kept), part, pass)?
            .ok()
            .filter(|matrix| matrix.size() == kept)
    }

    /// `short` with its last row and column repeated up to the written size.
    fn with_end(&self, short: &EvalMatrix) -> Option<EvalMatrix> {
        let (rows, columns) = (self.rows.written, self.columns.written);
        let cells = EvalMatrix::validate_shape(rows, columns, 1, 0).ok()?;
        let mut values: Vec<Value> = Vec::new();
        values.try_reserve_exact(cells).ok()?;

        for row in short.values.chunks(short.columns) {
            let last = row.last()?;
            values.extend_from_slice(row);
            values.extend(std::iter::repeat_n(last, columns - row.len()).cloned());
        }
        // Doubles what is there of the end.
        let end = values.len() - columns;
        while values.len() < cells {
            let added = (values.len() - end).min(cells - values.len());
            values.extend_from_within(end..end + added);
        }

        Some(EvalMatrix::new(rows, columns, values))
    }

    /// Whether `ignores` holds for each element that stands for later ones.
    fn ends_ignored(&self, matrix: &EvalMatrix, ignores: impl Fn(&Value) -> bool) -> bool {
        let mut lines = matrix.values.chunks(matrix.columns);
        let last_column = || lines.clone().filter_map(<[Value]>::last);

        (!self.columns.is_cut() || last_column().all(&ignores))
            && (!self.rows.is_cut()
                || lines
                    .next_back()
                    .is_some_and(|row| row.iter().all(&ignores)))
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
        self.store.eval_array(&copy, sheet, pass, depth)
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

/// An array without its empty end.
pub(super) struct ShortArray {
    pub(super) matrix: EvalMatrix,
    /// The size with that end.
    pub(super) written: Extent,
}

impl CellStore {
    /// The array `ast`, calculated only as far as its elements differ. `None`
    /// when it doesn't go far past the data, or when that isn't known.
    pub(super) fn repeated_end_array(
        &self,
        ast: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalMatrix> {
        let is_calculated = matches!(
            ast,
            Ast::Bin(..)
                | Ast::Cmp(..)
                | Ast::Neg(..)
                | Ast::Pos(..)
                | Ast::Percent(..)
                | Ast::Chain(..)
                | Ast::Func(..)
        );
        if !is_calculated {
            return None;
        }

        let shortened = Shortened::of(self, &[ast], at, pass)?;
        shortened.with_end(&shortened.copy_of(ast, pass)?)
    }

    /// The array `argument` of a function that does `reduction`, without the
    /// empty end that changes nothing for it. `None` when the argument has no
    /// such end; then the caller calculates it in full.
    pub(super) fn shortened_array(
        &self,
        reduction: Reduction,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<ShortArray> {
        // A range on its own is read in place.
        if range_from_ast(argument, self.name_scope(at.sheet)).is_some() {
            return None;
        }

        let shortened = Shortened::of(self, &[argument], at, pass)?;
        let matrix = shortened.copy_of(argument, pass)?;
        let is_settled =
            shortened.ends_ignored(&matrix, |value| reduction.ignores_copies_of(value));

        is_settled.then(|| ShortArray {
            matrix,
            written: Extent {
                rows: shortened.rows.written,
                columns: shortened.columns.written,
            },
        })
    }

    /// `SUMPRODUCT` of arguments that go on past the data, when the products
    /// there are zero.
    pub(super) fn shortened_products(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let parts: Vec<&Ast> = arguments.iter().collect();
        let shortened = Shortened::of(self, &parts, at, pass)?;
        let kept = shortened.kept();
        let mut products = vec![1.0; kept.cells()];
        for part in parts {
            // One value or another shape is #VALUE!; the general path says so.
            let factors = shortened.copy_of(part, pass)?;
            for (product, factor) in products.iter_mut().zip(&factors.values) {
                match factor {
                    Value::Number(number) => *product *= number,
                    Value::Error(error) => return Some(Value::Error(*error)),
                    Value::Text(_) | Value::Bool(_) | Value::Blank => *product = 0.0,
                }
            }
        }

        let products = products.into_iter().map(Value::Number).collect();
        let products = EvalMatrix::new(kept.rows, kept.columns, products);
        let is_settled = shortened.ends_ignored(&products, |product| {
            Reduction::Sum.ignores_copies_of(product)
        });
        is_settled.then(|| {
            let numbers = products.values.iter().map(|product| match product {
                Value::Number(number) => *number,
                _ => 0.0,
            });
            Value::number(numbers.sum())
        })
    }

    /// `source` without its end of empty values, for a function that skips
    /// them. `None` when it has no such end.
    pub(super) fn without_blank_end(
        &self,
        source: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalMatrix> {
        let shortened = Shortened::of(self, &[source], at, pass)?;
        let matrix = shortened.copy_of(source, pass)?;
        shortened
            .ends_ignored(&matrix, |value| matches!(value, Value::Blank))
            .then_some(matrix)
    }

    /// `arguments` with a short copy of the first, when the copy has the first
    /// `count` rows.
    pub(super) fn with_first_rows(
        &self,
        arguments: &[Ast],
        count: f64,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Vec<Ast>> {
        let copies = self.shortened_rows(1, arguments, at, pass)?;
        let Extent { rows, .. } = self.argument_bound(&copies[0], at.sheet).known()?;
        (count >= 1.0 && count <= f64::from(u32_from_usize(rows))).then_some(copies)
    }

    /// The arguments of `FILTER`, `UNIQUE` or `TAKE` with fewer rows, when
    /// `parts`, the first of them, go on past the data. The caller checks that
    /// the last row, which stands for all later ones, changes nothing.
    pub(super) fn shortened_rows(
        &self,
        parts: usize,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Vec<Ast>> {
        let (cut, rest) = arguments.split_at_checked(parts)?;
        let shortened = Shortened::of(self, &cut.iter().collect::<Vec<_>>(), at, pass)?;
        if shortened.columns.is_cut() || !shortened.rows.is_even {
            return None;
        }

        let names = self.name_scope(at.sheet);
        let kept = Kept::Start(shortened.kept());
        let copies = cut
            .iter()
            .map(|part| kept.copy(part, pass.shapes(names), names));
        Some(copies.chain(rest.iter().cloned()).collect())
    }
}
