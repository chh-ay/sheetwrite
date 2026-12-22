//! Bounded dynamic-array evaluation: the dispatch for every array
//! expression, the array functions (FILTER, SORT, UNIQUE, TAKE, DROP,
//! CHOOSECOLS, CHOOSEROWS, TRANSPOSE, SEQUENCE and TRIMRANGE), spill
//! references (`A1#`), and the size bound a spill is charged before its
//! evaluation.

use std::cmp::Ordering;
use std::ops::Range;

use rustc_hash::FxHashMap;
use std::rc::Rc;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::calc_reason::CalcReason;
use super::index::index_selects_whole_axis;
use super::lookup::{integer_arg, option_code};
use super::matrix::{
    intersection_range, optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_RECOMPUTE_CELLS,
};
use super::range_view::{RowReader, ValueRows};
use super::reference::{is_runtime_reference, RewriteAt, RewriteScope};
use super::shape::Extent;
use super::value::{bool_from_value, compare_values, number_from_value};
use super::{expand_let_ast, EvalAt, EvalPass, ExpandedLet};

mod items;
mod produces;
mod size;
mod spill_reference;

use items::{item_hash, items_equal};
pub(crate) use produces::ast_produces_array;
pub(crate) use produces::call_shape;
pub(crate) use produces::node_shape;
pub(crate) use produces::produces_array_with;
pub(super) use produces::static_integer;
pub(crate) use produces::Shapes;

#[derive(Clone, Copy)]
enum Cut {
    Take,
    Drop,
}

impl Cut {
    /// The indexes kept on an axis of `size`; a negative count is counted
    /// from the end.
    fn kept(self, size: usize, requested: Option<i64>) -> FormulaResult<Range<usize>> {
        let Some(count) = requested else {
            return Ok(0..size);
        };

        let counted = usize::try_from(count.unsigned_abs())
            .unwrap_or(usize::MAX)
            .min(size);
        let kept = match (self, count >= 0) {
            (Self::Take, true) => 0..counted,
            (Self::Take, false) => size - counted..size,
            (Self::Drop, true) => counted..size,
            (Self::Drop, false) => 0..size - counted,
        };

        if kept.is_empty() {
            return Err(CalcReason::EmptyArray.error());
        }
        Ok(kept)
    }
}

fn check_filter_size(array: Extent, include_cells: usize) -> FormulaResult<()> {
    let extra =
        include_cells * size_of::<Value>() + array.rows.max(array.columns) * size_of::<usize>();
    let array_cells = EvalMatrix::validate_shape(array.rows, array.columns, 2, extra)?;
    if array_cells + include_cells > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }

    Ok(())
}

fn check_sort_size(array: Extent, by_col: bool) -> FormulaResult<()> {
    let items = array.items(by_col);
    let order_and_key = size_of::<usize>() + size_of::<Option<&Value>>();
    EvalMatrix::validate_shape(array.rows, array.columns, 2, items * order_and_key)?;

    let comparisons = if items < 2 {
        0
    } else {
        items * (usize::BITS - items.leading_zeros()) as usize
    };
    if comparisons > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }

    Ok(())
}

fn check_unique_size(array: Extent, by_col: bool) -> FormulaResult<()> {
    const UNIQUE_ITEM_BYTES: usize = 64;
    let extra = array.items(by_col) * UNIQUE_ITEM_BYTES;
    EvalMatrix::validate_shape(array.rows, array.columns, 2, extra)?;
    Ok(())
}

/// The first and last representative of UNIQUE with one hash.
struct Chain {
    first: usize,
    last: usize,
}

impl Chain {
    const fn of(index: usize) -> Self {
        Self {
            first: index,
            last: index,
        }
    }
}

/// The first item of UNIQUE with its values, how many items have them, and
/// the next representative with the same hash.
#[derive(Clone, Copy)]
struct Representative {
    item: usize,
    count: usize,
    next: Option<usize>,
}

impl Representative {
    /// The representative of the first item with new values.
    const fn first(item: usize) -> Self {
        Self {
            item,
            count: 1,
            next: None,
        }
    }
}

/// UNIQUE's representatives and the hash chains that find them.
struct UniqueItems {
    /// Collision chains in insertion order, without an allocation per hash.
    buckets: FxHashMap<u64, Chain>,
    representatives: Vec<Representative>,
    /// Item comparisons so far, bounded by `SPILL_MAX_RECOMPUTE_CELLS`.
    comparisons: usize,
}

impl UniqueItems {
    fn with_capacity(items: usize) -> Self {
        Self {
            buckets: FxHashMap::default(),
            representatives: Vec::with_capacity(items),
            comparisons: 0,
        }
    }

    /// Counts `item` of `reader` on the representative with its values, or
    /// makes it a new one at the end of its hash chain. `#NUM!` once the
    /// comparisons pass the recompute limit.
    #[inline]
    fn meet(
        &mut self,
        reader: RowReader<'_>,
        item: usize,
        by_col: bool,
    ) -> Result<(), FormulaError> {
        let hash = item_hash(reader, item, by_col);
        let mut position = self.buckets.get(&hash).map(|chain| chain.first);
        while let Some(index) = position {
            let candidate = self.representatives[index];
            self.comparisons = self.comparisons.checked_add(1).ok_or(FormulaError::Num)?;
            if self.comparisons > SPILL_MAX_RECOMPUTE_CELLS {
                return Err(FormulaError::Num);
            }
            if items_equal(reader, candidate.item, item, by_col)? {
                self.representatives[index].count += 1;
                return Ok(());
            }
            position = candidate.next;
        }
        let next = self.representatives.len();
        if let Some(chain) = self.buckets.get_mut(&hash) {
            self.representatives[chain.last].next = Some(next);
            chain.last = next;
        } else {
            self.buckets.insert(hash, Chain::of(next));
        }
        self.representatives.push(Representative::first(item));
        Ok(())
    }
}

impl CellStore {
    /// An array expression as one matrix. `None` for a scalar expression.
    pub(super) fn eval_dynamic_array(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        self.eval_array(ast, sheet, pass, depth)
    }

    /// An array expression as rows of one base. The row steps (FILTER, SORT,
    /// UNIQUE, TAKE, DROP, CHOOSEROWS) pick rows of their argument's rows
    /// instead of copying them, and an array constant shares its values with
    /// the formula tree; any other array is one computed matrix. `None` for a
    /// scalar expression.
    pub(super) fn eval_rows(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<ValueRows, FormulaError>> {
        self.eval_array(ast, sheet, pass, depth)
    }

    /// The one array dispatch, built once per result form so that a caller
    /// that wants a matrix gets a computed one as it is, and a row step's
    /// argument keeps the rows of its base.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no array expression"
    )]
    pub(super) fn eval_array<T: ArrayResult>(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<T, FormulaError>> {
        if super::analysis::stack_low(pass) {
            return Some(Err(FormulaError::Num));
        }
        let result = match ast {
            Ast::Bin(..) | Ast::Cmp(..) | Ast::Neg(..) | Ast::Pos(..) | Ast::Percent(..)
                if ast_produces_array(ast, pass.shapes(self.name_scope(sheet))) =>
            {
                self.eval_operator_array(ast, sheet, pass, depth + 1)
            }
            Ast::Func(Func::AnchorArray, arguments, _) => {
                let range = self.spill_reference(arguments, sheet);
                return self.eval_array(&range, sheet, pass, depth);
            }
            Ast::Func(func, arguments, _) if is_runtime_reference(*func) => self
                .eval_runtime_reference_matrix(
                    *func,
                    arguments,
                    EvalAt::new(sheet, depth + 1),
                    pass,
                ),
            Ast::InvalidRef => Err(FormulaError::Ref),
            // An array argument shares its values with the call frame, so a
            // row step over it copies none.
            Ast::Parameter { depth, index, .. } => {
                let frame = pass.results.call_frame();
                if let Some(super::analysis::lambda::Slot::Array {
                    rows,
                    columns,
                    values,
                    ..
                }) = frame.and_then(|call_frame| call_frame.slot(*depth, *index))
                {
                    return Some(T::shared(*rows, *columns, values));
                }
                Ok(super::analysis::lambda::parameter_matrix(
                    frame, *depth, *index,
                )?)
            }
            Ast::UnknownFunc(call) if call.name == super::analysis::lambda::CALL => {
                let arguments = &call.args;
                if !ast_produces_array(ast, pass.shapes(self.name_scope(sheet))) {
                    return None;
                }
                super::analysis::lambda::evaluate_matrix(
                    self,
                    super::analysis::lambda::Invocation::Call,
                    arguments,
                    EvalAt::new(sheet, depth + 1),
                    pass,
                )
            }
            Ast::Func(Func::Analysis(id), ..) if !super::analysis::resident(*id) => {
                Err(FormulaError::Loading)
            }
            // An array in a value argument lifts even a function that returns
            // an array of its own (TEXTSPLIT, MUNIT, MAKEARRAY): each element
            // keeps the top-left value of its own result, as SEQUENCE does.
            Ast::Func(func @ Func::Analysis(id), arguments, _) => {
                let shapes = pass.shapes(self.name_scope(sheet));
                if super::lift::lifts(*func, arguments, shapes) {
                    self.eval_lifted_family(ast, sheet, pass, depth + 1)?
                } else {
                    let hooks = super::analysis::array_hooks(*id, arguments, shapes)?;
                    let at = EvalAt::new(sheet, depth + 1);
                    self.call_bound(*func, arguments, sheet)
                        .refuse_too_large()
                        .and_then(|()| (hooks.evaluate)(self, *id, arguments, at, pass))
                }
            }
            Ast::Range(..) | Ast::AbsRange(..) | Ast::Structured(..) => {
                self.eval_matrix_arg(ast, sheet, pass, depth + 1)
            }
            // An empty intersection is #NULL!, which the range path cannot tell.
            Ast::Func(Func::Intersect, operands, _) => {
                intersection_range(operands, self.name_scope(sheet))
                    .and_then(|_| self.eval_matrix_arg(ast, sheet, pass, depth + 1))
            }
            Ast::Array(array) => {
                let (rows, columns) = (array.rows(), array.columns());
                return Some(
                    EvalMatrix::validate_shape(rows, columns, 1, 0)
                        .and_then(|_| T::shared(rows, columns, &array.values)),
                );
            }
            Ast::LetSlot { slot, expression } => {
                return self.eval_let_slot_array((*slot, expression), sheet, pass, depth)
            }
            Ast::DefinedName(id, _) => {
                let read = self.name_scope(sheet).read(*id);
                if read.range().is_none() {
                    return read
                        .with_formula(|expression| self.eval_array(expression, sheet, pass, depth))
                        .flatten();
                }
                self.eval_matrix_arg(ast, sheet, pass, depth + 1)
            }
            Ast::Func(Func::Let, arguments, _) => {
                let ExpandedLet {
                    ast: expanded_ast,
                    slots,
                } = match expand_let_ast(arguments) {
                    Ok(expanded) => expanded,
                    Err(error) => return Some(Err(error)),
                };
                let enclosing = pass.results.let_frame_mut().open_expanded(slots);
                let rewrite = RewriteAt {
                    at: EvalAt::new(sheet, depth + 1),
                    scope: RewriteScope::Root,
                };
                let expanded =
                    self.resolve_let_runtime_refs(arguments, expanded_ast, rewrite, pass);
                let array = self.eval_array(&expanded, sheet, pass, depth + 1);
                pass.results.let_frame_mut().close_expanded(enclosing);
                return array;
            }
            Ast::Func(Func::Filter, arguments, _) => {
                return Some(
                    self.eval_filter(arguments, sheet, pass, depth + 1)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Sort, arguments, _) => {
                return Some(
                    self.eval_sort(arguments, sheet, pass, depth + 1)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Unique, arguments, _) => {
                return Some(
                    self.eval_unique(arguments, sheet, pass, depth + 1)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Take, arguments, _) => {
                return Some(
                    self.eval_cut(Cut::Take, arguments, EvalAt::new(sheet, depth + 1), pass)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Drop, arguments, _) => {
                return Some(
                    self.eval_cut(Cut::Drop, arguments, EvalAt::new(sheet, depth + 1), pass)
                        .and_then(T::rows),
                )
            }
            // Rarely used dynamic-array built-ins live in the array family;
            // see `families.json`.
            Ast::Func(
                Func::ChooseCols | Func::ChooseRows | Func::Transpose | Func::TrimRange,
                ..,
            ) if !crate::families::is_resident(crate::families::Module::Array) => {
                Err(FormulaError::Loading)
            }
            Ast::Func(Func::ChooseCols, arguments, _) => {
                return Some(
                    self.eval_choose_axis(arguments, false, EvalAt::new(sheet, depth + 1), pass)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::ChooseRows, arguments, _) => {
                return Some(
                    self.eval_choose_axis(arguments, true, EvalAt::new(sheet, depth + 1), pass)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Transpose, arguments, _) => {
                self.eval_transpose(arguments, sheet, pass, depth + 1)
            }
            Ast::Func(Func::TrimRange, arguments, _) => {
                self.eval_trim_range(arguments, sheet, pass, depth + 1)
            }
            Ast::Func(Func::Sequence, arguments, _) => self
                .eval_lifted_family(ast, sheet, pass, depth + 1)
                .unwrap_or_else(|| self.eval_sequence(arguments, sheet, pass, depth + 1)),
            // Out of line; `eval_branches_family` says why.
            Ast::Func(
                Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose,
                ..,
            ) => self.eval_branches_family(ast, sheet, pass, depth + 1)?,
            Ast::Func(Func::Index, arguments, _) if index_selects_whole_axis(arguments) => {
                self.eval_index_array(arguments, sheet, pass, depth + 1)
            }
            Ast::Func(func @ (Func::FormulaText | Func::IsFormula), arguments, _)
                if ast_produces_array(ast, pass.shapes(self.name_scope(sheet))) =>
            {
                self.formula_info_matrix(*func, arguments, EvalAt::new(sheet, depth + 1), pass)
            }
            // Out of line; `eval_lifted_family` says why.
            Ast::Func(..) => self.eval_lifted_family(ast, sheet, pass, depth + 1)?,
            _ => return None,
        };
        Some(result.and_then(T::computed))
    }

    /// An array function's source as rows. One value, from a cell or a
    /// scalar expression, is a 1 × 1 array, as Excel reads `TRANSPOSE(A1)`
    /// or `SORT(5)`.
    fn eval_rows_arg(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<ValueRows, FormulaError> {
        let Some(evaluated) = self.eval_rows(ast, sheet, pass, depth + 1) else {
            return self
                .eval_one_value(ast, sheet, pass, depth)
                .map(ValueRows::matrix);
        };

        let rows = evaluated?;
        if let (ValueRows::Matrix(matrix), Ast::Func(func, arguments, _)) = (&rows, ast) {
            // A call run once, for an argument that failed as a whole, is one value.
            if let [Value::Error(error)] = matrix.values.as_slice() {
                if super::lift::lifts(*func, arguments, pass.shapes(self.name_scope(sheet))) {
                    return Err(*error);
                }
            }
        }

        Ok(rows)
    }

    /// `ast` as a 1 × 1 array. A computed error is the array's error, and an
    /// error in a cell is its element, so `DROP(A1,1)` is `#CALC!` for any A1.
    fn eval_one_value(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        let value = self.eval_ast(ast, sheet, pass, depth + 1);
        if range_from_ast(ast, self.name_scope(sheet)).is_none() {
            if let Value::Error(error) = value {
                return Err(error);
            }
        }
        Ok(EvalMatrix::new(1, 1, vec![value]))
    }

    /// An array function's source as one matrix; one value is a 1 × 1
    /// array, as in [`Self::eval_rows_arg`].
    fn eval_array_matrix_arg(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        match self.eval_dynamic_array(ast, sheet, pass, depth + 1) {
            Some(result) => result,
            None => self.eval_one_value(ast, sheet, pass, depth),
        }
    }

    fn scalar_array_arg(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Value {
        self.eval_ast(ast, sheet, pass, depth + 1)
    }

    /// The optional logical argument `arg`, `default` when it is missing.
    fn optional_bool_array_arg(
        &self,
        argument: Option<&Ast>,
        default: bool,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<bool, FormulaError> {
        let Some(ast) = argument else {
            return Ok(default);
        };
        bool_from_value(&self.scalar_array_arg(ast, at.sheet, pass, at.depth + 1))
    }

    fn eval_filter(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<ValueRows, FormulaError> {
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let known_include = self.argument_bound(&arguments[1], sheet).known();
        self.check_known_size(&arguments[0], sheet, |array| {
            check_filter_size(array, known_include.map_or(0, Extent::cells))
        })?;

        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let include = self.eval_array_matrix_arg(&arguments[1], sheet, pass, depth + 1)?;
        let (array_rows, array_cols) = array.shape();
        check_filter_size(array.extent(), include.values.len())?;
        array.validate_copies(2)?;

        let filter_rows = include.rows == array_rows && include.columns == 1;
        let filter_cols = include.rows == 1 && include.columns == array_cols;
        if !filter_rows && !filter_cols {
            return Err(FormulaError::Value);
        }

        let mut selected = Vec::with_capacity(if filter_rows { array_rows } else { array_cols });
        for (index, value) in include.values.iter().enumerate() {
            if bool_from_value(value)? {
                selected.push(index);
            }
        }
        if selected.is_empty() {
            let Some(empty) = optional_ast(arguments, 2) else {
                return Err(CalcReason::EmptyArray.error());
            };
            return Ok(ValueRows::matrix(EvalMatrix::new(
                1,
                1,
                vec![self.scalar_array_arg(empty, sheet, pass, depth + 1)],
            )));
        }
        if filter_rows {
            return Ok(array.pick(selected.into_iter()));
        }
        // `ValueRows` picks only rows, so picked columns are copied.
        let matrix = array.into_matrix();
        let (rows, columns) = (matrix.rows, selected.len());
        let cells = rows.checked_mul(columns).ok_or(FormulaError::Num)?;
        let mut values = Vec::with_capacity(cells);
        for row in 0..matrix.rows {
            for &column in &selected {
                values.push(matrix.values[row * matrix.columns + column].clone());
            }
        }
        Ok(ValueRows::matrix(EvalMatrix::new(rows, columns, values)))
    }

    fn eval_sort(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<ValueRows, FormulaError> {
        if arguments.is_empty() || arguments.len() > 4 {
            return Err(FormulaError::Value);
        }
        // An error in the array comes before one in the option.
        let option = self.optional_bool_array_arg(
            optional_ast(arguments, 3),
            false,
            EvalAt::new(sheet, depth + 1),
            pass,
        );
        if let Ok(by_col) = option {
            self.check_known_size(&arguments[0], sheet, |array| check_sort_size(array, by_col))?;
        }

        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let by_col = option?;
        let (array_rows, array_cols) = array.shape();
        let (item_count, dimension) = if by_col {
            (array_cols, array_rows)
        } else {
            (array_rows, array_cols)
        };
        check_sort_size(array.extent(), by_col)?;
        array.validate_copies(2)?;
        let sort_index = match optional_ast(arguments, 1) {
            Some(ast) => integer_arg(&self.scalar_array_arg(ast, sheet, pass, depth + 1))?,
            None => 1,
        };
        if sort_index <= 0 || sort_index as usize > dimension {
            return Err(FormulaError::Value);
        }
        let order = match optional_ast(arguments, 2) {
            Some(ast) => option_code(&self.scalar_array_arg(ast, sheet, pass, depth + 1))?,
            None => 1,
        };
        if !matches!(order, -1 | 1) {
            return Err(FormulaError::Value);
        }

        let key = sort_index as usize - 1;
        let mut indices: Vec<usize> = (0..item_count).collect();
        // Each item's key, looked up once instead of twice per comparison.
        let reader = array.reader();
        let keys: Vec<Option<&Value>> = indices
            .iter()
            .map(|&item| {
                if by_col {
                    reader.value(key, item)
                } else {
                    reader.value(item, key)
                }
            })
            .collect();
        let mut error = None;
        indices.sort_by(|left, right| {
            if error.is_some() {
                return Ordering::Equal;
            }
            let compared = match (keys[*left], keys[*right]) {
                (Some(left_key), Some(right_key)) => compare_values(left_key, right_key),
                _ => Err(FormulaError::Ref),
            };
            match compared {
                Ok(value) if order == -1 => value.reverse(),
                Ok(value) => value,
                Err(found) => {
                    error = Some(found);
                    Ordering::Equal
                }
            }
        });
        if let Some(first_error) = error {
            return Err(first_error);
        }
        if !by_col {
            return Ok(array.pick(indices.into_iter()));
        }

        // `ValueRows` picks only rows, so reordered columns are copied.
        let matrix = array.into_matrix();
        let mut values = Vec::with_capacity(matrix.values.len());
        for row in 0..matrix.rows {
            for &column in &indices {
                values.push(matrix.values[row * matrix.columns + column].clone());
            }
        }
        Ok(ValueRows::matrix(EvalMatrix::new(
            matrix.rows,
            matrix.columns,
            values,
        )))
    }

    fn eval_unique(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<ValueRows, FormulaError> {
        if arguments.is_empty() || arguments.len() > 3 {
            return Err(FormulaError::Value);
        }
        let arguments_at = EvalAt::new(sheet, depth + 1);
        let option =
            self.optional_bool_array_arg(optional_ast(arguments, 1), false, arguments_at, pass);
        if let Ok(by_col) = option {
            self.check_known_size(&arguments[0], sheet, |array| {
                check_unique_size(array, by_col)
            })?;
        }

        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let by_col = option?;
        let item_count = array.extent().items(by_col);
        check_unique_size(array.extent(), by_col)?;
        array.validate_copies(2)?;
        let exactly_once =
            self.optional_bool_array_arg(optional_ast(arguments, 2), false, arguments_at, pass)?;
        let reader = array.reader();

        let mut unique = UniqueItems::with_capacity(item_count);
        for item in 0..item_count {
            unique.meet(reader, item, by_col)?;
        }

        let retained: Vec<usize> = unique
            .representatives
            .into_iter()
            .filter_map(|kept| (!exactly_once || kept.count == 1).then_some(kept.item))
            .collect();
        if retained.is_empty() {
            return Err(CalcReason::EmptyArray.error());
        }
        if !by_col {
            return Ok(array.pick(retained.into_iter()));
        }

        // `ValueRows` picks only rows, so kept columns are copied.
        let matrix = array.into_matrix();
        let (rows, columns) = (matrix.rows, retained.len());
        let cells = rows.checked_mul(columns).ok_or(FormulaError::Num)?;
        let mut values = Vec::with_capacity(cells);
        for row in 0..matrix.rows {
            for &column in &retained {
                values.push(matrix.values[row * matrix.columns + column].clone());
            }
        }
        Ok(ValueRows::matrix(EvalMatrix::new(rows, columns, values)))
    }
    #[inline(never)]
    fn eval_transpose(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        super::branches::check_stack(pass)?;
        if arguments.len() != 1 {
            return Err(FormulaError::Value);
        }
        let source = self.eval_array_matrix_arg(&arguments[0], sheet, pass, depth + 1)?;
        EvalMatrix::validate_shape(source.columns, source.rows, 2, 0)?;
        source.validate_copies(2)?;
        let mut values = Vec::new();
        values.try_reserve_exact(source.values.len())?;
        for row in 0..source.columns {
            for column in 0..source.rows {
                values.push(source.values[column * source.columns + row].clone());
            }
        }
        Ok(EvalMatrix::new(source.columns, source.rows, values))
    }

    /// `TRIMRANGE(range, [trim_rows], [trim_cols])`: the range without its
    /// leading and trailing blank rows and columns. Each trim argument is 0
    /// (none), 1 (leading), 2 (trailing) or 3 (both, the default). A range
    /// with no value left is `#REF!`, as in Excel.
    #[inline(never)]
    fn eval_trim_range(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        super::branches::check_stack(pass)?;
        if !(1..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        let source = self.eval_array_matrix_arg(&arguments[0], sheet, pass, depth + 1)?;
        let trim_rows = self.trim_mode(optional_ast(arguments, 1), sheet, pass, depth)?;
        let trim_cols = self.trim_mode(optional_ast(arguments, 2), sheet, pass, depth)?;
        let filled = |row: usize, column: usize| {
            !matches!(source.get(row, column), Some(Value::Blank) | None)
        };
        let filled_rows: Vec<usize> = (0..source.rows)
            .filter(|&row| (0..source.columns).any(|column| filled(row, column)))
            .collect();
        let filled_cols: Vec<usize> = (0..source.columns)
            .filter(|&column| (0..source.rows).any(|row| filled(row, column)))
            .collect();
        let (Some(&first_row), Some(&last_row)) = (filled_rows.first(), filled_rows.last()) else {
            return Err(FormulaError::Ref);
        };
        let (Some(&first_col), Some(&last_col)) = (filled_cols.first(), filled_cols.last()) else {
            return Err(FormulaError::Ref);
        };
        let rows = trimmed_span(source.rows, first_row, last_row, trim_rows);
        let columns = trimmed_span(source.columns, first_col, last_col, trim_cols);
        let mut values = Vec::new();

        values.try_reserve_exact((rows.end - rows.start) * (columns.end - columns.start))?;

        for row in rows.clone() {
            for column in columns.clone() {
                values.push(source.get(row, column).cloned().unwrap_or(Value::Blank));
            }
        }

        Ok(EvalMatrix::new(
            rows.end - rows.start,
            columns.end - columns.start,
            values,
        ))
    }

    /// A TRIMRANGE trim argument, truncated to a whole number. `#VALUE!` outside 0 to 3.
    fn trim_mode(
        &self,
        mode_arg: Option<&Ast>,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<u8, FormulaError> {
        let Some(argument) = mode_arg else {
            return Ok(TRIM_BOTH);
        };
        let mode = number_from_value(&self.eval_ast(argument, sheet, pass, depth + 1))?.trunc();

        if !(0.0..=f64::from(TRIM_BOTH)).contains(&mode) {
            return Err(FormulaError::Value);
        }

        Ok(mode as u8)
    }

    pub(super) fn eval_sequence(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        if arguments.is_empty() || arguments.len() > 4 {
            return Err(FormulaError::Value);
        }
        let scalar = |index: usize, default: Value, pass: &mut EvalPass<'_>| {
            optional_ast(arguments, index).map_or(default, |ast| {
                self.scalar_array_arg(ast, sheet, pass, depth + 1)
            })
        };
        // A size rounds down, so Excel refuses -0.5 like -1.
        let size = |index: usize, pass: &mut EvalPass<'_>| {
            let number = number_from_value(&scalar(index, Value::Number(1.0), pass))?;
            integer_arg(&Value::Number(number.floor())).map(i64::from)
        };

        let requested_rows = size(0, pass)?;
        let requested_cols = size(1, pass)?;
        let Extent { rows, columns } = Extent::requested(requested_rows, requested_cols)?;
        let start = number_from_value(&scalar(2, Value::Number(1.0), pass))?;
        let step = number_from_value(&scalar(3, Value::Number(1.0), pass))?;
        if rows == 0 || columns == 0 {
            return Err(CalcReason::EmptyArray.error());
        }

        let cells = EvalMatrix::validate_shape(rows, columns, 1, 0)?;
        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        for index in 0..cells {
            let value = start + step * index as f64;
            if !value.is_finite() {
                return Err(FormulaError::Num);
            }
            values.push(Value::Number(value));
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }

    fn eval_cut(
        &self,
        cut: Cut,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<ValueRows, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let source = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        // Excel takes a count of any size, `integer_arg` only an `i32`.
        let mut count = |index: usize| {
            let Some(ast) = optional_ast(arguments, index) else {
                return Ok(None);
            };

            let number = number_from_value(&self.scalar_array_arg(ast, sheet, pass, depth + 1))?;
            let clamped = number.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
            integer_arg(&Value::Number(clamped)).map(|requested| Some(i64::from(requested)))
        };
        let row_count = count(1)?;
        let column_count = count(2)?;
        let (source_rows, source_cols) = source.shape();
        let rows = cut.kept(source_rows, row_count)?;
        let columns = cut.kept(source_cols, column_count)?;
        let cells = EvalMatrix::validate_shape(rows.len(), columns.len(), 2, 0)?;
        source.validate_copies(2)?;
        if columns.len() == source_cols {
            return Ok(source.span(rows.start, rows.len()));
        }

        // `ValueRows` spans only whole rows, so a column cut is copied.
        let matrix = source.into_matrix();
        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        for row in rows.clone() {
            let start = row * matrix.columns;
            values.extend_from_slice(&matrix.values[start + columns.start..start + columns.end]);
        }
        Ok(ValueRows::matrix(EvalMatrix::new(
            rows.len(),
            columns.len(),
            values,
        )))
    }

    #[inline(never)]
    fn eval_choose_axis(
        &self,
        arguments: &[Ast],
        rows_axis: bool,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<ValueRows, FormulaError> {
        super::branches::check_stack(pass)?;
        let EvalAt { sheet, depth } = at;
        if arguments.len() < 2 {
            return Err(FormulaError::Value);
        }
        let selector_count = arguments.len() - 1;
        let index_bytes = selector_count
            .checked_mul(size_of::<i32>())
            .ok_or(FormulaError::Num)?;
        let selector_shape = if rows_axis {
            (selector_count, 1)
        } else {
            (1, selector_count)
        };
        EvalMatrix::validate_shape(selector_shape.0, selector_shape.1, 0, index_bytes)?;
        let mut indices = Vec::new();
        indices.try_reserve_exact(selector_count)?;
        for ast in &arguments[1..] {
            let index = integer_arg(&self.scalar_array_arg(ast, sheet, pass, depth + 1))?;
            if index == 0 {
                return Err(FormulaError::Value);
            }
            indices.push(index);
        }
        let output_size = |source: Extent| {
            if rows_axis {
                (selector_count, source.columns)
            } else {
                (source.rows, selector_count)
            }
        };
        let check_output = |source: Extent| {
            let (rows, columns) = output_size(source);
            EvalMatrix::validate_shape(rows, columns, 2, index_bytes)
        };
        self.check_known_size(&arguments[0], sheet, check_output)?;

        let source = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let dimension = source.extent().items(!rows_axis);
        let (output_rows, output_cols) = output_size(source.extent());
        let cells = check_output(source.extent())?;
        source.validate_copies(2)?;
        for index in &mut indices {
            let normalized = if *index > 0 {
                *index as usize - 1
            } else if *index < 0 {
                dimension
                    .checked_sub(index.unsigned_abs() as usize)
                    .ok_or(FormulaError::Value)?
            } else {
                return Err(FormulaError::Value);
            };
            if normalized >= dimension {
                return Err(FormulaError::Value);
            }
            *index = i32::try_from(normalized)?;
        }
        if rows_axis {
            return Ok(source.pick(indices.into_iter().map(|row| row as usize)));
        }

        // `ValueRows` picks only rows, so chosen columns are copied.
        let matrix = source.into_matrix();
        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        for row in 0..matrix.rows {
            for &column in &indices {
                values.push(matrix.values[row * matrix.columns + column as usize].clone());
            }
        }
        Ok(ValueRows::matrix(EvalMatrix::new(
            output_rows,
            output_cols,
            values,
        )))
    }
}

/// The form an array dispatch returns, each checked against the array byte
/// budget: a matrix for callers that read every value, a spill included, or
/// rows of one base for a row step's argument.
pub(super) trait ArrayResult: Sized {
    fn computed(matrix: EvalMatrix) -> Result<Self, FormulaError>;
    /// The rows a row step kept.
    fn rows(rows: ValueRows) -> Result<Self, FormulaError>;
    /// `values` of an array constant or a LAMBDA array argument, `columns` per row.
    fn shared(rows: usize, columns: usize, values: &Rc<[Value]>) -> Result<Self, FormulaError>;
}

impl ArrayResult for EvalMatrix {
    fn computed(matrix: Self) -> Result<Self, FormulaError> {
        matrix.validate_copies(1)?;
        Ok(matrix)
    }

    fn rows(rows: ValueRows) -> Result<Self, FormulaError> {
        Self::computed(rows.into_matrix())
    }

    fn shared(rows: usize, columns: usize, values: &Rc<[Value]>) -> Result<Self, FormulaError> {
        Self::computed(Self::new(rows, columns, values.to_vec()))
    }
}

impl ArrayResult for ValueRows {
    fn computed(matrix: EvalMatrix) -> Result<Self, FormulaError> {
        matrix.validate_copies(1)?;
        Ok(Self::matrix(matrix))
    }

    fn rows(rows: Self) -> Result<Self, FormulaError> {
        rows.validate_copies(1)?;
        Ok(rows)
    }

    /// Shared with the formula tree or the call frame, so nothing is copied or counted.
    fn shared(rows: usize, columns: usize, values: &Rc<[Value]>) -> Result<Self, FormulaError> {
        Ok(Self::shared(rows, columns, Rc::clone(values)))
    }
}

pub(super) fn dynamic_recompute_within_limit(total: usize, next: usize) -> Option<usize> {
    total
        .checked_add(next)
        .filter(|sum| *sum <= SPILL_MAX_RECOMPUTE_CELLS)
}

/// TRIMRANGE trim mode bits; [`CellStore::eval_trim_range`] gives the modes.
const TRIM_LEADING: u8 = 1;
const TRIM_TRAILING: u8 = 2;
const TRIM_BOTH: u8 = TRIM_LEADING | TRIM_TRAILING;

/// The rows or columns that TRIMRANGE keeps, as a range of indexes.
const fn trimmed_span(
    length: usize,
    first_filled: usize,
    last_filled: usize,
    mode: u8,
) -> Range<usize> {
    let start = if mode & TRIM_LEADING != 0 {
        first_filled
    } else {
        0
    };
    let end = if mode & TRIM_TRAILING != 0 {
        last_filled + 1
    } else {
        length
    };

    start..end
}

#[cfg(test)]
mod tests {
    use crate::eval::{matrix_resource_stats, reset_matrix_resource_stats};
    use crate::store::CellStore;
    use crate::types::KIND_EMPTY;

    fn number(store: &CellStore, sheet: u32, row: usize, column: usize) -> f64 {
        store.get_cell(sheet, row, column).num()
    }

    fn text(store: &CellStore, sheet: u32, row: usize, column: usize) -> Option<String> {
        store.get_cell(sheet, row, column).string()
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    /// UNIQUE groups items by hash, then compares the items in a group. Two
    /// values it calls equal must hash alike, or whether they merge depends
    /// on a hash collision.
    #[test]
    fn unique_equality_agrees_with_its_hash() {
        use super::items::{hash_item_value, item_values_equal};
        use crate::types::Value;
        use std::collections::hash_map::DefaultHasher;
        use std::hash::Hasher;

        let hash = |value: &Value| {
            let mut hasher = DefaultHasher::new();
            hash_item_value(Some(value), &mut hasher);
            hasher.finish()
        };
        let values = [
            Value::Blank,
            Value::Number(0.0),
            Value::Number(-0.0),
            Value::text(""),
            Value::Bool(false),
            Value::text("a"),
            Value::text("A"),
        ];
        let pairs = values
            .iter()
            .flat_map(|left| values.iter().map(move |right| (left, right)));
        for (left, right) in pairs.filter(|&(left, right)| item_values_equal(left, right).unwrap())
        {
            assert_eq!(hash(left), hash(right), "{left:?} and {right:?}");
        }
    }

    #[test]
    fn sequence_spills_retry_collisions_resize_dependencies_and_restore_history() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(10, 8);
        store.set_number(sheet, 0, 0, 2.0, 0);
        store.set_number(sheet, 0, 1, 3.0, 0);
        store.set_number(sheet, 1, 4, 99.0, 0);
        store.set_formula(sheet, 0, 3, "=SEQUENCE(A1,B1,10,2)", 0);
        store.set_formula(sheet, 0, 7, "=F2+1", 0);
        store.recompute(sheet);

        assert_eq!(text(&store, sheet, 0, 3).as_deref(), Some("#SPILL!"));
        assert_eq!(store.spill_anchor_row(sheet, 1, 5), u32::MAX);
        assert_close(number(&store, sheet, 0, 7), 1.0);

        store.clear_cell(sheet, 1, 4, 0);
        store.recompute(sheet);
        assert_close(number(&store, sheet, 0, 5), 14.0);
        assert_close(number(&store, sheet, 1, 5), 20.0);
        assert_close(number(&store, sheet, 0, 7), 21.0);
        assert_eq!(store.spill_anchor_row(sheet, 1, 5), 0);
        assert_eq!(store.spill_anchor_col(sheet, 1, 5), 3);

        store.set_number(sheet, 0, 0, 1.0, 0);
        store.recompute(sheet);
        for column in 3..=5 {
            assert_eq!(store.get_cell(sheet, 1, column).kind(), KIND_EMPTY);
            assert_eq!(store.spill_anchor_row(sheet, 1, column), u32::MAX);
        }
        assert_close(number(&store, sheet, 0, 7), 1.0);

        let snapshot = store
            .capture_range(sheet, 0, 3, 1, 1)
            .expect("array anchor history");
        store.set_formula(sheet, 0, 3, "=SEQUENCE(2,2,50,5)", 0);
        store.recompute(sheet);
        assert_close(number(&store, sheet, 1, 4), 65.0);
        assert_eq!(store.get_cell(sheet, 0, 5).kind(), KIND_EMPTY);

        assert!(store.restore_range(sheet, 0, 3, &snapshot));
        store.set_number(sheet, 0, 0, 2.0, 0);
        store.recompute(sheet);
        assert_eq!(
            store.formula_source(sheet, 0, 3).as_deref(),
            Some("=SEQUENCE(A1,B1,10,2)")
        );
        assert_close(number(&store, sheet, 1, 5), 20.0);
        assert_close(number(&store, sheet, 0, 7), 21.0);
    }

    #[test]
    fn a_refused_array_is_never_built() {
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(2, 1_048_576, 256, 1_000_000, 1_000_000);
        store.set_formula(sheet, 0, 0, "=SEQUENCE(1048577)", 0);
        store.set_formula(sheet, 0, 1, "=SEQUENCE(1048576,2)", 0);
        reset_matrix_resource_stats();
        store.recompute(sheet);
        assert_eq!(text(&store, sheet, 0, 0).as_deref(), Some("#VALUE!"));
        assert_eq!(text(&store, sheet, 0, 1).as_deref(), Some("#NUM!"));
        assert_eq!(matrix_resource_stats(), [0, 0, 0]);

        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(4, 500_000, 256, 1_000_000, 1_000_000);
        store.set_formula(sheet, 0, 1, "=CHOOSECOLS(SEQUENCE(500000,1),1,1,1)", 0);
        reset_matrix_resource_stats();
        store.recompute(sheet);
        assert_eq!(text(&store, sheet, 0, 1).as_deref(), Some("#NUM!"));
        assert_eq!(matrix_resource_stats(), [0, 0, 0]);
    }

    #[test]
    fn a_known_size_past_a_limit_is_refused_before_the_source_is_built() {
        let formulas = [
            "=HSTACK(SEQUENCE(600000),SEQUENCE(600000))",
            "=SUM(SEQUENCE(600000)+SEQUENCE(1,3))",
            "=ROUND(SEQUENCE(600000),SEQUENCE(1,3))",
            "=SORT(SEQUENCE(1048576))",
            "=UNIQUE(SEQUENCE(1048576))",
            "=SORTBY(SEQUENCE(1048576),SEQUENCE(1048576))",
            "=MODE.MULT(SEQUENCE(1048576),SEQUENCE(1048576))",
            "=MMULT(SEQUENCE(600000),SEQUENCE(1,3))",
            "=MAP(SEQUENCE(1048576),SEQUENCE(1048576),LAMBDA(a,b,a))",
            "=LINEST(SEQUENCE(300000))",
        ];
        for formula in formulas {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(4, 4);
            store.set_formula(sheet, 0, 0, formula, 0);
            reset_matrix_resource_stats();
            store.recompute(sheet);

            assert_eq!(
                text(&store, sheet, 0, 0).as_deref(),
                Some("#NUM!"),
                "{formula}"
            );
            assert_eq!(matrix_resource_stats(), [0, 0, 0], "{formula}");
        }
    }

    #[test]
    fn arrays_refused_after_their_source_is_built_spend_the_spill_budget() {
        const REFUSED: usize = 20;
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, REFUSED);
        store.set_number(sheet, 0, 0, 600_000.0, 0);
        for row in 0..REFUSED {
            let formula = "=HSTACK(SEQUENCE($A$1),SEQUENCE($A$1))";
            store.set_formula(sheet, row, 1, formula, 0);
        }
        reset_matrix_resource_stats();
        store.recompute(sheet);

        for row in 0..REFUSED {
            assert_eq!(text(&store, sheet, row, 1).as_deref(), Some("#NUM!"));
        }
        let sources_built = matrix_resource_stats()[2];
        assert!(sources_built <= 4, "{sources_built} sources were built");
    }

    /// Row steps pick rows of the matrix their range was read into: the
    /// chain below reads its two ranges into matrices and copies its picked
    /// rows once, into the matrix that spills. An array constant is read
    /// where the formula keeps it, so its sorted rows are the only copy.
    #[test]
    fn chained_row_steps_copy_their_result_once() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 20);
        for row in 0..20 {
            store.set_number(sheet, row, 0, (20 - row) as f64, 0);
            store.set_bool(sheet, row, 1, row % 2 == 0, 0);
        }
        store.set_formula(
            sheet,
            0,
            2,
            "=CHOOSEROWS(DROP(TAKE(UNIQUE(SORT(FILTER(A1:A20,B1:B20))),6),1),2,1)",
            0,
        );
        reset_matrix_resource_stats();
        store.recompute(sheet);
        assert_eq!(number(&store, sheet, 0, 2), 6.0);
        assert_eq!(number(&store, sheet, 1, 2), 4.0);
        assert_eq!(
            matrix_resource_stats()[2],
            3,
            "the two ranges and the spilled rows are the only matrices"
        );

        store.set_formula(sheet, 0, 3, "=SORT({3;1;2},1,-1)", 0);
        reset_matrix_resource_stats();
        store.recompute(sheet);
        assert_eq!(number(&store, sheet, 2, 3), 1.0);
        assert_eq!(
            matrix_resource_stats()[2],
            1,
            "only the spilled rows are copied"
        );
    }

    #[test]
    fn sort_and_unique_read_the_rows_a_shrinking_array_returns() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 6);
        for (row, label) in ["b", "a", "b", "c", "a", "d"].into_iter().enumerate() {
            store.set_string(sheet, row, 0, label, 0);
            store.set_number(sheet, row, 1, row as f64, 0);
        }

        // UNIQUE and FILTER return fewer rows than their range.
        for (formula, expected) in [
            ("=SORT(UNIQUE(A1:A6))", vec!["a", "b", "c", "d"]),
            ("=SORT(FILTER(A1:A6,B1:B6<3),1,-1)", vec!["b", "b", "a"]),
            ("=UNIQUE(FILTER(A1:A6,B1:B6<3))", vec!["b", "a"]),
        ] {
            store.set_formula(sheet, 0, 2, formula, 0);
            store.recompute(sheet);
            let sorted: Vec<Option<String>> = (0..expected.len())
                .map(|row| text(&store, sheet, row, 2))
                .collect();
            let wanted: Vec<Option<String>> = expected
                .iter()
                .map(|label| Some((*label).to_owned()))
                .collect();
            assert_eq!(sorted, wanted, "{formula}");
            assert_eq!(store.get_cell(sheet, expected.len(), 2).kind(), KIND_EMPTY);
        }
    }
}
