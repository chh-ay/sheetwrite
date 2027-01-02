//! Bounded dynamic-array evaluation: the dispatch for every array
//! expression, the array functions (FILTER, SORT, UNIQUE, TAKE, DROP,
//! CHOOSECOLS, CHOOSEROWS, TRANSPOSE, SEQUENCE and TRIMRANGE), spill
//! references (`A1#`), and the size bound a spill is charged before its
//! evaluation.

use std::ops::Range;

use rustc_hash::FxHashMap;
use std::rc::Rc;

use super::argument::{Argument, Reference};
use super::functions::module_of;
use crate::calc::{Ast, Func, LAMBDA_CALL, SHEET_ROWS};
use crate::convert::{u32_from_usize, usize_from_u32, usize_from_u64};
use crate::families::{is_resident, Module};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::almost_whole::position_from;
use super::calc_reason::CalcReason;
use super::cells::{cut_groups, CellsBuilder, RowGroup, BLOCK_ROWS};
use super::index::index_selects_whole_axis;
use super::let_slots::LetUse;
use super::lift::lifts;
use super::lookup::integer_arg;
use super::matrix::{
    intersection_range, optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_RECOMPUTE_CELLS,
};
use super::range_view::ValueRows;
use super::reference::{is_runtime_reference, is_single_cell, RewriteAt, RewriteScope};
use super::reference_list::{lists_references, picks_reference, takes_reference_list};
use super::shape::Extent;
use super::value::{bool_from_value, number_from_value};
use super::{EvalAt, EvalPass};
use items::{item_hash, items_equal};
use sort_keys::{order_by_keys, SortKey};

mod items;
mod produces;
mod several;
mod size;
pub(super) mod sort_keys;
mod spill_reference;
mod trim;

pub(crate) use produces::{
    ast_produces_array, call_shape, node_shape, produces_array_with, Shapes,
};
pub(super) use produces::{static_integer, xlookup_returns_array};
pub(crate) use several::{gives_several, written_extent};

#[derive(Clone, Copy)]
enum Cut {
    Take,
    Drop,
}

impl Cut {
    fn of(func: Func) -> Self {
        if func == Func::Drop {
            Self::Drop
        } else {
            Self::Take
        }
    }

    /// The indexes kept on an axis of `size`; a negative count is counted
    /// from the end.
    fn kept(self, size: usize, requested: Option<i64>) -> FormulaResult<Range<usize>> {
        let Some(count) = requested else {
            return Ok(0..size);
        };

        let counted = usize_from_u64(count.unsigned_abs()).min(size);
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

/// The rows of `groups` that `include`, one column of the same length, marks.
fn marked_rows(include: &EvalMatrix, groups: &[RowGroup]) -> FormulaResult<Vec<RowGroup>> {
    let marks = include.cells().row_groups(0..include.rows);
    let mut marked = cut_groups(groups, &marks);
    let mut first_error = Ok(());
    marked.retain(|group| {
        first_error.is_ok()
            && bool_from_value(&include.value(usize_from_u32(group.first), 0)).unwrap_or_else(
                |error| {
                    first_error = Err(error);
                    false
                },
            )
    });
    first_error.map(|()| marked)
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

/// Refuses a sort whose key values or comparisons would pass the limits of one
/// formula. A list can repeat its keys, so their count has no limit of its own.
fn check_sort_size(array: Extent, by_col: bool, keys: usize) -> FormulaResult<()> {
    let items = array.items(by_col);
    let extra = size_of::<Option<&Value>>()
        .checked_mul(keys)
        .and_then(|key_bytes| key_bytes.checked_add(size_of::<usize>()))
        .and_then(|item_bytes| item_bytes.checked_mul(items))
        .ok_or(FormulaError::Num)?;
    EvalMatrix::validate_shape(array.rows, array.columns, 2, extra)?;

    if items < 2 {
        return Ok(());
    }

    let rounds = (usize::BITS - items.leading_zeros()) as usize;
    (items * rounds)
        .checked_mul(keys)
        .filter(|&comparisons| comparisons <= SPILL_MAX_RECOMPUTE_CELLS)
        .map(|_| ())
        .ok_or(FormulaError::Num)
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

/// UNIQUE's representatives and the hash chains that find them.
struct UniqueItems<'v> {
    /// The values of all items, one item after the other.
    values: &'v [Value],
    /// How many values an item has.
    width: usize,
    /// Collision chains in insertion order, without an allocation per hash.
    buckets: FxHashMap<u64, Chain>,
    representatives: Vec<Representative>,
    /// The text key of the value being hashed, one buffer for all of them.
    text_key: Vec<u8>,
}

impl<'v> UniqueItems<'v> {
    fn new(values: &'v [Value], width: usize) -> Self {
        Self {
            values,
            width,
            buckets: FxHashMap::default(),
            representatives: Vec::new(),
            text_key: Vec::new(),
        }
    }

    fn item(&self, index: usize) -> &'v [Value] {
        &self.values[index * self.width..(index + 1) * self.width]
    }

    /// Counts `item` `times` times on the representative with its values, or makes
    /// it a new one at the end of its hash chain. Without a limit on the
    /// comparisons: items that share a hash make it slower, never wrong.
    #[inline]
    fn meet(&mut self, item: usize, times: usize) -> Result<(), FormulaError> {
        let values = self.item(item);
        let hash = item_hash(values, &mut self.text_key);
        let mut position = self.buckets.get(&hash).map(|chain| chain.first);
        while let Some(index) = position {
            let candidate = self.representatives[index];
            if items_equal(self.item(candidate.item), values)? {
                self.representatives[index].count += times;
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
        self.representatives.push(Representative {
            item,
            count: times,
            next: None,
        });
        Ok(())
    }
}

impl CellStore {
    /// An array expression as one matrix; see [`Self::eval_array`].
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
    /// the formula tree; any other array is one computed matrix. See
    /// [`Self::eval_array`] for `None`.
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
    ///
    /// `None` means that `ast` is no array expression. One that ends in a
    /// single value, such as `LET(r,A1:A3,SUM(r))`, gives
    /// [`EvalMatrix::one_value`].
    pub(super) fn eval_array<T: ArrayResult>(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<T, FormulaError>> {
        super::analysis::lambda::in_array(pass, |array_pass| {
            let array = T::calculate(self, ast, EvalAt::new(sheet, depth), array_pass);
            debug_assert!(
                array.is_some()
                    || !ast_produces_array(ast, array_pass.shapes(self.name_scope(sheet))),
                "an array expression gives an array, one value or an error"
            );
            array
        })
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no array expression"
    )]
    fn calculate_array<T: ArrayResult>(
        &self,
        ast: &Ast,
        EvalAt { sheet, depth }: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<T, FormulaError>> {
        if super::analysis::stack_low(pass) {
            return Some(Err(FormulaError::Num));
        }
        let result = match ast {
            Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..)
                if ast_produces_array(ast, pass.shapes(self.name_scope(sheet))) =>
            {
                self.eval_operator_array_family(ast, sheet, pass, depth + 1)
            }
            Ast::Func(Func::AnchorArray, arguments, _) => {
                let at = EvalAt::new(sheet, depth);
                let range = self.read_spill_reference(arguments, at, pass);
                return self.eval_array(&range, sheet, pass, depth);
            }
            Ast::Func(func, arguments, _)
                if lists_references(*func, arguments, pass.shapes(self.name_scope(sheet)))
                    || picks_reference(*func, arguments, pass.shapes(self.name_scope(sheet))) =>
            {
                let at = EvalAt::new(sheet, depth + 1);
                let listed = self.eval_argument(ast, at, pass);
                self.argument_matrix(listed, at, pass)
            }
            Ast::Func(func, arguments, _) if is_runtime_reference(*func) => self
                .eval_runtime_reference_matrix(
                    *func,
                    arguments,
                    EvalAt::new(sheet, depth + 1),
                    pass,
                ),
            Ast::InvalidRef | Ast::Detached(_) => Err(FormulaError::Ref),
            // The functions that return lists are the array family; see
            // `families.json`.
            Ast::Func(func, ..)
                if module_of(*func) == Some(Module::Array) && !is_resident(Module::Array) =>
            {
                Err(FormulaError::Loading)
            }
            // An array argument shares its values with the call frame, so a
            // row step over it copies none.
            Ast::Parameter { depth, index, .. } => {
                use super::analysis::lambda::Slot;
                match pass.results.call_frame()?.slot(*depth, *index)? {
                    Slot::Array { matrix, .. } => return Some(T::shared(Rc::clone(matrix))),
                    Slot::OneCell(value, _) => Ok(EvalMatrix::one_value(value.clone())),
                    Slot::References(list) => Ok(list.values()),
                    Slot::Value(..) | Slot::Closure { .. } | Slot::Missing => return None,
                }
            }
            Ast::UnknownFunc(call) if call.name == LAMBDA_CALL => {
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
                if lifts(*func, arguments, shapes) {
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
                        .and_then(|_| T::constant(rows, columns, &array.values)),
                );
            }
            Ast::LetSlot {
                slot,
                lambdas,
                expression,
            } => {
                let name = LetUse {
                    slot: *slot,
                    lambdas: *lambdas,
                    expression,
                };
                return self.eval_let_slot_array(name, sheet, pass, depth);
            }
            Ast::DefinedName(used, gave_array) => {
                let read = self.name_scope(sheet).read(*used);
                if read.range().is_some() {
                    return Some(
                        self.eval_matrix_arg(ast, sheet, pass, depth + 1)
                            .and_then(T::computed),
                    );
                }

                let array = read
                    .with_formula(|expression| self.eval_array(expression, sheet, pass, depth))
                    .flatten();
                // The name can have another formula since this one was bound to it.
                if array.is_some() || !gave_array {
                    return array;
                }
                self.eval_one_value(ast, sheet, pass, depth)
            }
            Ast::Func(Func::Let, arguments, _) => {
                return self.eval_let_array(ast, arguments, EvalAt::new(sheet, depth), pass);
            }
            Ast::Func(Func::Filter, arguments, _) => {
                return Some(
                    self.eval_filter_family(arguments, sheet, pass, depth + 1)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Sort, arguments, _) => {
                return Some(
                    self.eval_sort_family(arguments, sheet, pass, depth + 1)
                        .and_then(T::rows),
                )
            }
            Ast::Func(Func::Unique, arguments, _) => {
                return Some(
                    self.eval_unique_family(arguments, sheet, pass, depth + 1)
                        .and_then(T::rows),
                )
            }
            Ast::Func(func @ (Func::Take | Func::Drop), arguments, _) => {
                let Some(lifted) = self.eval_lifted_family(ast, sheet, pass, depth + 1) else {
                    return Some(
                        self.eval_cut_family(*func, arguments, EvalAt::new(sheet, depth + 1), pass)
                            .and_then(T::rows),
                    );
                };

                lifted
            }
            Ast::Func(Func::ChooseCols, arguments, _) => {
                return Some(
                    self.eval_choose_axis_family(
                        arguments,
                        false,
                        EvalAt::new(sheet, depth + 1),
                        pass,
                    )
                    .and_then(T::rows),
                )
            }
            Ast::Func(Func::ChooseRows, arguments, _) => {
                return Some(
                    self.eval_choose_axis_family(
                        arguments,
                        true,
                        EvalAt::new(sheet, depth + 1),
                        pass,
                    )
                    .and_then(T::rows),
                )
            }
            Ast::Func(Func::Transpose, arguments, _) => {
                self.eval_transpose_family(arguments, sheet, pass, depth + 1)
            }
            Ast::Func(Func::TrimRange, arguments, _) => self
                .eval_lifted_family(ast, sheet, pass, depth + 1)
                .unwrap_or_else(|| self.eval_trim_range(arguments, sheet, pass, depth + 1)),
            Ast::Func(
                func @ (Func::Row | Func::Column | Func::FormulaText | Func::IsFormula),
                arguments,
                _,
            ) if takes_reference_list(*func, arguments, pass.shapes(self.name_scope(sheet))) => {
                self.eval_lifted_family(ast, sheet, pass, depth + 1)?
            }
            Ast::Func(func @ (Func::Row | Func::Column), arguments, _)
                if ast_produces_array(ast, pass.shapes(self.name_scope(sheet))) =>
            {
                self.coordinate_matrix(
                    *func == Func::Row,
                    arguments,
                    EvalAt::new(sheet, depth + 1),
                    pass,
                )
            }
            Ast::Func(Func::Sequence, arguments, _) => self
                .eval_lifted_family(ast, sheet, pass, depth + 1)
                .unwrap_or_else(|| self.eval_sequence_family(arguments, sheet, pass, depth + 1)),
            // Out of line; `eval_branches_family` says why.
            Ast::Func(
                Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose,
                ..,
            ) => self.eval_branches_family(ast, sheet, pass, depth + 1)?,
            Ast::Func(Func::Index, arguments, _) if index_selects_whole_axis(arguments) => self
                .eval_lifted_family(ast, sheet, pass, depth + 1)
                .unwrap_or_else(|| self.eval_index_array(arguments, sheet, pass, depth + 1)),
            Ast::Func(Func::XLookup, arguments, _) => {
                match self.eval_lifted_family(ast, sheet, pass, depth + 1) {
                    Some(lifted) => lifted,
                    None if xlookup_returns_array(
                        arguments,
                        pass.shapes(self.name_scope(sheet)),
                    ) =>
                    {
                        self.eval_xlookup_array(arguments, EvalAt::new(sheet, depth + 1), pass)
                    }
                    None => return None,
                }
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

    /// `call` is the LET with these arguments. One that could have given an array
    /// can end in one value: `LET(r,A1:A3,SUM(r))`.
    fn eval_let_array<T: ArrayResult>(
        &self,
        call: &Ast,
        arguments: &[Ast],
        EvalAt { sheet, depth }: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<T, FormulaError>> {
        let is_array = ast_produces_array(call, pass.shapes(self.name_scope(sheet)));
        let rewrite = RewriteAt {
            at: EvalAt::new(sheet, depth + 1),
            scope: RewriteScope::Root,
        };
        let result = self.with_expanded_let(arguments, rewrite.at, pass, |tree, tree_pass| {
            let end = self.resolve_let_runtime_refs(arguments, tree, rewrite, tree_pass);
            let array = self.eval_array(&end, sheet, tree_pass, depth + 1);
            if array.is_some() || !is_array {
                return array;
            }

            let value = self.eval_one_value(&end, sheet, tree_pass, depth + 1);
            Some(value.and_then(T::computed))
        });
        result.unwrap_or_else(|error| Some(Err(error)))
    }

    /// An array function's source as rows. One value, from a cell or a
    /// scalar expression, is a 1 × 1 array, as Excel reads `TRANSPOSE(A1)`
    /// or `SORT(5)`.
    pub(super) fn eval_rows_arg(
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
        let (ValueRows::Matrix(matrix), Ast::Func(func, arguments, _)) = (&rows, ast) else {
            return Ok(rows);
        };

        // A call run once, for an argument that failed as a whole, is one value.
        match matrix.lone_error() {
            Some(error) if lifts(*func, arguments, pass.shapes(self.name_scope(sheet))) => {
                Err(error)
            }
            _ => Ok(rows),
        }
    }

    /// `ast` as a 1 × 1 array. A computed error is the array's error, and an
    /// error in a cell is its element, so `DROP(A1,1)` is `#CALC!` for any A1.
    pub(super) fn eval_one_value(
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
        Ok(EvalMatrix::one_value(value))
    }

    /// An array function's source as one matrix; one value is a 1 × 1
    /// array, as in [`Self::eval_rows_arg`].
    pub(super) fn eval_array_matrix_arg(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        // An empty argument is no array: `=XLOOKUP(4,,B1:B6)` is `#VALUE!`.
        if matches!(ast, Ast::Missing) {
            return Err(FormulaError::Value);
        }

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

    #[inline(never)]
    fn eval_filter_family(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<ValueRows, FormulaError> {
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let known_include = self.argument_bound(&arguments[1], sheet).known_values();
        self.check_known_size(&arguments[0], sheet, |array| {
            check_filter_size(array, known_include.map_or(0, Extent::cells))
        })?;

        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let include = self.eval_array_matrix_arg(&arguments[1], sheet, pass, depth + 1)?;
        let (array_rows, array_cols) = array.shape();
        array.validate_copies(2)?;

        let filter_rows = include.rows == array_rows && include.columns == 1;
        let filter_cols = include.rows == 1 && include.columns == array_cols;
        if !filter_rows && !filter_cols {
            return Err(FormulaError::Value);
        }

        let marked = if filter_rows && (array.repeats_rows() || include.cells().repeats_rows()) {
            marked_rows(&include, &array.row_groups())?
        } else {
            let mut lines = Vec::with_capacity(include.cell_count());
            let mut line = 0;
            include.try_each(&mut |value| {
                let is_kept = bool_from_value(&value)?;
                lines.extend(is_kept.then(|| RowGroup::one(line)));
                line += 1;
                Ok(())
            })?;
            lines
        };
        if marked.is_empty() {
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
            return Ok(array.pick(&marked));
        }
        let columns: Vec<usize> = marked
            .iter()
            .map(|group| usize_from_u32(group.first))
            .collect();
        Ok(array.with_columns(&columns))
    }

    #[inline(never)]
    fn eval_sort_family(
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
            self.check_known_size(&arguments[0], sheet, |array| {
                check_sort_size(array, by_col, 1)
            })?;
        }

        let array = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let by_col = option?;
        let (array_rows, array_cols) = array.shape();
        // One cell with an error is the result, whatever the sort index says.
        if (array_rows, array_cols) == (1, 1) {
            if let Some(Value::Error(error)) = array.value(0, 0) {
                return Err(error);
            }
        }

        let dimension = if by_col { array_rows } else { array_cols };
        // Rows that show the same stay together, so they are sorted as one.
        let groups = (!by_col && array.repeats_rows()).then(|| array.row_groups());
        let row_items = groups.as_ref().map_or(array_rows, Vec::len);
        let item_count = if by_col { array_cols } else { row_items };
        let compared = Extent {
            rows: if by_col { 1 } else { row_items },
            columns: array_cols,
        };
        check_sort_size(compared, by_col, 1)?;
        array.validate_copies(2)?;

        let sort_keys = self.sort_keys(arguments, dimension, EvalAt::new(sheet, depth), pass)?;
        check_sort_size(compared, by_col, sort_keys.len())?;

        // One lookup per item instead of two per comparison.
        let reader = array.reader();
        let mut key_values = Vec::with_capacity(item_count * sort_keys.len());
        let position = |item: usize, line: usize| if by_col { (line, item) } else { (item, line) };
        let first_line = |index: usize| {
            groups
                .as_ref()
                .map_or(index, |found| usize_from_u32(found[index].first))
        };
        if let (ValueRows::Matrix(matrix), [key], None, false) =
            (&array, sort_keys.as_slice(), &groups, by_col)
        {
            matrix.cells().try_each_in_column(key.line, &mut |value| {
                key_values.push(value);
                Ok(())
            })?;
        } else {
            let key_of = |item: usize, key: &SortKey| {
                let (row, column) = position(item, key.line);
                reader
                    .value(row, column)
                    .expect("the items and the checked sort keys are lines of the array")
            };
            for item in (0..item_count).map(first_line) {
                key_values.extend(sort_keys.iter().map(|key| key_of(item, key)));
            }
        }
        let descending: Vec<bool> = sort_keys.iter().map(|key| key.is_descending).collect();
        let order = order_by_keys(&key_values, &descending);

        if !by_col {
            let Some(found) = groups else {
                return Ok(array.pick_rows(order));
            };
            let sorted: Vec<RowGroup> = order
                .into_iter()
                .map(|index| found[usize_from_u32(index)])
                .collect();
            return Ok(array.pick(&sorted));
        }

        let columns: Vec<usize> = order.into_iter().map(usize_from_u32).collect();
        Ok(array.with_columns(&columns))
    }

    #[inline(never)]
    fn eval_unique_family(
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
        let Extent { rows, columns } = array.extent();
        // Rows that show the same are read as one.
        let groups = array.repeats_rows().then(|| array.row_groups());
        let compared = Extent {
            rows: groups.as_ref().map_or(rows, Vec::len),
            columns,
        };
        check_unique_size(compared, by_col)?;
        array.validate_copies(2)?;
        let exactly_once =
            self.optional_bool_array_arg(optional_ast(arguments, 2), false, arguments_at, pass)?;

        let first_row = |row: usize| {
            groups
                .as_ref()
                .map_or(row, |found| usize_from_u32(found[row].first))
        };
        let width = if by_col { compared.rows } else { columns };
        // Each item is read several times, so its values are listed once, next to
        // each other.
        let mut listed: Vec<Value> = Vec::new();
        listed.try_reserve_exact(compared.cells())?;
        let reader = array.reader();
        let value_of = |place: usize| {
            let (item, line) = (place.div_euclid(width), place % width);
            let (row, column) = if by_col { (line, item) } else { (item, line) };
            reader
                .value(first_row(row), column)
                .expect("the places count only cells of the array")
        };
        if let (ValueRows::Matrix(matrix), None, false) = (&array, &groups, by_col) {
            matrix.try_each(&mut |value| {
                listed.push(value);
                Ok(())
            })?;
        } else {
            listed.extend((0..compared.cells()).map(value_of));
        }

        let mut unique = UniqueItems::new(&listed, width);
        for item in 0..compared.items(by_col) {
            let times = match &groups {
                Some(found) if !by_col => usize_from_u32(found[item].count),
                Some(_) | None => 1,
            };
            unique.meet(item, times)?;
        }

        let retained: Vec<usize> = unique
            .representatives
            .into_iter()
            .filter(|kept| !exactly_once || kept.count == 1)
            .map(|kept| {
                if by_col {
                    kept.item
                } else {
                    first_row(kept.item)
                }
            })
            .collect();
        if retained.is_empty() {
            return Err(CalcReason::EmptyArray.error());
        }
        if !by_col {
            return Ok(array.pick_rows(retained.into_iter().map(u32_from_usize).collect()));
        }
        Ok(array.with_columns(&retained))
    }
    #[inline(never)]
    fn eval_transpose_family(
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
        values.try_reserve_exact(source.cell_count())?;
        for index in 0..source.columns {
            for run in source.cells().runs() {
                let column = run.rows.column(index);
                values.extend((0..run.count).map(|row| column.value(row)));
            }
        }
        Ok(EvalMatrix::new(source.columns, source.rows, values))
    }

    #[inline(never)]
    pub(super) fn eval_sequence_family(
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
        let size = |index: usize, pass: &mut EvalPass<'_>| {
            position_from(&scalar(index, Value::Number(1.0), pass)).map(i64::from)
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
        let number_at = |index: usize| start + step * index as f64;
        // The numbers between the first and the last lie between those two.
        if !number_at(0).is_finite() || !number_at(cells - 1).is_finite() {
            return Err(FormulaError::Num);
        }
        if rows <= BLOCK_ROWS {
            let values = (0..cells).map(|index| Value::Number(number_at(index)));
            return Ok(EvalMatrix::new(rows, columns, values.collect()));
        }

        let mut result = CellsBuilder::new(Extent { rows, columns });
        for first in (0..rows).step_by(BLOCK_ROWS) {
            let block = first..rows.min(first + BLOCK_ROWS);
            let count = block.len();
            let column_from = |column: usize| {
                let numbers = block.clone().map(|row| number_at(row * columns + column));
                numbers.map(Value::Number).collect()
            };
            result.push_columns((0..columns).map(column_from).collect(), count);
        }
        Ok(result.finish().into())
    }

    /// The rows or columns TAKE and DROP are asked for; `None` without a count.
    fn cut_count(
        &self,
        argument: Option<&Ast>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Option<i64>> {
        let Some(ast) = argument else {
            return Ok(None);
        };

        // Excel takes a count of any size, `integer_arg` only an `i32`.
        let number = number_from_value(&self.scalar_array_arg(ast, at.sheet, pass, at.depth + 1))?;
        let clamped = number.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
        integer_arg(&Value::Number(clamped.trunc())).map(|requested| Some(i64::from(requested)))
    }

    /// `func` is TAKE or DROP.
    #[inline(never)]
    pub(super) fn eval_cut_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<ValueRows, FormulaError> {
        let cut = Cut::of(func);
        let EvalAt { sheet, depth } = at;
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        if matches!(arguments[0], Ast::Missing) {
            return Err(FormulaError::Value);
        }

        let source = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let row_count = self.cut_count(optional_ast(arguments, 1), at, pass)?;
        let column_count = self.cut_count(optional_ast(arguments, 2), at, pass)?;
        let (source_rows, source_cols) = source.shape();
        let rows = cut.kept(source_rows, row_count)?;
        let columns = cut.kept(source_cols, column_count)?;
        source.validate_copies(2)?;
        let kept = source.span(rows.start, rows.len());
        if columns.len() == source_cols {
            return Ok(kept);
        }

        let kept_columns: Vec<usize> = columns.collect();
        Ok(kept.with_columns(&kept_columns))
    }

    /// The rows or columns that CHOOSEROWS or CHOOSECOLS are asked for. The error
    /// of an entry in a list counts only once those before it are found
    /// (Excel 16.0.20625).
    fn chosen_positions(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Vec<FormulaResult<i32>>> {
        let mut positions = Vec::with_capacity(arguments.len());
        for ast in arguments {
            let one_value = match self.eval_argument(ast, at.deeper(), pass) {
                Argument::Value(value) => value,
                Argument::Reference(cell @ Reference::Range(range)) if is_single_cell(range) => {
                    self.eval_one_cell(&cell, at.depth + 1, pass)
                }
                array @ (Argument::Reference(_) | Argument::References(_) | Argument::Array(_)) => {
                    add_listed_positions(&mut positions, &self.argument_matrix(array, at, pass)?)?;
                    continue;
                }
            };
            positions.push(Ok(chosen_position(&one_value)?));
        }
        Ok(positions)
    }

    #[inline(never)]
    fn eval_choose_axis_family(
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
        let positions = self.chosen_positions(&arguments[1..], at, pass)?;
        let check_output = |source: Extent| {
            let (rows, columns) = if rows_axis {
                (positions.len(), source.columns)
            } else {
                (source.rows, positions.len())
            };
            EvalMatrix::validate_shape(rows, columns, 2, 0)
        };
        self.check_known_size(&arguments[0], sheet, check_output)?;

        let source = self.eval_rows_arg(&arguments[0], sheet, pass, depth + 1)?;
        let dimension = source.extent().items(!rows_axis);
        source.validate_copies(2)?;
        let index_of = |position: FormulaResult<i32>| {
            let signed = position?;
            let distance = usize_from_u32(signed.unsigned_abs());
            let index = if signed > 0 {
                distance - 1
            } else {
                dimension.checked_sub(distance).ok_or(FormulaError::Value)?
            };
            (index < dimension)
                .then_some(index)
                .ok_or(FormulaError::Value)
        };
        let chosen: Vec<usize> = positions
            .into_iter()
            .map(index_of)
            .collect::<FormulaResult<_>>()?;
        if rows_axis {
            let rows: Vec<RowGroup> = chosen.into_iter().map(RowGroup::one).collect();
            return Ok(source.pick(&rows));
        }
        Ok(source.with_columns(&chosen))
    }
}

/// Drops the fraction: -2.5 is the second from the end.
fn chosen_position(value: &Value) -> FormulaResult<i32> {
    let number = number_from_value(value)?;
    let position = integer_arg(&Value::Number(number.trunc()))?;

    (position != 0)
        .then_some(position)
        .ok_or(FormulaError::Value)
}

fn add_listed_positions(
    positions: &mut Vec<FormulaResult<i32>>,
    list: &EvalMatrix,
) -> FormulaResult<()> {
    if list.rows > 1 && list.columns > 1 {
        return Err(FormulaError::Value);
    }
    if positions.len() + list.cell_count() > usize_from_u32(SHEET_ROWS) {
        return Err(FormulaError::Num);
    }

    list.try_each(&mut |value| {
        positions.push(match value {
            Value::Text(_) | Value::Bool(_) => Err(FormulaError::Value),
            Value::Number(_) | Value::Blank | Value::Error(_) => chosen_position(&value),
        });
        Ok(())
    })
}

/// The form an array dispatch returns, each checked against the array byte
/// budget: a matrix for callers that read every value, a spill included, or
/// rows of one base for a row step's argument.
pub(super) trait ArrayResult: Sized {
    /// [`CellStore::eval_array`] for this form.
    fn calculate(
        store: &CellStore,
        ast: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<Self, FormulaError>>;
    fn computed(matrix: EvalMatrix) -> Result<Self, FormulaError>;
    /// The rows a row step kept.
    fn rows(rows: ValueRows) -> Result<Self, FormulaError>;
    /// The array of a LET name or a LAMBDA argument.
    fn shared(matrix: Rc<EvalMatrix>) -> Result<Self, FormulaError>;
    /// `values` of an array constant, `columns` per row.
    fn constant(rows: usize, columns: usize, values: &Rc<[Value]>) -> Result<Self, FormulaError>;
}

impl CellStore {
    #[inline(never)]
    fn calculate_rows_family(
        &self,
        ast: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<ValueRows, FormulaError>> {
        self.calculate_array(ast, at, pass)
    }
}

impl ArrayResult for EvalMatrix {
    fn calculate(
        store: &CellStore,
        ast: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<Self, FormulaError>> {
        // Calculated as rows, so that the dispatch is compiled once.
        let calculated = store.calculate_rows_family(ast, at, pass)?;
        Some(calculated.and_then(Self::rows))
    }
    fn computed(matrix: Self) -> Result<Self, FormulaError> {
        matrix.validate_copies(1)?;
        Ok(matrix)
    }

    fn rows(rows: ValueRows) -> Result<Self, FormulaError> {
        Self::computed(rows.into_matrix())
    }

    fn shared(matrix: Rc<Self>) -> Result<Self, FormulaError> {
        Self::computed(Self::unshared(matrix))
    }

    fn constant(rows: usize, columns: usize, values: &Rc<[Value]>) -> Result<Self, FormulaError> {
        Self::computed(Self::new(rows, columns, values.to_vec()))
    }
}

impl ArrayResult for ValueRows {
    fn calculate(
        store: &CellStore,
        ast: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<Self, FormulaError>> {
        store.calculate_rows_family(ast, at, pass)
    }
    fn computed(matrix: EvalMatrix) -> Result<Self, FormulaError> {
        matrix.validate_copies(1)?;
        Ok(Self::matrix(matrix))
    }

    fn rows(rows: Self) -> Result<Self, FormulaError> {
        rows.validate_copies(1)?;
        Ok(rows)
    }

    /// Nothing is copied or counted, here and for a constant.
    fn shared(matrix: Rc<EvalMatrix>) -> Result<Self, FormulaError> {
        Ok(Self::shared(matrix))
    }

    fn constant(rows: usize, columns: usize, values: &Rc<[Value]>) -> Result<Self, FormulaError> {
        Ok(Self::constant(rows, columns, Rc::clone(values)))
    }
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
        use rustc_hash::FxHasher;
        use std::hash::Hasher;

        let hash = |value: &Value| {
            let mut hasher = FxHasher::default();
            hash_item_value(value, &mut hasher, &mut Vec::new());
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

    /// Rows of whole numbers differ only in the highest bits of their floats.
    /// When these rows shared few hashes, UNIQUE ran into a limit on its
    /// comparisons and gave `#NUM!`.
    #[test]
    fn unique_counts_many_rows_of_few_small_numbers() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 1);
        let codes = "2^MOD(INT(SEQUENCE(130000)/5^SEQUENCE(1,8,0)),5)";
        store.set_formula(sheet, 0, 0, &format!("=ROWS(UNIQUE({codes}))"), 0);
        store.recompute(sheet);

        assert_eq!(number(&store, sheet, 0, 0), 130_000.0);
    }

    /// Rows that share a hash are compared one by one, so ordinary data must
    /// hardly ever share one.
    #[test]
    fn different_rows_of_ordinary_numbers_rarely_share_a_hash() {
        use super::items::hash_item_value;
        use crate::convert::f64_from_usize;
        use crate::types::Value;
        use rustc_hash::{FxHashSet, FxHasher};
        use std::hash::Hasher;

        const ROWS: usize = 20_000;
        const COLUMNS: u32 = 16;
        type Cell = fn(usize, u32) -> f64;
        let kinds: [(&str, Cell); 5] = [
            ("0 and 1", |row, column| f64_from_usize((row >> column) & 1)),
            ("1, 2, 4, 8 and 16", |row, column| {
                f64_from_usize(1 << ((row / 5usize.pow(column)) % 5))
            }),
            ("multiples of 1,000", |row, column| {
                1000.0 * f64_from_usize((row / 5usize.pow(column)) % 5)
            }),
            ("dates in a row", |row, column| {
                45_000.0 + f64_from_usize(row) + f64::from(column)
            }),
            ("prices", |row, column| {
                f64_from_usize(row) / 100.0 + f64::from(column)
            }),
        ];

        let row_hash = |cell: Cell, row| {
            let mut hasher = FxHasher::default();
            for column in 0..COLUMNS {
                let value = Value::Number(cell(row, column));
                hash_item_value(&value, &mut hasher, &mut Vec::new());
            }
            hasher.finish()
        };

        for (kind, cell) in kinds {
            let hashes: FxHashSet<u64> = (0..ROWS).map(|row| row_hash(cell, row)).collect();

            assert!(hashes.len() > ROWS - 100, "{kind}: {} hashes", hashes.len());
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
