//! Functions that take one value, called with an array or a range: Excel runs
//! them once for each element. An argument that takes a range is never lifted.
//! Analysis ToolPak functions lift an array but refuse a range:
//! `EDATE(C1:C2,1)` is one `#VALUE!`, `EDATE(+C1:C2,1)` runs twice.

use std::borrow::Cow;
use std::rc::Rc;

use crate::calc::{value_args, ArrayLiteral, Ast, Func, Shape};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::analysis::lambda::{call_produces_array, parameter_reference};
use super::argument::{Argument, Reference};
use super::array::{ast_produces_array, call_shape, Shapes};
use super::branches::branches_are_lifted;
use super::index::index_selects_whole_axis;
use super::matrix::{add_text_bytes, count_cells_built, range_from_ast, EvalMatrix};
use super::operators::Operand;
use super::range_view::ValueRows;
use super::reference::is_runtime_reference;
use super::shape::SizeBound;
use super::{EvalAt, EvalPass, FORMULA_RECURSION_LIMIT};

/// The first of the two bits that stand for every later argument, one for the
/// even places and one for the odd ones.
const FIRST_REPEATED: usize = u16::BITS as usize - 2;

/// Bit `i` of `positions` is argument `i`; the last two bits repeat, for the up
/// to 255 arguments of SUMIFS. A range in one of `refused_ranges` is `#VALUE!`.
#[derive(Clone, Copy)]
pub(crate) struct ValueArgs {
    positions: u16,
    refused_ranges: u16,
}

impl ValueArgs {
    /// No argument: the function is never lifted.
    pub(crate) const NONE: Self = Self::of(0);
    /// Every argument, however many the call has.
    pub(crate) const ALL: Self = Self::of(u16::MAX);

    const fn of(positions: u16) -> Self {
        Self {
            positions,
            refused_ranges: 0,
        }
    }

    /// Each position is below [`FIRST_REPEATED`].
    pub(crate) const fn at(positions: &[usize]) -> Self {
        let mut bits = 0;
        let mut next = 0;
        while next < positions.len() {
            bits |= 1 << positions[next];
            next += 1;
        }
        Self::of(bits)
    }

    pub(crate) const fn every_second_from(first: usize) -> Self {
        const EVEN_ARGUMENTS: u16 = 0x5555;
        Self::of(EVEN_ARGUMENTS << first)
    }

    /// The same arguments but the one at `index`, which is below
    /// [`FIRST_REPEATED`].
    pub(super) const fn without(self, index: usize) -> Self {
        Self {
            positions: self.positions & !(1 << index),
            refused_ranges: self.refused_ranges & !(1 << index),
        }
    }

    /// The same arguments for an Analysis ToolPak function: a reference to
    /// more than one cell in one of them makes the call `#VALUE!`.
    pub(crate) const fn refusing_ranges(self) -> Self {
        Self {
            positions: self.positions,
            refused_ranges: self.positions,
        }
    }

    /// The same arguments, where a range at `index`, which is below
    /// [`FIRST_REPEATED`], gives one result for each cell.
    pub(super) const fn lifting_ranges_at(self, index: usize) -> Self {
        Self {
            positions: self.positions,
            refused_ranges: self.refused_ranges & !(1 << index),
        }
    }

    pub(super) const fn is_none(self) -> bool {
        self.positions == 0
    }

    /// Whether the argument at `index` takes one value.
    pub(crate) const fn takes(self, index: usize) -> bool {
        self.positions & Self::bit(index) != 0
    }

    const fn refuses_range(self, index: usize) -> bool {
        self.refused_ranges & Self::bit(index) != 0
    }

    const fn bit(index: usize) -> u16 {
        if index < FIRST_REPEATED {
            1 << index
        } else {
            1 << (FIRST_REPEATED + (index & 1))
        }
    }
}

/// Steps one lifted call may take, so that `LARGE(list,SEQUENCE(1048576))`
/// or `SEQUENCE(SEQUENCE(1048576))` ends in `#NUM!` instead of running for
/// hours: one for each cell of the arrays every element reads, and
/// [`BUILT_CELL_STEPS`] for each cell of the arrays the elements build. A
/// VLOOKUP of 20,000 values in a computed table of 20,000 rows fits.
const LIFT_STEP_LIMIT: usize = 1 << 30;
/// Computing one array cell takes up to four times as long as reading one.
const BUILT_CELL_STEPS: usize = 4;

/// Whether a call of `func` with `args` is lifted: an argument that takes
/// one value is an array. Most calls have no array argument, and this
/// answers them inline in the shape check, from the arguments' own checks
/// and without looking `func` up; the conditional-format rules ask it of
/// every nested call in every visible cell. Each argument is checked once.
#[inline]
pub(super) fn lifts(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    arguments
        .iter()
        .position(|argument| ast_produces_array(argument, shapes))
        .is_some_and(|first| array_at_value_arg(func, arguments, first, shapes))
}

/// Whether an argument of `func` that takes one value is an array, given
/// that the argument at `first` is the first array argument. Out of line,
/// so the common case stays small.
#[inline(never)]
fn array_at_value_arg(func: Func, arguments: &[Ast], first: usize, shapes: Shapes<'_>) -> bool {
    let value_args = value_args(func);
    value_args.takes(first)
        || (!value_args.is_none()
            && arguments
                .iter()
                .enumerate()
                .skip(first + 1)
                .any(|(index, argument)| {
                    value_args.takes(index) && ast_produces_array(argument, shapes)
                }))
}

/// The argument that gives the scalar path `value`. Blank and errors have no
/// literal of their own: a one-cell array holds them, and the scalar path
/// reads its one value.
pub(super) fn literal(value: &Value) -> Ast {
    match value {
        Value::Number(number) => Ast::Num(*number),
        Value::Text(text) => Ast::Str(Rc::clone(text)),
        Value::Bool(flag) => Ast::Bool(*flag),
        Value::Blank | Value::Error(_) => Ast::Array(Box::new(ArrayLiteral {
            columns: 1,
            values: Rc::from([value.clone()]),
        })),
    }
}

/// The arguments of the call for the element at `row`, `column`: each lifted
/// argument's element as a literal, every other argument as written. Outside
/// a smaller lifted argument the call gets `#N/A` there, as the operators
/// give, and handles it as it handles any error: GETPIVOTDATA's
/// `"Product",{"A","B","A"}` beside two regions is `#REF!` in the third
/// element (verified in Excel 16.0.20625).
fn element_args(
    arguments: &[Ast],
    operands: &[Option<Operand>],
    row: usize,
    column: usize,
) -> Box<[Ast]> {
    arguments
        .iter()
        .zip(operands)
        .map(|(argument, operand)| match operand {
            Some(lifted) => lifted
                .at(row, column)
                .map_or_else(|| literal(&Value::Error(FormulaError::Na)), literal),
            None => argument.clone(),
        })
        .collect()
}

#[derive(Clone, Copy)]
struct LiftedCall<'a> {
    func: Func,
    args: &'a [Ast],
    sheet: SheetHandle,
    depth: usize,
}

/// The arguments that the calls of all elements share.
struct SharedArguments<'a> {
    /// Every argument as written, except that the array of one that is not
    /// lifted is computed.
    arguments: Cow<'a, [Ast]>,
    /// How many cells these arrays hold.
    cells: usize,
}

impl CellStore {
    /// A lifted `call` as an array, or `None` when no argument that takes
    /// one value is an array. Out of line, like every `*_family` handler, so
    /// neither the check nor the lifted path adds to the evaluator the array
    /// dispatch is inlined into.
    #[inline(never)]
    pub(super) fn eval_lifted_family(
        &self,
        call: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        let Ast::Func(func, arguments, _) = call else {
            return None;
        };
        if !lifts(*func, arguments, pass.shapes(self.name_scope(sheet))) {
            return None;
        }
        let lifted = LiftedCall {
            func: *func,
            args: arguments,
            sheet,
            depth,
        };
        Some(self.eval_lifted(lifted, pass))
    }

    pub(super) fn lifted_bound(
        &self,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
    ) -> SizeBound {
        let value_args = value_args(func);
        let lifted = arguments
            .iter()
            .enumerate()
            .filter(|(index, _)| value_args.takes(*index))
            .map(|(_, argument)| argument);
        let bound = self.broadcast_bound(lifted, sheet);

        // An array function given one value in each of them gives its whole array.
        let can_give_own_array = bound.known().is_none_or(|extent| extent.cells() == 1);
        if can_give_own_array
            && (func == Func::Index
                || returns_array(func, arguments, Shapes::top(self.name_scope(sheet))))
        {
            return SizeBound::UNKNOWN;
        }

        bound
    }

    /// One argument that takes one value, evaluated once for every element:
    /// its array, or its value. An array that fails as a whole is that error
    /// in every element.
    fn lifted_operand(
        &self,
        argument: &Ast,
        refuses_range: bool,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Operand> {
        let EvalAt { sheet, depth } = at;
        let operand = match self.eval_dynamic_array(argument, sheet, pass, depth + 1) {
            Some(Ok(matrix)) => Operand::Array(matrix),
            Some(Err(error)) => Operand::Scalar(Value::Error(error)),
            None => Operand::Scalar(self.eval_ast(argument, sheet, pass, depth + 1)),
        };

        let (rows, columns) = operand.shape();
        if refuses_range && rows * columns > 1 && self.gives_reference(argument, at, pass) {
            return Err(FormulaError::Value);
        }

        Ok(operand)
    }

    /// The lifted call: the arguments that take one value evaluated once and
    /// broadcast to one shape, and the function run once for each element.
    /// An empty argument stays empty, so each call reads its default.
    fn eval_lifted(
        &self,
        call: LiftedCall<'_>,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let LiftedCall {
            func,
            args: arguments,
            sheet,
            depth,
        } = call;
        let value_args = value_args(func);
        let at = EvalAt::new(sheet, depth);
        self.lifted_bound(func, arguments, sheet)
            .refuse_too_large()?;

        let mut operands = Vec::with_capacity(arguments.len());
        let (mut rows, mut columns, mut operand_bytes) = (1, 1, 0_usize);
        for (index, argument) in arguments.iter().enumerate() {
            let lifted = value_args.takes(index) && !matches!(argument, Ast::Missing);
            let operand = lifted
                .then(|| self.lifted_operand(argument, value_args.refuses_range(index), at, pass))
                .transpose()?;
            if let Some(evaluated) = &operand {
                let (operand_rows, operand_cols) = evaluated.shape();
                rows = rows.max(operand_rows);
                columns = columns.max(operand_cols);
                operand_bytes = operand_bytes
                    .checked_add(evaluated.bytes())
                    .ok_or(FormulaError::Num)?;
            }
            operands.push(operand);
        }

        let shared = self.shared_arguments(arguments, &operands, at, pass);
        if (rows, columns) == (1, 1)
            && arguments.iter().zip(&operands).all(|(argument, operand)| {
                !matches!(operand, Some(Operand::Array(_)))
                    || self.gives_one_value(argument, at, pass)
            })
        {
            let element = element_args(&shared.arguments, &operands, 0, 0);
            if returns_array(func, &element, pass.shapes(self.name_scope(sheet))) {
                return self.eval_array_function(func, &element, at, pass);
            }
        }

        let cells = EvalMatrix::validate_shape(rows, columns, 1, operand_bytes)?;
        let mut bytes = operand_bytes + cells * size_of::<Value>();
        let mut values = Vec::with_capacity(cells);
        let positions = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
        let source = self.selected_source(func, &shared.arguments, at, pass);
        let mut steps = 0_usize;
        for (row, column) in positions {
            let element = element_args(&shared.arguments, &operands, row, column);
            let (value, built) = count_cells_built(|| {
                if selects_from_source(func) {
                    let selecting = LiftedCall {
                        args: &element,
                        ..call
                    };
                    self.selected_element(selecting, source.as_ref(), pass)
                } else {
                    self.eval_ast(&Ast::call(func, element), sheet, pass, depth + 1)
                }
            });

            // A call that copies the shared arrays builds nothing new by it.
            let computed = built.saturating_sub(shared.cells);
            steps = steps
                .saturating_add(shared.cells)
                .saturating_add(computed.saturating_mul(BUILT_CELL_STEPS));
            if steps > LIFT_STEP_LIMIT {
                return Err(FormulaError::Num);
            }
            add_text_bytes(&mut bytes, &value)?;
            values.push(value);
        }

        Ok(EvalMatrix::new(rows, columns, values))
    }

    /// The arguments for the call of every element, with the arrays of those
    /// that are not lifted computed.
    fn shared_arguments<'a>(
        &self,
        arguments: &'a [Ast],
        operands: &[Option<Operand>],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> SharedArguments<'a> {
        let mut shared = SharedArguments {
            arguments: Cow::Borrowed(arguments),
            cells: 0,
        };
        for (index, (argument, operand)) in arguments.iter().zip(operands).enumerate() {
            if operand.is_some() {
                continue;
            }

            if let Ast::Array(constant) = argument {
                shared.cells += constant.values.len();
                continue;
            }

            if let Some(matrix) = self.computed_array(argument, at, pass) {
                shared.cells += matrix.values.len();
                shared.arguments.to_mut()[index] = matrix.into_node();
            }
        }

        shared
    }

    /// The array an argument computes, evaluated once instead of in the call
    /// for each element. `None` for a value, a reference, and an array that
    /// fails.
    fn computed_array(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalMatrix> {
        let shapes = pass.shapes(self.name_scope(at.sheet));
        if !ast_produces_array(argument, shapes) || self.gives_reference(argument, at, pass) {
            return None;
        }

        self.eval_dynamic_array(argument, at.sheet, pass, at.depth + 1)?
            .ok()
    }

    /// The reference that TAKE, DROP or TRIMRANGE returns a part of.
    fn selected_source(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Reference> {
        if func == Func::Index || !selects_from_source(func) {
            return None;
        }

        let source = arguments.first()?;
        self.gives_reference(source, at, pass)
            .then(|| self.eval_argument(source, at.deeper(), pass))?
            .into_reference()
            .ok()
    }

    /// One element of a call that [selects](selects_from_source): the first
    /// value of its own result. A reference cannot be an element, so it is
    /// `#VALUE!`, after any error of the call.
    fn selected_element(
        &self,
        call: LiftedCall<'_>,
        source: Option<&Reference>,
        pass: &mut EvalPass<'_>,
    ) -> Value {
        let LiftedCall {
            func,
            args: element,
            sheet,
            depth,
        } = call;
        let at = EvalAt::new(sheet, depth);
        if func == Func::Index {
            return self.eval_index_element(element, at.deeper(), pass);
        }

        let Some(reference) = source else {
            return self
                .eval_array_function(func, element, at, pass)
                .map_or_else(Value::Error, EvalMatrix::into_first);
        };

        match self.selection_of((func, element), reference, at.deeper(), pass) {
            Argument::Value(value) => value,
            Argument::Reference(_) | Argument::Array(_) => Value::Error(FormulaError::Value),
        }
    }

    /// The whole array of a function that [returns one](returns_array).
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other core function returns an array and takes one value"
    )]
    fn eval_array_function(
        &self,
        func: Func,
        element: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let id = match func {
            Func::Sequence => return self.eval_sequence(element, at.sheet, pass, at.depth + 1),
            Func::Take | Func::Drop => {
                return self
                    .eval_cut(func, element, at.deeper(), pass)
                    .map(ValueRows::into_matrix)
            }
            Func::TrimRange => {
                return self.eval_trim_range(element, at.sheet, pass, at.depth + 1);
            }
            Func::Index => {
                return self.eval_index_array(element, at.sheet, pass, at.depth + 1);
            }
            Func::Analysis(id) => id,
            _ => return Err(FormulaError::Value),
        };
        let shapes = pass.shapes(self.name_scope(at.sheet));
        let hooks = super::analysis::array_hooks(id, element, shapes).ok_or(FormulaError::Value)?;
        (hooks.evaluate)(self, id, element, at.deeper(), pass)
    }

    /// Whether one element of `argument` is one value to Excel. A one-cell
    /// reference is, and so is what a function or an operator makes of it; a
    /// one-element array such as `{1}` is an array.
    fn gives_one_value(&self, argument: &Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> bool {
        let shapes = pass.shapes(self.name_scope(at.sheet));
        if at.depth > FORMULA_RECURSION_LIMIT || !ast_produces_array(argument, shapes) {
            return true;
        }
        if self.gives_reference(argument, at, pass) {
            return true;
        }
        let mut one = |inner: &Ast| self.gives_one_value(inner, at.deeper(), pass);
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "every other node is an array or was a value above"
        )]
        match argument {
            Ast::LetSlot { expression, .. } => one(expression),
            Ast::Func(Func::Let, arguments, _) => self
                .with_expanded_let(arguments, at.deeper(), pass, |tree, tree_pass| {
                    self.gives_one_value(&tree, at.deeper(), tree_pass)
                })
                .unwrap_or(false),
            Ast::UnknownFunc(call) => {
                let one_value: Vec<bool> = call.args.iter().skip(1).map(one).collect();
                !call_produces_array(
                    &call.args,
                    &one_value,
                    pass.shapes(self.name_scope(at.sheet)),
                )
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => one(inner),
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => one(left) && one(right),
            Ast::Chain(chain, _) => chain.operands().all(one),
            Ast::Func(
                Func::Transpose
                | Func::If
                | Func::IfError
                | Func::IfNa
                | Func::Ifs
                | Func::Switch
                | Func::Choose,
                arguments,
                _,
            ) => arguments.iter().all(one),
            Ast::Func(func, arguments, _) => {
                let value_args = value_args(*func);
                !value_args.is_none()
                    && !returns_array(*func, arguments, pass.shapes(self.name_scope(at.sheet)))
                    && arguments.iter().enumerate().all(|(index, inner)| {
                        !value_args.takes(index) || self.gives_one_value(inner, at.deeper(), pass)
                    })
            }
            _ => false,
        }
    }

    /// Whether `ast` gives a reference, not an array or a value.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node and function gives an array or a value"
    )]
    fn gives_reference(&self, ast: &Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> bool {
        if range_from_ast(ast, self.name_scope(at.sheet)).is_some() {
            return true;
        }

        if let Ast::Func(
            func @ (Func::If | Func::Ifs | Func::Switch | Func::Choose),
            arguments,
            _,
        ) = ast
        {
            let shapes = pass.shapes(self.name_scope(at.sheet));
            if branches_are_lifted(*func, arguments, shapes) {
                return false;
            }

            return self
                .returned_argument(*func, arguments, at, pass)
                .and_then(Result::ok)
                .is_some_and(|picked| self.gives_reference(picked, at.deeper(), pass));
        }

        if let Ast::Func(func, arguments, _) = ast {
            // A lifted call gives an array of values.
            if selects_from_source(*func)
                && lifts(*func, arguments, pass.shapes(self.name_scope(at.sheet)))
            {
                return false;
            }
        }

        let mut inner = |argument: &Ast| self.gives_reference(argument, at.deeper(), pass);

        match ast {
            Ast::SheetRange(_) => true,
            Ast::LetSlot { expression, .. } => inner(expression),
            Ast::Parameter { .. } => parameter_reference(pass.results.call_frame(), ast).is_some(),
            Ast::UnknownFunc(_) => self.eval_argument(ast, at, pass).into_reference().is_ok(),
            Ast::Func(Func::Let, arguments, _) => self
                .with_expanded_let(arguments, at.deeper(), pass, |tree, tree_pass| {
                    self.gives_reference(&tree, at.deeper(), tree_pass)
                })
                .unwrap_or(false),
            Ast::Func(func, arguments, _) if selects_from_source(*func) => {
                arguments.first().is_some_and(inner)
            }
            Ast::Func(func, ..) => {
                matches!(func, Func::AnchorArray | Func::Intersect | Func::Single)
                    || is_runtime_reference(*func)
            }
            _ => false,
        }
    }
}

/// Whether `func` returns a part of its first argument, which stays a reference
/// when that is one. An element of such a call reads one value of the source,
/// not all of it, except that TRIMRANGE looks for its last values.
const fn selects_from_source(func: Func) -> bool {
    matches!(
        func,
        Func::Index | Func::Take | Func::Drop | Func::TrimRange
    )
}

/// Whether a call of `func` returns an array of its own, not one value: a
/// function that does so without any argument, or a family's array hooks.
fn returns_array(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    if let Func::Analysis(id) = func {
        return super::analysis::array_hooks(id, arguments, shapes).is_some();
    }
    if func == Func::Index {
        return index_selects_whole_axis(arguments);
    }
    call_shape(func, &[]) == Shape::Array
}
