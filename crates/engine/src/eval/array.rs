//! Bounded dynamic-array evaluation: the dispatch for every array
//! expression, the array functions (FILTER, SORT, UNIQUE, TAKE, DROP,
//! CHOOSECOLS, CHOOSEROWS, TRANSPOSE, SEQUENCE and TRIMRANGE), spill
//! references (`A1#`), and the shape and spill-budget checks made before
//! evaluation.

use std::cmp::Ordering;
use std::ops::Range;

use rustc_hash::FxHashMap;
use std::rc::Rc;

use crate::calc::{Ast, Func};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
#[cfg(feature = "analysis")]
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value};

use super::calc_reason::CalcReason;
use super::index::index_selects_whole_axis;
use super::lookup::{integer_arg, option_code};
use super::matrix::{
    intersection_range, optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_RECOMPUTE_CELLS,
    UNKNOWN_SIZE_PRECHARGE,
};
use super::range_view::{RowReader, ValueRows};
use super::reference::{is_runtime_reference, RewriteAt, RewriteScope};
use super::shape::{ArrayShape, Extent};
use super::value::{bool_from_value, compare_values, number_from_value};
use super::{expand_let_ast, EvalAt, EvalPass, ExpandedLet};

mod items;
mod produces;
mod spill_reference;

use items::{item_hash, items_equal};
pub(crate) use produces::ast_produces_array;
pub(crate) use produces::call_shape;
use produces::first_area;
pub(crate) use produces::node_shape;
pub(crate) use produces::produces_array_with;
pub(super) use produces::static_integer;
pub(crate) use produces::Shapes;

fn sequence_shape(arguments: &[Ast]) -> FormulaResult<ArrayShape> {
    if arguments.is_empty() || arguments.len() > 4 {
        return Err(FormulaError::Value);
    }
    let requested_rows = static_integer(optional_ast(arguments, 0)).ok_or(FormulaError::Value)?;
    let requested_cols = static_integer(optional_ast(arguments, 1)).unwrap_or(1);
    let Extent { rows, columns } = Extent::requested(requested_rows, requested_cols)?;
    ArrayShape::of(rows, columns)
}

fn transformed_axis_bound(size: usize, requested: i64, drop: bool) -> Result<usize, FormulaError> {
    if requested == 0 {
        return Err(CalcReason::EmptyArray.error());
    }
    let magnitude = usize::try_from(requested.unsigned_abs()).unwrap_or(usize::MAX);
    let selected = magnitude.min(size);
    let output = if drop {
        size.saturating_sub(selected)
    } else {
        selected
    };
    if output == 0 {
        Err(CalcReason::EmptyArray.error())
    } else {
        Ok(output)
    }
}

/// The first kept index on an axis of `size` for TAKE (`drop` false) or DROP
/// with `requested` items: a positive count counts from the start, a negative
/// one from the end.
fn transformed_axis_start(size: usize, requested: i64, drop: bool) -> usize {
    let selected = usize::try_from(requested.unsigned_abs())
        .unwrap_or(usize::MAX)
        .min(size);
    match (drop, requested > 0) {
        (true, true) => selected,
        (false, false) => size - selected,
        (true, false) | (false, true) => 0,
    }
}

/// One value as a 1 × 1 array; an error value is the array's error.
fn one_value_matrix(value: Value) -> Result<EvalMatrix, FormulaError> {
    match value {
        Value::Error(error) => Err(error),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
            Ok(EvalMatrix::new(1, 1, vec![value]))
        }
    }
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

/// A shape error of an operator: `#VALUE!` comes from a runtime reference
/// or a size read from a cell, whose shape is known only after evaluation,
/// which charges it.
fn charge_after_evaluation(error: FormulaError) -> Result<usize, FormulaError> {
    if error == FormulaError::Value {
        Ok(UNKNOWN_SIZE_PRECHARGE)
    } else {
        Err(error)
    }
}

impl CellStore {
    pub(super) fn dynamic_array_bound(
        &self,
        ast: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<usize, FormulaError>> {
        match ast {
            // The shape is known only after evaluation; see `UNKNOWN_SIZE_PRECHARGE`.
            Ast::Func(func, ..) if is_runtime_reference(*func) => Some(Ok(UNKNOWN_SIZE_PRECHARGE)),
            Ast::Bin(..) | Ast::Cmp(..) | Ast::Neg(..) | Ast::Pos(..) | Ast::Percent(..)
                if ast_produces_array(ast, pass.shapes(self.name_scope(formula_sheet))) =>
            {
                Some(
                    self.matrix_shape(ast, formula_sheet, pass)
                        .map(|shape| shape.cells)
                        .or_else(charge_after_evaluation),
                )
            }
            Ast::Func(Func::AnchorArray, arguments, _) => {
                let range = self.spill_reference(arguments, formula_sheet);
                Some(
                    self.matrix_shape(&range, formula_sheet, pass)
                        .map(|shape| shape.cells),
                )
            }
            #[cfg(feature = "analysis")]
            Ast::Parameter { depth, index, .. } => {
                let frame = pass.results.call_frame();
                let Extent { rows, columns } =
                    super::analysis::lambda::parameter_shape(frame, *depth, *index)?;
                Some(EvalMatrix::validate_shape(rows, columns, 1, 0))
            }
            #[cfg(feature = "analysis")]
            Ast::UnknownFunc(call) if call.name == super::analysis::lambda::CALL => {
                let arguments = &call.args;
                ast_produces_array(ast, pass.shapes(self.name_scope(formula_sheet))).then(|| {
                    runtime_reference_bound(
                        ast,
                        super::analysis::lambda::bound(
                            self,
                            super::analysis::lambda::Invocation::Call,
                            arguments,
                            formula_sheet,
                            pass,
                        ),
                        self.name_scope(formula_sheet),
                    )
                })
            }
            #[cfg(feature = "analysis")]
            Ast::Func(Func::Analysis(id), ..) if !super::analysis::resident(*id) => {
                Some(Err(FormulaError::Loading))
            }
            #[cfg(feature = "analysis")]
            Ast::Func(func @ Func::Analysis(id), arguments, _) => {
                let names = self.name_scope(formula_sheet);
                if super::lift::lifts(*func, arguments, pass.shapes(names)) {
                    return Some(self.lifted_bound(ast, formula_sheet, pass));
                }
                let hooks = super::analysis::array_hooks(*id, arguments, pass.shapes(names))?;
                Some(runtime_reference_bound(
                    ast,
                    (hooks.bound)(self, *id, arguments, formula_sheet, pass),
                    names,
                ))
            }
            Ast::Range(..)
            | Ast::AbsRange(..)
            | Ast::Structured(..)
            | Ast::Func(Func::Intersect, ..)
            | Ast::Array(_) => Some(
                self.matrix_shape(ast, formula_sheet, pass)
                    .map(|shape| shape.cells),
            ),
            Ast::LetSlot { expression, .. } => {
                self.dynamic_array_bound(expression, formula_sheet, pass)
            }
            Ast::DefinedName(id, _) => {
                let read = self.name_scope(formula_sheet).read(*id);
                if read.range().is_some() {
                    return Some(
                        self.matrix_shape(ast, formula_sheet, pass)
                            .map(|shape| shape.cells),
                    );
                }
                read.with_formula(|expression| {
                    self.dynamic_array_bound(expression, formula_sheet, pass)
                })
                .flatten()
            }
            // The selection is at most the whole area; an area that has no
            // shape before evaluation is charged after it.
            Ast::Func(Func::Index, arguments, _) if index_selects_whole_axis(arguments) => {
                Some(Ok(self
                    .matrix_shape(&arguments[0], formula_sheet, pass)
                    .map_or(UNKNOWN_SIZE_PRECHARGE, |shape| shape.cells)))
            }
            Ast::Func(Func::Let, arguments, _) => match expand_let_ast(arguments) {
                Ok(expanded) => self.dynamic_array_bound(&expanded.ast, formula_sheet, pass),
                Err(_) => None,
            },
            Ast::Func(Func::FormulaText | Func::IsFormula, ..)
                if ast_produces_array(ast, pass.shapes(self.name_scope(formula_sheet))) =>
            {
                Some(
                    self.matrix_shape(ast, formula_sheet, pass)
                        .map(|shape| shape.cells)
                        .or_else(charge_after_evaluation),
                )
            }
            Ast::Func(Func::Filter | Func::Sort | Func::Unique | Func::TrimRange, arguments, _) => {
                let Some(source) = arguments.first() else {
                    return Some(Err(FormulaError::Value));
                };
                Some(
                    self.source_shape(source, formula_sheet, pass)
                        .map(|shape| shape.cells),
                )
            }
            Ast::Func(Func::Transpose | Func::Take | Func::Drop, arguments, _) => {
                let Some(source) = arguments.first() else {
                    return Some(Err(FormulaError::Value));
                };
                Some(match self.matrix_shape(ast, formula_sheet, pass) {
                    Ok(shape) => Ok(shape.cells),
                    Err(shape_error) if self.matrix_shape(source, formula_sheet, pass).is_ok() => {
                        Err(shape_error)
                    }
                    Err(shape_error) => self
                        .dynamic_array_bound(source, formula_sheet, pass)
                        .unwrap_or(Err(shape_error)),
                })
            }
            Ast::Func(Func::ChooseCols | Func::ChooseRows, arguments, _) => {
                let Some(source) = arguments.first() else {
                    return Some(Err(FormulaError::Value));
                };
                Some(match self.matrix_shape(ast, formula_sheet, pass) {
                    Ok(shape) => Ok(shape.cells),
                    Err(shape_error) if self.matrix_shape(source, formula_sheet, pass).is_ok() => {
                        Err(shape_error)
                    }
                    Err(shape_error) => match self.dynamic_array_bound(source, formula_sheet, pass)
                    {
                        Some(Ok(_)) => Ok(UNKNOWN_SIZE_PRECHARGE),
                        Some(Err(error)) => Err(error),
                        None => Err(shape_error),
                    },
                })
            }
            Ast::Func(Func::Sequence, arguments, _) => {
                Some(if arguments.is_empty() || arguments.len() > 4 {
                    Err(FormulaError::Value)
                } else if static_integer(optional_ast(arguments, 0)).is_none()
                    || (optional_ast(arguments, 1).is_some()
                        && static_integer(optional_ast(arguments, 1)).is_none())
                {
                    Ok(UNKNOWN_SIZE_PRECHARGE)
                } else {
                    sequence_shape(arguments).map(|shape| shape.cells)
                })
            }
            Ast::Func(Func::Choose, arguments, _) => {
                if arguments.len() < 2 {
                    return Some(Err(FormulaError::Value));
                }
                let Some(index) = static_integer(arguments.first()) else {
                    return Some(Ok(self.branches_bound(arguments, formula_sheet, pass)));
                };
                if index <= 0 || index as usize >= arguments.len() {
                    return Some(Err(FormulaError::Value));
                }
                self.dynamic_array_bound(&arguments[index as usize], formula_sheet, pass)
            }
            Ast::Func(
                Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch,
                arguments,
                _,
            ) if ast_produces_array(ast, pass.shapes(self.name_scope(formula_sheet))) => {
                Some(Ok(self.branches_bound(arguments, formula_sheet, pass)))
            }
            Ast::Func(func, arguments, _)
                if super::lift::lifts(
                    *func,
                    arguments,
                    pass.shapes(self.name_scope(formula_sheet)),
                ) =>
            {
                Some(self.lifted_bound(ast, formula_sheet, pass))
            }
            _ => None,
        }
    }

    /// The spill budget of a lifted call: its cells, or the unknown-size
    /// charge when an argument's shape is known only after evaluation, as
    /// for an operator.
    fn lifted_bound(
        &self,
        ast: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> Result<usize, FormulaError> {
        match self.matrix_shape(ast, formula_sheet, pass) {
            Ok(shape) => Ok(shape.cells),
            Err(FormulaError::Value) => Ok(UNKNOWN_SIZE_PRECHARGE),
            Err(error) => Err(error),
        }
    }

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
    pub(super) fn eval_array<T: ArrayResult>(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<T, FormulaError>> {
        #[cfg(feature = "analysis")]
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
            #[cfg(feature = "analysis")]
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
            #[cfg(feature = "analysis")]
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
            #[cfg(feature = "analysis")]
            Ast::Func(Func::Analysis(id), ..) if !super::analysis::resident(*id) => {
                Err(FormulaError::Loading)
            }
            #[cfg(feature = "analysis")]
            // An array in a value argument lifts even a function that returns
            // an array of its own (TEXTSPLIT, MUNIT, MAKEARRAY): each element
            // keeps the top-left value of its own result, as SEQUENCE does.
            Ast::Func(func @ Func::Analysis(id), arguments, _) => {
                let shapes = pass.shapes(self.name_scope(sheet));
                if super::lift::lifts(*func, arguments, shapes) {
                    self.eval_lifted_family(ast, sheet, pass, depth + 1)?
                } else {
                    let hooks = super::analysis::array_hooks(*id, arguments, shapes)?;
                    (hooks.evaluate)(self, *id, arguments, EvalAt::new(sheet, depth + 1), pass)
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
                let crate::calc::ArrayLiteral { values, .. } = &**array;
                return Some(
                    self.matrix_shape(ast, sheet, pass)
                        .and_then(|shape| T::shared(shape.rows, shape.columns, values)),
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
                    self.eval_take_drop(arguments, false, EvalAt::new(sheet, depth + 1), pass)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Drop, arguments, _) => {
                return Some(
                    self.eval_take_drop(arguments, true, EvalAt::new(sheet, depth + 1), pass)
                        .and_then(T::rows),
                )
            }
            // Rarely used dynamic-array built-ins live in the array family;
            // see `families.json`.
            #[cfg(feature = "analysis")]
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
            // An array argument lifts SEQUENCE like any function that takes
            // values; see `lift::value_args`.
            Ast::Func(Func::Sequence, arguments, _)
                if !super::lift::lifts(
                    Func::Sequence,
                    arguments,
                    pass.shapes(self.name_scope(sheet)),
                ) =>
            {
                self.eval_sequence(arguments, sheet, pass, depth + 1)
            }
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
        match self.eval_rows(ast, sheet, pass, depth + 1) {
            Some(rows) => rows,
            None => {
                one_value_matrix(self.eval_ast(ast, sheet, pass, depth + 1)).map(ValueRows::matrix)
            }
        }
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
            None => one_value_matrix(self.eval_ast(ast, sheet, pass, depth + 1)),
        }
    }

    /// The shape of an array function's source before it is evaluated: one
    /// value is 1 × 1, as in [`Self::eval_rows_arg`].
    fn source_shape(
        &self,
        ast: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ArrayShape> {
        match self.matrix_shape(ast, formula_sheet, pass) {
            Err(FormulaError::Value)
                if !ast_produces_array(ast, pass.shapes(self.name_scope(formula_sheet))) =>
            {
                Ok(ArrayShape::CELL)
            }
            shape => shape,
        }
    }

    /// The shape of an array expression before it is evaluated. `pass` is the
    /// pass that asks: a LET name reads its binding from the pass's LET frame,
    /// and the full engine's shape hooks share its compiled regex programs.
    pub(super) fn matrix_shape(
        &self,
        ast: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ArrayShape> {
        match ast {
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
                let names = self.name_scope(formula_sheet);
                let left_shape = if ast_produces_array(left, pass.shapes(names)) {
                    self.matrix_shape(left, formula_sheet, pass)?
                } else {
                    ArrayShape::CELL
                };
                let right_shape = if ast_produces_array(right, pass.shapes(names)) {
                    self.matrix_shape(right, formula_sheet, pass)?
                } else {
                    ArrayShape::CELL
                };
                return ArrayShape::of(
                    left_shape.rows.max(right_shape.rows),
                    left_shape.columns.max(right_shape.columns),
                );
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
                return self.matrix_shape(inner, formula_sheet, pass);
            }
            Ast::Func(Func::AnchorArray, arguments, _) => {
                return self.matrix_shape(
                    &self.spill_reference(arguments, formula_sheet),
                    formula_sheet,
                    pass,
                );
            }
            Ast::InvalidRef => return Err(FormulaError::Ref),
            #[cfg(feature = "analysis")]
            Ast::Parameter { depth, index, .. } => {
                let frame = pass.results.call_frame();
                if let Some(Extent { rows, columns }) =
                    super::analysis::lambda::parameter_shape(frame, *depth, *index)
                {
                    return ArrayShape::of(rows, columns);
                }
            }
            #[cfg(feature = "analysis")]
            Ast::UnknownFunc(call) if call.name == super::analysis::lambda::CALL => {
                let arguments = &call.args;

                return super::analysis::lambda::shape(
                    self,
                    super::analysis::lambda::Invocation::Call,
                    arguments,
                    formula_sheet,
                    pass,
                );
            }
            #[cfg(feature = "analysis")]
            Ast::Func(Func::Analysis(id), ..) if !super::analysis::resident(*id) => {
                return Err(FormulaError::Loading);
            }
            #[cfg(feature = "analysis")]
            Ast::Func(func @ Func::Analysis(id), arguments, _) => {
                let shapes = pass.shapes(self.name_scope(formula_sheet));
                if super::lift::lifts(*func, arguments, shapes) {
                    return self.lifted_shape(*func, arguments, formula_sheet, pass);
                }
                let Some(hooks) = super::analysis::array_hooks(*id, arguments, shapes) else {
                    return Err(FormulaError::Value);
                };
                let shape = (hooks.shape)(self, *id, arguments, formula_sheet, pass)?;
                if ArrayShape::of(shape.rows, shape.columns)? != shape {
                    return Err(FormulaError::Value);
                }
                return Ok(shape);
            }
            Ast::Func(Func::Let, arguments, _) => {
                let expanded = expand_let_ast(arguments)?;
                return self.matrix_shape(&expanded.ast, formula_sheet, pass);
            }
            // The shape of the reference, known now unless OFFSET or INDIRECT
            // gives it.
            Ast::Func(Func::FormulaText | Func::IsFormula, arguments, _) => {
                let [reference] = &**arguments else {
                    return Err(FormulaError::Value);
                };
                let area = first_area(reference);
                if matches!(area, Ast::Func(func, ..) if is_runtime_reference(*func)) {
                    return Err(FormulaError::Value);
                }
                return self.matrix_shape(area, formula_sheet, pass);
            }
            Ast::Func(Func::Filter | Func::Sort | Func::Unique, arguments, _) => {
                return self.source_shape(
                    arguments.first().ok_or(FormulaError::Value)?,
                    formula_sheet,
                    pass,
                );
            }
            Ast::LetSlot { expression, .. } => {
                return self.matrix_shape(expression, formula_sheet, pass);
            }
            // A resolved name has its binding's shape, as its expansion would.
            Ast::LetName { slot, .. } => {
                let frame = pass.results.let_frame();
                // SAFETY: a resolved name is evaluated only inside its LET,
                // which has bound the slot and is still being evaluated.
                #[expect(unsafe_code, reason = "calls `LetFrame::binding`; see its reason")]
                let binding = frame.and_then(|active| unsafe { active.binding(*slot) });
                if let Some(bound) = binding {
                    return self.matrix_shape(bound, formula_sheet, pass);
                }
            }
            Ast::DefinedName(id, _) => {
                let read = self.name_scope(formula_sheet).read(*id);
                if let Some(shape) = read
                    .with_formula(|expression| self.matrix_shape(expression, formula_sheet, pass))
                {
                    return shape;
                }
            }
            Ast::Array(array) => {
                let crate::calc::ArrayLiteral {
                    columns: width,
                    values,
                } = &**array;
                let columns = *width as usize;
                return ArrayShape::of(values.len().div_euclid(columns), columns);
            }
            Ast::Func(Func::Transpose, arguments, _) => {
                let source = self.source_shape(
                    arguments.first().ok_or(FormulaError::Value)?,
                    formula_sheet,
                    pass,
                )?;
                return Ok(ArrayShape {
                    rows: source.columns,
                    columns: source.rows,
                    cells: source.cells,
                });
            }
            Ast::Func(Func::Sequence, arguments, _)
                if !super::lift::lifts(
                    Func::Sequence,
                    arguments,
                    pass.shapes(self.name_scope(formula_sheet)),
                ) =>
            {
                return sequence_shape(arguments)
            }
            Ast::Func(
                Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose,
                ..,
            ) => return self.branches_shape(ast, formula_sheet, pass),
            Ast::Func(Func::Take | Func::Drop, arguments, _) => {
                let source = arguments.first().ok_or(FormulaError::Value)?;
                let ArrayShape { rows, columns, .. } =
                    self.source_shape(source, formula_sheet, pass)?;
                let drop = matches!(ast, Ast::Func(Func::Drop, ..));
                let output_rows = static_integer(optional_ast(arguments, 1))
                    .map_or(Ok(rows), |requested| {
                        transformed_axis_bound(rows, requested, drop)
                    })?;
                let output_cols = match optional_ast(arguments, 2) {
                    Some(requested) => static_integer(Some(requested))
                        .map_or(Ok(columns), |count| {
                            transformed_axis_bound(columns, count, drop)
                        })?,
                    None => columns,
                };
                return ArrayShape::of(output_rows, output_cols);
            }
            Ast::Func(Func::ChooseCols | Func::ChooseRows, arguments, _) => {
                let source = arguments.first().ok_or(FormulaError::Value)?;
                let ArrayShape { rows, columns, .. } =
                    self.source_shape(source, formula_sheet, pass)?;
                if arguments.len() < 2 {
                    return Err(FormulaError::Value);
                }
                let (output_rows, output_cols) = if matches!(ast, Ast::Func(Func::ChooseRows, ..)) {
                    (arguments.len() - 1, columns)
                } else {
                    (rows, arguments.len() - 1)
                };
                return ArrayShape::of(output_rows, output_cols);
            }
            Ast::Func(func, arguments, _)
                if super::lift::lifts(
                    *func,
                    arguments,
                    pass.shapes(self.name_scope(formula_sheet)),
                ) =>
            {
                return self.lifted_shape(*func, arguments, formula_sheet, pass);
            }
            _ => {}
        }
        let range = match ast {
            Ast::Func(Func::Intersect, operands, _) => {
                intersection_range(operands, self.name_scope(formula_sheet))?
            }
            Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Name(_)
            | Ast::DefinedName(..)
            | Ast::UnresolvedStructured(_)
            | Ast::Structured(_)
            | Ast::Cell(..)
            | Ast::SheetCell(..)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::SheetRange(..)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::InvalidRef
            | Ast::Func(..)
            | Ast::UnknownFunc(..)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::LetSlot { .. }
            | Ast::LetName { .. }
            | Ast::Array { .. } => {
                range_from_ast(ast, self.name_scope(formula_sheet)).ok_or(FormulaError::Value)?
            }
            #[cfg(feature = "analysis")]
            Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
                range_from_ast(ast, self.name_scope(formula_sheet)).ok_or(FormulaError::Value)?
            }
        };
        let data = self
            .sheets
            .get(range.sheet.index())
            .ok_or(FormulaError::Ref)?;
        if data.cells.row_count() == 0
            || data.cells.n_cols() == 0
            || range.row_start as usize >= data.cells.row_count()
            || range.col_start as usize >= data.cells.n_cols()
        {
            return Err(FormulaError::Ref);
        }
        let row_end = (range.row_end as usize).min(data.cells.row_count() - 1);
        let col_end = (range.col_end as usize).min(data.cells.n_cols() - 1);
        let rows = row_end - range.row_start as usize + 1;
        let columns = col_end - range.col_start as usize + 1;
        ArrayShape::of(rows, columns)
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
        let ArrayShape {
            rows: array_rows,
            columns: array_cols,
            cells: array_cells,
        } = self.source_shape(&arguments[0], sheet, pass)?;
        let include_cells = self.source_shape(&arguments[1], sheet, pass)?.cells;
        let selected_bound = array_rows.max(array_cols);
        let extra = include_cells
            .checked_mul(size_of::<Value>())
            .and_then(|bytes| {
                selected_bound
                    .checked_mul(size_of::<usize>())
                    .and_then(|selected| bytes.checked_add(selected))
            })
            .ok_or(FormulaError::Num)?;
        EvalMatrix::validate_shape(array_rows, array_cols, 2, extra)?;
        if array_cells
            .checked_add(include_cells)
            .is_none_or(|work| work > SPILL_MAX_RECOMPUTE_CELLS)
        {
            return Err(FormulaError::Num);
        }
        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let include = self.eval_array_matrix_arg(&arguments[1], sheet, pass, depth + 1)?;
        array.validate_copies(2)?;
        // Value-dependent arrays can shrink from their static shape bound.
        debug_assert!(
            array.cells() <= array_cells,
            "an array is no larger than its shape bound"
        );
        let (array_rows, array_cols) = array.shape();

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
        let by_col = self.optional_bool_array_arg(
            optional_ast(arguments, 3),
            false,
            EvalAt::new(sheet, depth + 1),
            pass,
        )?;
        // FILTER and UNIQUE report their range's shape here, an upper bound
        // for the budget checks; the rows they return can be fewer.
        let ArrayShape {
            rows: array_rows,
            columns: array_cols,
            ..
        } = self.source_shape(&arguments[0], sheet, pass)?;
        let item_bound = if by_col { array_cols } else { array_rows };
        // The sort order and each item's key.
        let extra = item_bound
            .checked_mul(size_of::<usize>() + size_of::<Option<&Value>>())
            .ok_or(FormulaError::Num)?;
        EvalMatrix::validate_shape(array_rows, array_cols, 2, extra)?;
        let comparisons = if item_bound < 2 {
            0
        } else {
            let log = usize::BITS as usize - item_bound.leading_zeros() as usize;
            item_bound.checked_mul(log).ok_or(FormulaError::Num)?
        };
        if comparisons > SPILL_MAX_RECOMPUTE_CELLS {
            return Err(FormulaError::Num);
        }
        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        array.validate_copies(2)?;
        let (array_rows, array_cols) = array.shape();
        let dimension = if by_col { array_rows } else { array_cols };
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

        let item_count = if by_col { array_cols } else { array_rows };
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
        let by_col =
            self.optional_bool_array_arg(optional_ast(arguments, 1), false, arguments_at, pass)?;
        // As in SORT, the shape of a FILTER argument bounds the budget; the
        // items come from the evaluated array.
        let bound = self.source_shape(&arguments[0], sheet, pass)?;
        let item_bound = if by_col { bound.columns } else { bound.rows };
        const UNIQUE_ITEM_BYTES: usize = 64;
        let extra = item_bound
            .checked_mul(UNIQUE_ITEM_BYTES)
            .ok_or(FormulaError::Num)?;
        EvalMatrix::validate_shape(bound.rows, bound.columns, 2, extra)?;
        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        array.validate_copies(2)?;
        let exactly_once =
            self.optional_bool_array_arg(optional_ast(arguments, 2), false, arguments_at, pass)?;
        let (array_rows, array_cols) = array.shape();
        let item_count = if by_col { array_cols } else { array_rows };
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
        let (rows, columns) = self.trimmed_axes(arguments, &source, sheet, pass, depth)?;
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

    /// The part of `source` that TRIMRANGE keeps, which stays a reference as
    /// in Excel.
    #[inline(never)]
    fn eval_trimmed_reference(
        &self,
        arguments: &[Ast],
        source: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        if !(1..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let cells = self.eval_range_matrix(source, pass, at.depth + 1)?;
        let (rows, columns) = self.trimmed_axes(arguments, &cells, at.sheet, pass, at.depth)?;
        Ok(CellRange::new(
            source.sheet,
            source.row_start + u32_from_usize(rows.start),
            source.col_start + u32_from_usize(columns.start),
            source.row_start + u32_from_usize(rows.end) - 1,
            source.col_start + u32_from_usize(columns.end) - 1,
        ))
    }

    /// [`Self::eval_trimmed_reference`], once the array family is resident.
    pub(super) fn trim_reference(
        &self,
        arguments: &[Ast],
        source: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        #[cfg(feature = "analysis")]
        if !crate::families::is_resident(crate::families::Module::Array) {
            return Err(FormulaError::Loading);
        }
        self.eval_trimmed_reference(arguments, source, at, pass)
    }

    /// The rows and columns of `source` that TRIMRANGE keeps, by its trim
    /// arguments.
    fn trimmed_axes(
        &self,
        arguments: &[Ast],
        source: &EvalMatrix,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> FormulaResult<(Range<usize>, Range<usize>)> {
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
        Ok((
            trimmed_span(source.rows, first_row, last_row, trim_rows),
            trimmed_span(source.columns, first_col, last_col, trim_cols),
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

    fn eval_sequence(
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
        let requested_rows = integer_arg(&scalar(0, Value::Number(1.0), pass))?;
        let requested_cols = integer_arg(&scalar(1, Value::Number(1.0), pass))?;
        let Extent { rows, columns } =
            Extent::requested(i64::from(requested_rows), i64::from(requested_cols))?;
        let cells = EvalMatrix::validate_shape(rows, columns, 1, 0)?;
        let start = number_from_value(&scalar(2, Value::Number(1.0), pass))?;
        let step = number_from_value(&scalar(3, Value::Number(1.0), pass))?;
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

    fn eval_take_drop(
        &self,
        arguments: &[Ast],
        drop: bool,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<ValueRows, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let rows = i64::from(integer_arg(&self.scalar_array_arg(
            &arguments[1],
            sheet,
            pass,
            depth + 1,
        ))?);
        let requested_cols = match optional_ast(arguments, 2) {
            Some(ast) => Some(i64::from(integer_arg(&self.scalar_array_arg(
                ast,
                sheet,
                pass,
                depth + 1,
            ))?)),
            None => None,
        };
        if rows == 0 || requested_cols == Some(0) {
            return Err(CalcReason::EmptyArray.error());
        }
        let source = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let (source_rows, source_cols) = source.shape();
        let output_rows = transformed_axis_bound(source_rows, rows, drop)?;
        let output_cols = match requested_cols {
            Some(columns) => transformed_axis_bound(source_cols, columns, drop)?,
            None => source_cols,
        };
        let cells = EvalMatrix::validate_shape(output_rows, output_cols, 2, 0)?;
        source.validate_copies(2)?;
        let row_start = transformed_axis_start(source_rows, rows, drop);
        let col_start = match requested_cols {
            Some(columns) => transformed_axis_start(source_cols, columns, drop),
            None => 0,
        };
        if output_cols == source_cols {
            return Ok(source.span(row_start, output_rows));
        }

        // `ValueRows` spans only whole rows, so a column cut is copied.
        let matrix = source.into_matrix();
        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        for row in row_start..row_start + output_rows {
            for column in col_start..col_start + output_cols {
                values.push(matrix.values[row * matrix.columns + column].clone());
            }
        }
        Ok(ValueRows::matrix(EvalMatrix::new(
            output_rows,
            output_cols,
            values,
        )))
    }

    /// The part of `source` that TAKE keeps, or DROP with `drop`, which stays
    /// a reference as in Excel.
    pub(super) fn cut_reference(
        &self,
        arguments: &[Ast],
        source: CellRange,
        drop: bool,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let mut kept = |index: usize, start: u32, end: u32| -> FormulaResult<(u32, u32)> {
            let size = usize_from_u32(end - start) + 1;
            let Some(count_arg) = optional_ast(arguments, index) else {
                return Ok((start, end));
            };
            let requested = i64::from(integer_arg(&self.scalar_array_arg(
                count_arg,
                at.sheet,
                pass,
                at.depth + 1,
            ))?);
            // DROP of no rows keeps the range whole (verified in Excel
            // 16.0.20625); TAKE of none is #CALC!.
            if drop && requested == 0 {
                return Ok((start, end));
            }
            let length = transformed_axis_bound(size, requested, drop)?;
            let first = start + u32_from_usize(transformed_axis_start(size, requested, drop));
            Ok((first, first + u32_from_usize(length) - 1))
        };
        let (row_start, row_end) = kept(1, source.row_start, source.row_end)?;
        let (col_start, col_end) = kept(2, source.col_start, source.col_end)?;
        Ok(CellRange::new(
            source.sheet,
            row_start,
            col_start,
            row_end,
            col_end,
        ))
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
        let source = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let (source_rows, source_cols) = source.shape();
        let dimension = if rows_axis { source_rows } else { source_cols };
        let (output_rows, output_cols) = if rows_axis {
            (selector_count, source_cols)
        } else {
            (source_rows, selector_count)
        };
        let cells = EvalMatrix::validate_shape(output_rows, output_cols, 2, index_bytes)?;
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

/// A LAMBDA body or array helper argument that calls OFFSET or INDIRECT has
/// no shape before evaluation, so a shape query reports `#VALUE!`. Such a
/// formula is charged like a bare runtime reference: [`UNKNOWN_SIZE_PRECHARGE`].
#[cfg(feature = "analysis")]
fn runtime_reference_bound(
    ast: &Ast,
    bound: Result<usize, FormulaError>,
    names: NameScope<'_>,
) -> Result<usize, FormulaError> {
    match bound {
        Err(FormulaError::Value) if super::reference::ast_contains_runtime_ref(ast, names) => {
            Ok(UNKNOWN_SIZE_PRECHARGE)
        }
        estimate => estimate,
    }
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
    fn rejected_static_array_shapes_allocate_no_matrices() {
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
