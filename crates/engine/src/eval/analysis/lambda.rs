//! Full-engine lexical functions and bounded array helpers.
//!
//! A LAMBDA's parameters are numbered when its formula is entered
//! ([`resolve_parameters`]): each use becomes an [`Ast::Parameter`] that says
//! how many LAMBDAs out its declaration is and which parameter it is. A call
//! binds its argument values in the pass's [`CallFrame`] and evaluates the
//! LAMBDA's own body; nothing is copied. Each call record links to the call
//! its LAMBDA was created in, so a nested LAMBDA reads its enclosing
//! parameters through those links. No LAMBDA outlives that call: a cell
//! cannot hold one (`#CALC!`), a LET-bound one is called only inside its LET,
//! and a named one has no enclosing parameters.
//!
//! Whether a parameter is an array is a property of the call, so shape
//! checks read it through [`Shapes`]: the frame while a call runs, and the
//! arguments' shapes when a call's own shape is decided before it runs.

use crate::formula_slots::{FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use std::rc::Rc;

use super::super::argument::{Argument, Reference};
use super::super::array::ast_produces_array;
use super::super::matrix::{
    range_from_ast, EvalMatrix, SPILL_MAX_RECOMPUTE_CELLS, UNKNOWN_SIZE_PRECHARGE,
};
use super::super::shape::{ArrayShape, Extent};
use super::super::value::number_from_value;
use super::super::{calc_reason::CalcReason, EvalAt, EvalPass};
use crate::calc::{Ast, Func, LambdaDefinition};
use crate::convert::u32_from_usize;
use crate::eval::CallId;
use crate::families::Module;
use crate::memory::MemoryOwnerStats;
use crate::store::names::{InPlace, NameScope};
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT,
};

mod accumulate;
mod resolve;
mod shape;

use accumulate::{reduce, reduce_produces_array, scan};
pub(crate) use resolve::resolve_parameters;
use resolve::valid_parameters;
pub(crate) use shape::bound;
pub(in crate::eval) use shape::shape;

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    BYCOL,
    BYROW,
    ISOMITTED,
    LAMBDA,
    MAKEARRAY,
    MAP,
    REDUCE,
    SCAN,
}

/// The name of the call that runs a LAMBDA value, `f(2)` or `LAMBDA(x,x)(2)`.
pub(crate) const CALL: &str = "$LAMBDA_CALL";

/// What a hook of this family evaluates: one of its helper functions, or a
/// call of a LAMBDA value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Invocation {
    Helper(Function),
    Call,
}

impl Invocation {
    pub(crate) fn of(id: u16) -> Self {
        Self::Helper(Function::of(id))
    }
}

const PARAMETER_LIMIT: usize = 253;
/// Shape checks of calls nested inside one another.
const CALL_DEPTH_LIMIT: usize = 64;
/// Evaluation levels in all, through the helper and call evaluations nested
/// inside one another, as a recursive LAMBDA makes them: 226 calls of a
/// one-parameter recursion. Excel goes 5,460 calls deep; here the host's
/// stack is the limit, and the bodies that use the most stack per level
/// measured need 53% of Node's and Chromium's at this many levels.
const LAMBDA_LEVEL_LIMIT: usize = 2048;
/// The levels a helper or call evaluation counts for itself, on top of the
/// level it was reached at: its own frames take about as much stack as four
/// expression levels.
const ENTRY_LEVELS: usize = 4;
/// The levels a shape check counts for itself. It has no level to start
/// from, and between two of its calls it runs the body's array functions and
/// shape checks: about ten expression levels of stack, measured with `SORT`.
const SHAPE_LEVELS: usize = 6;
/// The level a call's body starts at: the calls nested inside one another
/// are bounded by [`LAMBDA_LEVEL_LIMIT`] and the stack, not by the levels of
/// one expression.
const BODY_DEPTH: usize = 1;
/// LAMBDA calls under one outermost helper or call.
const CALL_WORK_LIMIT: usize = 2_000_000;
/// The call record of no call: a LAMBDA created outside every call.
const NO_CALL: u32 = u32::MAX;

/// The cells a parameter's value was read from. Excel passes a LAMBDA the
/// reference itself, so SUBTOTAL or OFFSET of the parameter needs them.
pub(crate) type Source = Option<CellRange>;

/// What one parameter holds during a call.
#[derive(Clone)]
pub(crate) enum Slot {
    /// A value every shape check sees as a scalar.
    Value(Value, Source),
    /// A blank or an error: one value to read, but a one-cell array to shape
    /// checks.
    OneCell(Value, Source),
    Array {
        rows: usize,
        columns: usize,
        values: Rc<[Value]>,
        source: Source,
    },
    /// A LAMBDA and the call record it was created in. The definition is
    /// shared with the tree that wrote it, so a closure costs one handle.
    Closure {
        definition: Rc<LambdaDefinition>,
        link: u32,
        let_base: usize,
    },
    /// An argument left out (`ISOMITTED` is TRUE); it reads as a blank.
    Missing,
    /// Shape analysis only: an argument's shape, known without evaluating
    /// it. Its value is not known, so reading it is `#VALUE!`.
    Shaped {
        rows: usize,
        columns: usize,
        is_array: bool,
    },
}

impl Slot {
    /// One value as an argument: blanks and errors are one-cell arrays.
    pub(crate) const fn element(value: Value, source: Source) -> Self {
        match value {
            Value::Blank | Value::Error(_) => Self::OneCell(value, source),
            other @ (Value::Number(_) | Value::Text(_) | Value::Bool(_)) => {
                Self::Value(other, source)
            }
        }
    }

    pub(in crate::eval) fn array(mut matrix: EvalMatrix, source: Source) -> Self {
        Self::Array {
            rows: matrix.rows,
            columns: matrix.columns,
            values: std::mem::take(&mut matrix.values).into(),
            source,
        }
    }
}

#[derive(Clone, Copy)]
struct CallRecord {
    id: CallId,
    base: u32,
    link: u32,
    /// Where the caller's LET slots start, to return to.
    caller_let_base: usize,
}

/// The parameter values of the calls in progress in one pass, and the call
/// budget of the outermost helper.
#[derive(Default)]
pub(crate) struct CallFrame {
    calls: Vec<CallRecord>,
    slots: Vec<Slot>,
    last_id: CallId,
    /// Helper and call evaluations in progress.
    nesting: usize,
    /// Calls made since the outermost of them began.
    work: usize,
    /// The evaluation levels the helper and call evaluations in progress
    /// were reached at, summed: a call's body starts again at
    /// [`BODY_DEPTH`], so this is how deep the evaluation is.
    levels: usize,
    /// The stack's address where the outermost of them began.
    stack_base: usize,
}

impl CallFrame {
    fn top(&self) -> u32 {
        self.calls
            .len()
            .checked_sub(1)
            .map_or(NO_CALL, |top| top as u32)
    }

    /// The slot of parameter `index` declared `depth` LAMBDAs out from the
    /// call `from`.
    fn slot_from(&self, from: u32, depth: u16, index: u16) -> Option<&Slot> {
        let mut call = *self.calls.get(from as usize)?;
        for _ in 0..depth {
            call = *self.calls.get(call.link as usize)?;
        }
        self.slots.get(call.base as usize + usize::from(index))
    }

    pub(crate) fn slot(&self, depth: u16, index: u16) -> Option<&Slot> {
        self.slot_from(self.top(), depth, index)
    }

    /// Starts a call record over `slots`, which it takes and leaves empty.
    fn push(&mut self, link: u32, caller_let_base: usize, slots: &mut Vec<Slot>) {
        let base = self.slots.len() as u32;
        self.last_id = self.last_id.next();
        self.calls.push(CallRecord {
            id: self.last_id,
            base,
            link,
            caller_let_base,
        });
        self.slots.append(slots);
    }

    /// Ends the last call and returns where its caller's LET slots start.
    fn pop(&mut self) -> usize {
        let Some(call) = self.calls.pop() else {
            return 0;
        };
        self.slots.truncate(call.base as usize);
        call.caller_let_base
    }

    /// The call `lambdas` LAMBDAs out from the last one, or no call.
    pub(crate) fn enclosing_call(&self, lambdas: u16) -> CallId {
        let mut call = self.top();
        for _ in 0..lambdas {
            call = self.record(call).map_or(NO_CALL, |record| record.link);
        }
        self.record(call)
            .map(|record| record.id)
            .unwrap_or_default()
    }

    fn record(&self, call: u32) -> Option<&CallRecord> {
        self.calls.get(call as usize)
    }

    /// Ids grow from each call to the calls inside it.
    pub(crate) fn is_running(&self, call: CallId) -> bool {
        self.calls
            .binary_search_by_key(&call, |record| record.id)
            .is_ok()
    }

    /// Enters a helper or call evaluation reached at evaluation level
    /// `depth`; the outermost one starts a new work budget. [`Self::exit`]
    /// takes the same `depth`.
    fn enter(&mut self, depth: usize) -> Result<(), FormulaError> {
        let levels = self.levels + depth + ENTRY_LEVELS;
        if levels > LAMBDA_LEVEL_LIMIT || self.work >= CALL_WORK_LIMIT {
            return Err(FormulaError::Num);
        }
        if self.nesting == 0 {
            self.work = 0;
            self.stack_base = crate::stack::address();
        }
        if crate::stack::low(self.stack_base) {
            return Err(FormulaError::Num);
        }
        self.nesting += 1;
        self.levels = levels;
        Ok(())
    }

    /// Whether a helper or call evaluation is in progress with too little
    /// stack left to go deeper.
    #[inline(always)]
    pub(in crate::eval) fn stack_low(&self) -> bool {
        self.nesting > 0 && crate::stack::low(self.stack_base)
    }

    const fn exit(&mut self, depth: usize) {
        self.levels -= depth + ENTRY_LEVELS;
        self.nesting -= 1;
        if self.nesting == 0 {
            self.work = 0;
        }
    }

    const fn charge(&mut self) -> Result<(), FormulaError> {
        self.work += 1;
        if self.work > CALL_WORK_LIMIT {
            Err(FormulaError::Num)
        } else {
            Ok(())
        }
    }

    pub(crate) const fn add_memory_stats(&self, stats: &mut MemoryOwnerStats) {
        stats.add_vec::<CallRecord>(self.calls.len(), self.calls.capacity());
        stats.add_vec::<Slot>(self.slots.len(), self.slots.capacity());
    }
}

/// What shape checks know about parameters: the frame of the calls in
/// progress, the argument shapes of calls whose shape is being decided, and
/// the defined names the checked formula reads.
#[derive(Clone, Copy)]
pub(crate) struct Shapes<'a> {
    frame: Option<&'a CallFrame>,
    /// The call record parameters resolve from; [`NO_CALL`] for the top.
    call: u32,
    scope: Option<&'a ShapeScope<'a>>,
    /// Calls whose shape is being decided, nested.
    nesting: usize,
    names: NameScope<'a>,
}

/// The argument shapes of one call whose shape is being decided.
pub(crate) struct ShapeScope<'a> {
    kinds: &'a [Kind<'a>],
    /// Where the called LAMBDA was created.
    outer: Shapes<'a>,
    callee: &'a LambdaDefinition,
    /// The call whose body holds this call, while its shape is decided.
    caller: Option<&'a Self>,
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    Scalar,
    Array,
    Closure(&'a LambdaDefinition, Shapes<'a>),
}

impl<'a> Shapes<'a> {
    /// No parameters are bound: a formula's own shape, outside every call,
    /// reading its defined names through `names`.
    pub(crate) const fn top(names: NameScope<'a>) -> Self {
        Self::of(None, names)
    }

    pub(crate) const fn of(frame: Option<&'a CallFrame>, names: NameScope<'a>) -> Self {
        Shapes {
            frame,
            call: NO_CALL,
            scope: None,
            nesting: 0,
            names,
        }
    }

    pub(crate) const fn names(self) -> NameScope<'a> {
        self.names
    }

    fn kind(self, depth: u16, index: u16) -> Option<Kind<'a>> {
        if let Some(scope) = self.scope {
            return match depth.checked_sub(1) {
                None => scope.kinds.get(usize::from(index)).copied(),
                Some(outer) => scope.outer.kind(outer, index),
            };
        }
        let frame = self.frame?;
        let from = if self.call == NO_CALL {
            frame.top()
        } else {
            self.call
        };
        Some(match frame.slot_from(from, depth, index)? {
            Slot::Value(..)
            | Slot::Missing
            | Slot::Shaped {
                is_array: false, ..
            } => Kind::Scalar,
            Slot::Shaped { is_array: true, .. } | Slot::OneCell(..) | Slot::Array { .. } => {
                Kind::Array
            }
            Slot::Closure {
                definition, link, ..
            } => Kind::Closure(
                definition,
                Shapes {
                    frame: Some(frame),
                    call: *link,
                    scope: None,
                    nesting: self.nesting,
                    names: self.names,
                },
            ),
        })
    }

    /// Whether parameter `index`, declared `depth` LAMBDAs out, is an array.
    /// A parameter nothing binds is taken as one, so its formula still
    /// decides its shape when it runs.
    pub(crate) fn parameter_is_array(self, depth: u16, index: u16) -> bool {
        !matches!(
            self.kind(depth, index),
            Some(Kind::Scalar | Kind::Closure(..))
        )
    }

    /// The LAMBDA `function` calls and the shapes it was created in.
    fn callee(self, function: &'a Ast) -> Option<(&'a LambdaDefinition, Self)> {
        if let Ast::Parameter { depth, index, .. } = function {
            match self.kind(*depth, *index)? {
                Kind::Closure(definition, created) => Some((definition, created)),
                Kind::Scalar | Kind::Array => None,
            }
        } else {
            definition(function, self.names)
                .ok()
                .map(|shared| (&**shared, self))
        }
    }

    fn argument_kind(self, argument: &'a Ast) -> Kind<'a> {
        if let Ast::Parameter { depth, index, .. } = argument {
            if let Some(kind @ Kind::Closure(..)) = self.kind(*depth, *index) {
                return kind;
            }
        }
        if let Ok(shared) = definition(argument, self.names) {
            return Kind::Closure(shared, self);
        }
        if ast_produces_array(argument, self) {
            Kind::Array
        } else {
            Kind::Scalar
        }
    }
}

/// The LAMBDA `expression` is: one written in place, or one a LET binding or
/// a defined name holds, read through `names`.
fn definition<'a>(
    expression: &'a Ast,
    names: NameScope<'a>,
) -> Result<&'a Rc<LambdaDefinition>, FormulaError> {
    if let Ast::Lambda(definition) = names.bound_value(expression) {
        Ok(definition)
    } else {
        Err(FormulaError::Value)
    }
}

pub(crate) fn parameter_count(
    expression: &Ast,
    names: NameScope<'_>,
) -> Result<usize, FormulaError> {
    definition(expression, names).map(|shared| shared.parameters.len())
}

/// The cells a parameter use was bound to, when its argument was a
/// reference; `None` for any other argument or outside a call.
pub(in crate::eval) fn parameter_reference(
    frame: Option<&CallFrame>,
    argument: &Ast,
) -> Option<CellRange> {
    let Ast::Parameter { depth, index, .. } = argument else {
        return None;
    };
    match frame?.slot(*depth, *index)? {
        Slot::Value(_, source) | Slot::OneCell(_, source) | Slot::Array { source, .. } => *source,
        Slot::Closure { .. } | Slot::Missing | Slot::Shaped { .. } => None,
    }
}

pub(crate) fn parameter_value(frame: Option<&CallFrame>, depth: u16, index: u16) -> Value {
    match frame.and_then(|active| active.slot(depth, index)) {
        Some(Slot::Value(value, _) | Slot::OneCell(value, _)) => value.clone(),
        Some(Slot::Array { values, .. }) => values.first().cloned().unwrap_or(Value::Blank),
        Some(Slot::Missing) => Value::Blank,
        // Shape analysis binds shapes only; it never reads a value.
        Some(Slot::Shaped { .. }) => Value::Error(FormulaError::Value),
        // A LAMBDA is not a value, as `=LAMBDA(x,x)` is not.
        Some(Slot::Closure { .. }) => Value::Error(CalcReason::Lambda.error()),
        None => Value::Error(FormulaError::Name),
    }
}

/// Takes one value of an array argument; an error stops the reading.
pub(in crate::eval) type ReadValue<'a> = dyn FnMut(Value) -> Result<(), FormulaError> + 'a;

/// Calls `read` with each value of an array or one-cell
/// parameter in row-major order, without copying the array, and returns
/// its shape. `None` when `argument` is not such a parameter.
pub(in crate::eval) fn read_parameter_values(
    frame: Option<&CallFrame>,
    argument: &Ast,
    read: &mut ReadValue<'_>,
) -> Option<FormulaResult<Extent>> {
    let Ast::Parameter { depth, index, .. } = argument else {
        return None;
    };
    let slot = frame?.slot(*depth, *index)?;
    let shape = parameter_slot_shape(slot)?;
    Some(read_slot_values(slot, read).map(|()| shape))
}

/// Calls `read` with each value of an array-like slot in row-major order.
/// A scalar, missing, closure or shape-only slot is `#VALUE!`.
fn read_slot_values(slot: &Slot, read: &mut ReadValue<'_>) -> Result<(), FormulaError> {
    match slot {
        Slot::OneCell(value, _) => read(value.clone()),
        Slot::Array { values, .. } => values.iter().try_for_each(|value| read(value.clone())),
        Slot::Value(..) | Slot::Missing | Slot::Closure { .. } | Slot::Shaped { .. } => {
            Err(FormulaError::Value)
        }
    }
}

/// The values of an array or one-cell parameter.
pub(in crate::eval) fn parameter_matrix(
    frame: Option<&CallFrame>,
    depth: u16,
    index: u16,
) -> Option<EvalMatrix> {
    let slot = frame?.slot(depth, index)?;
    let Extent { rows, columns } = parameter_slot_shape(slot)?;
    let mut values = Vec::with_capacity(rows * columns);
    read_slot_values(slot, &mut |value| {
        values.push(value);
        Ok(())
    })
    .ok()?;
    Some(EvalMatrix::new(rows, columns, values))
}

/// The shape of an array or one-cell parameter.
pub(in crate::eval) fn parameter_shape(
    frame: Option<&CallFrame>,
    depth: u16,
    index: u16,
) -> Option<Extent> {
    parameter_slot_shape(frame?.slot(depth, index)?)
}

const fn parameter_slot_shape(slot: &Slot) -> Option<Extent> {
    match slot {
        Slot::OneCell(..) => Some(Extent::CELL),
        Slot::Array { rows, columns, .. }
        | Slot::Shaped {
            rows,
            columns,
            is_array: true,
        } => Some(Extent {
            rows: *rows,
            columns: *columns,
        }),
        Slot::Value(..) | Slot::Missing | Slot::Closure { .. } | Slot::Shaped { .. } => None,
    }
}

pub(crate) fn produces_array(
    invocation: Invocation,
    arguments: &[Ast],
    shapes: Shapes<'_>,
) -> bool {
    match invocation {
        Invocation::Helper(
            Function::MAP
            | Function::SCAN
            | Function::BYROW
            | Function::BYCOL
            | Function::MAKEARRAY,
        ) => true,
        Invocation::Call => call_produces_array(arguments, &[], shapes),
        Invocation::Helper(Function::REDUCE) => reduce_produces_array(arguments, shapes),
        Invocation::Helper(Function::ISOMITTED | Function::LAMBDA) => false,
    }
}

/// Whether a call's body produces an array with these arguments: each
/// parameter is an array exactly when its argument is and `one_value` doesn't
/// say otherwise.
pub(in crate::eval) fn call_produces_array<'a>(
    arguments: &'a [Ast],
    one_value: &[bool],
    shapes: Shapes<'a>,
) -> bool {
    if shapes.nesting >= CALL_DEPTH_LIMIT {
        return false;
    }
    let Some((function, supplied)) = arguments.split_first() else {
        return false;
    };
    let Some((callee, created)) = shapes.callee(function) else {
        return false;
    };
    // A LAMBDA whose shape is being decided further out calls itself here.
    // Its result has the shape its other paths give, so the call adds
    // nothing; checking it again would double the work for every call in
    // the body, at each level, up to the depth limit.
    let mut deciding = shapes.scope;
    while let Some(scope) = deciding {
        if std::ptr::eq(scope.callee, callee) {
            return false;
        }
        deciding = scope.caller;
    }
    if callee.parameters.len() != supplied.len() {
        return false;
    }
    let kinds: Vec<Kind<'a>> = supplied
        .iter()
        .enumerate()
        .map(|(index, argument)| {
            if matches!(argument, Ast::Missing) || one_value.get(index) == Some(&true) {
                Kind::Scalar
            } else {
                shapes.argument_kind(argument)
            }
        })
        .collect();
    body_produces_array(callee, created, &kinds, shapes)
}

/// Whether `callee`'s body produces an array with parameters of `kinds`.
fn body_produces_array<'a>(
    callee: &'a LambdaDefinition,
    created: Shapes<'a>,
    kinds: &[Kind<'a>],
    shapes: Shapes<'a>,
) -> bool {
    let scope = ShapeScope {
        kinds,
        outer: created,
        callee,
        caller: shapes.scope,
    };
    ast_produces_array(
        &callee.body,
        Shapes {
            frame: shapes.frame,
            call: shapes.call,
            scope: Some(&scope),
            nesting: shapes.nesting + 1,
            names: shapes.names,
        },
    )
}

/// The LAMBDA a call runs and the call record it was created in.
struct Callee {
    definition: Rc<LambdaDefinition>,
    link: u32,
    /// Where the slots of the LET that wrote the LAMBDA start.
    let_base: usize,
}

struct HelperSource {
    matrix: EvalMatrix,
    range: Source,
}

impl HelperSource {
    fn element(&self, index: usize) -> Slot {
        let source = self.range.map(|range| {
            let row = range.row_start + u32_from_usize(index.div_euclid(self.matrix.columns));
            let column = range.col_start + u32_from_usize(index.rem_euclid(self.matrix.columns));
            CellRange::new(range.sheet, row, column, row, column)
        });

        Slot::element(self.matrix.values[index].clone(), source)
    }

    fn element_at(&self, row: usize, column: usize) -> Option<Slot> {
        let is_inside = row < self.matrix.rows && column < self.matrix.columns;
        is_inside.then(|| self.element(row * self.matrix.columns + column))
    }
}

pub(in crate::eval) struct Context<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    /// Depth of the function call; its arguments evaluate one level deeper.
    depth: usize,
}

impl<'a, 'p> Context<'a, 'p> {
    /// The store, sheet and pass in which a grouping invokes its function.
    pub(in crate::eval) const fn new(
        store: &'a CellStore,
        sheet: SheetHandle,
        pass: &'a mut EvalPass<'p>,
        depth: usize,
    ) -> Self {
        Self {
            store,
            sheet,
            pass,
            depth,
        }
    }

    const fn names(&self) -> NameScope<'a> {
        self.store.name_scope(self.sheet)
    }

    fn shapes(&self) -> Shapes<'_> {
        Shapes::of(self.pass.results.call_frame(), self.names())
    }

    /// The LAMBDA `expression` is, as [`definition`] finds it; a defined
    /// name's LAMBDA is placed for the formula's cell first, as its
    /// evaluation reads it.
    fn lambda(&self, expression: &Ast) -> Option<Rc<LambdaDefinition>> {
        let names = self.names();
        let Ast::DefinedName(id, _) = expression else {
            return definition(expression, names).ok().cloned();
        };
        // A formula read in place holds no LAMBDA when it is shifted: a
        // name's LAMBDA is always placed in a copy.
        let read;
        let formula = match names.in_place(*id) {
            Some(InPlace::Formula(formula) | InPlace::Shifted(formula, _)) => formula,
            Some(InPlace::Range(_)) => return None,
            None => {
                read = names.read(*id);
                read.formula()?
            }
        };
        definition(formula, names).ok().cloned()
    }

    fn slot(&self, depth: u16, index: u16) -> Option<&Slot> {
        self.pass.results.call_frame()?.slot(depth, index)
    }

    fn top(&self) -> u32 {
        self.pass
            .results
            .call_frame()
            .map_or(NO_CALL, CallFrame::top)
    }

    fn scalar(&mut self, expression: &Ast) -> Value {
        self.store
            .eval_ast(expression, self.sheet, self.pass, self.depth + 1)
    }

    fn body_scalar(&mut self, body: &Ast) -> Value {
        self.store.eval_ast(body, self.sheet, self.pass, BODY_DEPTH)
    }

    fn body_matrix(&mut self, body: &Ast) -> Result<EvalMatrix, FormulaError> {
        self.store
            .eval_matrix_arg(body, self.sheet, self.pass, BODY_DEPTH)
    }

    fn matrix(&mut self, expression: &Ast) -> Result<EvalMatrix, FormulaError> {
        self.store
            .eval_matrix_arg(expression, self.sheet, self.pass, self.depth + 1)
    }

    /// A computed error ends the helper; an error in a cell is an element.
    fn source(&mut self, expression: &Ast) -> Result<HelperSource, FormulaError> {
        let at = EvalAt::new(self.sheet, self.depth + 1);
        let evaluated = self.store.eval_argument(expression, at, self.pass);
        let one_value = |value| HelperSource {
            matrix: EvalMatrix::new(1, 1, vec![value]),
            range: None,
        };

        match evaluated {
            Argument::Reference(reference) => {
                let &[range] = reference.areas() else {
                    return Err(FormulaError::Value);
                };

                Ok(HelperSource {
                    matrix: self
                        .store
                        .eval_range_matrix(range, self.pass, self.depth + 1)?,
                    range: Some(range),
                })
            }
            Argument::Array(matrix) => Ok(HelperSource {
                matrix,
                range: None,
            }),
            Argument::Value(Value::Error(error)) => Err(error),
            Argument::Value(value) => Ok(one_value(value)),
        }
    }

    fn dimension(&mut self, expression: &Ast) -> Result<usize, FormulaError> {
        let number = number_from_value(&self.scalar(expression))?;
        if !number.is_finite() || number < 1.0 || number.fract() != 0.0 {
            return Err(FormulaError::Value);
        }
        Ok(number as usize)
    }

    fn is_omitted(&self, argument: &Ast) -> bool {
        matches!(argument, Ast::Missing)
            || matches!(argument, Ast::Parameter { depth, index, .. }
                if matches!(self.slot(*depth, *index), Some(Slot::Missing)))
    }

    /// The LAMBDA `function` names: one written in place, one a name or a
    /// LET binding holds, or one a parameter holds.
    fn callee(&self, function: &Ast) -> Result<Callee, FormulaError> {
        if let Ast::Parameter { depth, index, .. } = function {
            let Some(Slot::Closure {
                definition,
                link,
                let_base,
            }) = self.slot(*depth, *index)
            else {
                return Err(FormulaError::Value);
            };
            return Ok(Callee {
                definition: Rc::clone(definition),
                link: *link,
                let_base: *let_base,
            });
        }
        Ok(Callee {
            definition: self.lambda(function).ok_or(FormulaError::Value)?,
            link: self.top(),
            let_base: self.pass.results.let_base(),
        })
    }

    /// An argument's value as a parameter, evaluated in the caller's call.
    fn bind(&mut self, argument: &Ast) -> Result<Slot, FormulaError> {
        if matches!(argument, Ast::Missing) {
            return Ok(Slot::Missing);
        }
        if let Ast::Parameter { depth, index, .. } = argument {
            if let Some(closure @ Slot::Closure { .. }) = self.slot(*depth, *index) {
                return Ok(closure.clone());
            }
        }
        // Only a LAMBDA, a LET binding or a defined name can stand for one.
        let may_be_lambda = matches!(
            argument,
            Ast::Lambda(_) | Ast::LetSlot { .. } | Ast::DefinedName(..)
        );
        if let Some(shared) = may_be_lambda.then(|| self.lambda(argument)).flatten() {
            return Ok(Slot::Closure {
                definition: shared,
                link: self.top(),
                let_base: self.pass.results.let_base(),
            });
        }
        let is_array = ast_produces_array(argument, self.shapes());
        let at = EvalAt::new(self.sheet, self.depth + 1);
        Ok(match self.store.eval_argument(argument, at, self.pass) {
            Argument::Reference(reference) => {
                let source = match reference {
                    Reference::Range(range) => range,
                    Reference::Union(_) => return Err(FormulaError::Value),
                };

                if is_array {
                    let depth = self.depth + 1;
                    let cells = self.store.eval_range_matrix(source, self.pass, depth)?;
                    Slot::array(cells, Some(source))
                } else {
                    let value = self
                        .store
                        .eval_one_cell(&reference, self.depth + 2, self.pass);
                    Slot::element(value, Some(source))
                }
            }
            Argument::Array(matrix) => Slot::array(matrix, None),
            Argument::Value(Value::Error(error)) if is_array => return Err(error),
            // The body was shaped for an array here.
            Argument::Value(value) if is_array => {
                Slot::array(EvalMatrix::new(1, 1, vec![value]), None)
            }
            // The body can handle an error: `LAMBDA(x,IFERROR(x,0))(1/0)` is 0.
            Argument::Value(value) => Slot::element(value, None),
        })
    }

    /// Starts a call of `callee` with `slots` bound to its parameters; the
    /// caller evaluates the body and then calls [`Context::leave_call`].
    /// `slots` is left empty, so a helper reuses it for its next element.
    fn enter_call(&mut self, callee: &Callee, slots: &mut Vec<Slot>) -> Result<(), FormulaError> {
        // A result preview counts calls, not the nodes each call evaluates.
        if let Err(error) = super::super::preview_limits::work(1) {
            slots.clear();
            return Err(error);
        }
        let frame = self.pass.results.call_frame_mut();
        if let Err(error) = frame.charge() {
            slots.clear();
            return Err(error);
        }
        self.push_call(callee.link, slots);
        self.move_let_base(callee.let_base);
        Ok(())
    }

    fn leave_call(&mut self) {
        let caller_let_base = self.pass.results.call_frame_mut().pop();
        self.move_let_base(caller_let_base);
    }

    fn push_call(&mut self, link: u32, slots: &mut Vec<Slot>) {
        let let_base = self.pass.results.let_base();
        self.pass
            .results
            .call_frame_mut()
            .push(link, let_base, slots);
    }

    fn move_let_base(&mut self, base: usize) {
        if let Some(frame) = self.pass.results.existing_let_frame_mut() {
            frame.move_expanded_base(base);
        }
    }

    /// Starts `LAMBDA(…)(…)`, a named LAMBDA's call or a call of a
    /// parameter, with the function first: binds its arguments in the
    /// caller's call and enters the call.
    fn enter_arguments(&mut self, arguments: &[Ast]) -> Result<Callee, FormulaError> {
        let (function, supplied) = arguments.split_first().ok_or(FormulaError::Value)?;
        let callee = self.callee(function)?;
        if callee.definition.parameters.len() != supplied.len() {
            return Err(FormulaError::Value);
        }
        let mut slots = supplied
            .iter()
            .map(|argument| self.bind(argument))
            .collect::<Result<Vec<_>, _>>()?;
        self.enter_call(&callee, &mut slots)?;
        Ok(callee)
    }

    fn call_value(&mut self, arguments: &[Ast]) -> Result<Value, FormulaError> {
        let callee = self.enter_arguments(arguments)?;
        let value = self.body_scalar(&callee.definition.body);
        self.leave_call();
        Ok(value)
    }

    fn call_matrix(&mut self, arguments: &[Ast]) -> Result<EvalMatrix, FormulaError> {
        let callee = self.enter_arguments(arguments)?;
        let matrix = self.body_matrix(&callee.definition.body);
        self.leave_call();
        matrix
    }

    /// A helper's call of its function with one element's values.
    fn invoke(&mut self, callee: &Callee, slots: &mut Vec<Slot>) -> Result<Value, FormulaError> {
        if callee.definition.parameters.len() != slots.len() {
            slots.clear();
            return Err(FormulaError::Value);
        }
        self.enter_call(callee, slots)?;
        let value = self.single_value(&callee.definition.body);
        self.leave_call();
        value
    }

    /// An error is the element's value; `Err` ends the whole helper.
    fn single_value(&mut self, body: &Ast) -> Result<Value, FormulaError> {
        if !ast_produces_array(body, self.shapes()) {
            return Ok(self.body_scalar(body));
        }

        match self.body_matrix(body) {
            Ok(matrix) if matrix.values.len() == 1 => Ok(matrix.into_first()),
            Ok(_) => Err(CalcReason::NestedArray.error()),
            Err(error) => Ok(Value::Error(error)),
        }
    }
}

pub(in crate::eval) type EvalBody<'a> = dyn FnMut(&Ast, EvalAt, &mut EvalPass<'_>) -> Argument + 'a;

/// It stays in the primary module for the reason [`evaluate_call_family`] gives.
#[inline(never)]
pub(in crate::eval) fn call_argument(
    store: &CellStore,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
    eval_body: &mut EvalBody<'_>,
) -> Argument {
    if let Err(error) = pass.results.call_frame_mut().enter(at.depth) {
        return Argument::error(error);
    }

    let mut context = Context {
        store,
        sheet: at.sheet,
        pass,
        depth: at.depth,
    };
    let result = match context.enter_arguments(arguments) {
        Ok(callee) => {
            let body_at = EvalAt::new(at.sheet, BODY_DEPTH);
            let evaluated = eval_body(&callee.definition.body, body_at, context.pass);
            context.leave_call();
            evaluated
        }
        Err(error) => Argument::error(error),
    };

    context.pass.results.call_frame_mut().exit(at.depth);
    result
}

/// Evaluates a LAMBDA call or helper. A helper gives `#GETTING_DATA` while the
/// lambda family is not resident; a call runs in the primary module.
pub(crate) fn evaluate(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let Invocation::Helper(helper) = invocation else {
        return evaluate_call_family(store, arguments, at, pass);
    };
    if !crate::families::is_resident(Module::Lambda) {
        return Value::Error(FormulaError::Loading);
    }
    evaluate_family(store, helper, arguments, at, pass)
}

/// [`evaluate`]'s call of a LAMBDA value, such as a named LAMBDA's call in
/// every row. It stays in the primary module, with the binding and call code
/// it reaches: from the lambda family, each call made nine calls back into the
/// primary module (the body's and arguments' evaluation, the name lookups and
/// the slots' allocation), which cost a named LAMBDA's call about 12% more
/// instructions. The suffix keeps it out of line.
#[inline(never)]
fn evaluate_call_family(
    store: &CellStore,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    if let Err(error) = pass.results.call_frame_mut().enter(at.depth) {
        return Value::Error(error);
    }
    let mut context = Context {
        store,
        sheet: at.sheet,
        pass,
        depth: at.depth,
    };
    let result = context.call_value(arguments);
    context.pass.results.call_frame_mut().exit(at.depth);
    result.unwrap_or_else(Value::Error)
}

/// [`evaluate`]'s helpers once the family is resident; the suffix keeps it
/// out of line.
#[inline(never)]
fn evaluate_family(
    store: &CellStore,
    helper: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    if let Err(error) = pass.results.call_frame_mut().enter(at.depth) {
        return Value::Error(error);
    }
    let mut context = Context {
        store,
        sheet: at.sheet,
        pass,
        depth: at.depth,
    };
    let result = match helper {
        Function::LAMBDA => match arguments.split_last() {
            Some((_, names)) if valid_parameters(names) => Err(CalcReason::Lambda.error()),
            _ => Err(FormulaError::Value),
        },
        Function::ISOMITTED if arguments.len() == 1 => {
            Ok(Value::Bool(context.is_omitted(&arguments[0])))
        }
        Function::ISOMITTED => Err(FormulaError::Value),
        Function::REDUCE => reduce(&mut context, arguments).map(EvalMatrix::into_first),
        Function::BYCOL
        | Function::BYROW
        | Function::MAKEARRAY
        | Function::MAP
        | Function::SCAN => {
            evaluate_with_context(&mut context, Invocation::Helper(helper), arguments)
                .map(EvalMatrix::into_first)
        }
    };
    context.pass.results.call_frame_mut().exit(at.depth);
    result.unwrap_or_else(Value::Error)
}

/// Evaluates a LAMBDA call as an array; `#GETTING_DATA` while the lambda family
/// is not resident.
pub(in crate::eval) fn evaluate_matrix(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    if !crate::families::is_resident(Module::Lambda) {
        return Err(FormulaError::Loading);
    }
    evaluate_matrix_family(store, invocation, arguments, at, pass)
}

/// [`evaluate_matrix`] once the family is resident; the suffix keeps it out
/// of line.
#[inline(never)]
fn evaluate_matrix_family(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    if at.depth > FORMULA_RECURSION_LIMIT {
        return Err(FormulaError::Num);
    }
    pass.results.call_frame_mut().enter(at.depth)?;
    let mut context = Context {
        store,
        sheet: at.sheet,
        pass,
        depth: at.depth,
    };
    let result = evaluate_with_context(&mut context, invocation, arguments);
    context.pass.results.call_frame_mut().exit(at.depth);
    result
}

fn evaluate_with_context(
    context: &mut Context<'_, '_>,
    invocation: Invocation,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    match invocation {
        Invocation::Call => context.call_matrix(arguments),
        Invocation::Helper(Function::SCAN) => scan(context, arguments),
        Invocation::Helper(Function::REDUCE) => reduce(context, arguments),
        Invocation::Helper(Function::MAKEARRAY) => make_array(context, arguments),
        Invocation::Helper(Function::MAP) => map(context, arguments),
        Invocation::Helper(helper @ (Function::BYROW | Function::BYCOL)) => {
            by_line(context, arguments, helper == Function::BYROW)
        }
        Invocation::Helper(Function::ISOMITTED | Function::LAMBDA) => Err(FormulaError::Value),
    }
}

/// MAKEARRAY(rows, cols, lambda): the lambda at each 1-based row and column.
fn make_array(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    if arguments.len() != 3 {
        return Err(FormulaError::Value);
    }
    let rows = context.dimension(&arguments[0])?;
    let columns = context.dimension(&arguments[1])?;
    let cells = EvalMatrix::validate_shape(rows, columns, 1, 0)?;
    let callee = context.callee(&arguments[2])?;
    let mut values = Vec::with_capacity(cells);
    let mut slots = Vec::with_capacity(2);
    for row in 1..=rows {
        for column in 1..=columns {
            slots.push(Slot::Value(Value::number(row as f64), None));
            slots.push(Slot::Value(Value::number(column as f64), None));
            values.push(context.invoke(&callee, &mut slots)?);
        }
    }
    Ok(EvalMatrix::new(rows, columns, values))
}

const fn is_written_value(source: &Ast) -> bool {
    matches!(
        source,
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Error(_)
    )
}

const fn is_calculated_value(source: &Ast) -> bool {
    matches!(
        source,
        Ast::Bin(..) | Ast::Cmp(..) | Ast::Neg(..) | Ast::Percent(..)
    )
}

/// A position that one array lacks is `#N/A`. After the first source, a lone
/// value is `#VALUE!`, but a cell or a one-cell array is an array.
fn map(context: &mut Context<'_, '_>, arguments: &[Ast]) -> Result<EvalMatrix, FormulaError> {
    if arguments.len() < 2 {
        return Err(FormulaError::Value);
    }
    let function = arguments.last().ok_or(FormulaError::Value)?;
    let sources = &arguments[..arguments.len() - 1];
    let mut arrays = Vec::with_capacity(sources.len());
    for source in sources {
        if !arrays.is_empty() && is_written_value(source) {
            return Err(FormulaError::Value);
        }

        arrays.push(context.source(source)?);
    }

    let extents = arrays.iter().map(|array| &array.matrix);
    let rows = extents.clone().map(|matrix| matrix.rows).max().unwrap_or(0);
    let columns = extents.map(|matrix| matrix.columns).max().unwrap_or(0);
    let cells = EvalMatrix::validate_shape(rows, columns, arrays.len() + 1, 0)?;
    if cells
        .checked_mul(arrays.len())
        .is_none_or(|work| work > SPILL_MAX_RECOMPUTE_CELLS)
    {
        return Err(FormulaError::Num);
    }

    let is_lone_value = |(source, array): (&Ast, &HelperSource)| {
        !ast_produces_array(source, context.shapes())
            && (is_calculated_value(source) || (cells > 1 && array.range.is_none()))
    };
    if sources.iter().zip(&arrays).skip(1).any(is_lone_value) {
        return Err(FormulaError::Value);
    }

    let callee = context.callee(function)?;
    let mut values = Vec::with_capacity(cells);
    let mut slots = Vec::with_capacity(arrays.len());
    for row in 0..rows {
        for column in 0..columns {
            slots.extend(
                arrays
                    .iter()
                    .map_while(|array| array.element_at(row, column)),
            );

            if slots.len() < arrays.len() {
                slots.clear();
                values.push(Value::Error(FormulaError::Na));
                continue;
            }

            values.push(context.invoke(&callee, &mut slots)?);
        }
    }

    Ok(EvalMatrix::new(rows, columns, values))
}

fn line_of(range: CellRange, index: usize, by_row: bool) -> CellRange {
    let mut line = range;
    if by_row {
        line.row_start += u32_from_usize(index);
        line.row_end = line.row_start;
    } else {
        line.col_start += u32_from_usize(index);
        line.col_end = line.col_start;
    }

    line
}

/// BYROW or BYCOL(array, lambda): the lambda over each row, or each column,
/// as a one-row or one-column array.
fn by_line(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
    by_row: bool,
) -> Result<EvalMatrix, FormulaError> {
    if arguments.len() != 2 {
        return Err(FormulaError::Value);
    }
    let HelperSource {
        matrix: array,
        range,
    } = context.source(&arguments[0])?;
    let count = if by_row { array.rows } else { array.columns };
    let callee = context.callee(&arguments[1])?;
    let mut values = Vec::with_capacity(count);
    let mut slots = Vec::with_capacity(1);
    for index in 0..count {
        let line: Rc<[Value]> = if by_row {
            array.values[index * array.columns..(index + 1) * array.columns].into()
        } else {
            (0..array.rows)
                .map(|row| array.values[row * array.columns + index].clone())
                .collect()
        };
        slots.push(Slot::Array {
            rows: if by_row { 1 } else { array.rows },
            columns: if by_row { array.columns } else { 1 },
            values: line,
            source: range.map(|cells| line_of(cells, index, by_row)),
        });
        values.push(context.invoke(&callee, &mut slots)?);
    }
    Ok(EvalMatrix::new(
        if by_row { count } else { 1 },
        if by_row { 1 } else { count },
        values,
    ))
}

impl Context<'_, '_> {
    /// A call's shape from its arguments' shapes, without evaluating the
    /// call or its arguments: `None` when the shape is not written in the
    /// formula. Shape hooks are not used, because some of them evaluate
    /// (`TEXTSPLIT`, `SEQUENCE(TICK())`), and the call would then run twice.
    fn static_call_shape(&mut self, arguments: &[Ast]) -> FormulaResult<Option<ArrayShape>> {
        let (function, supplied) = arguments.split_first().ok_or(FormulaError::Value)?;
        let callee = self.callee(function)?;
        if callee.definition.parameters.len() != supplied.len() {
            return Err(FormulaError::Value);
        }
        let mut slots = Vec::with_capacity(supplied.len());
        for argument in supplied {
            let slot = if matches!(argument, Ast::Missing) {
                Slot::Missing
            } else if definition(argument, self.names()).is_ok()
                || matches!(argument, Ast::Parameter { depth, index, .. }
                    if matches!(self.slot(*depth, *index), Some(Slot::Closure { .. })))
            {
                self.bind(argument)?
            } else if ast_produces_array(argument, self.shapes()) {
                match self.written_shape(argument, 0) {
                    Some(Extent { rows, columns }) => Slot::Shaped {
                        rows,
                        columns,
                        is_array: true,
                    },
                    None => return Ok(None),
                }
            } else {
                Slot::Shaped {
                    rows: 1,
                    columns: 1,
                    is_array: false,
                }
            };
            slots.push(slot);
        }
        self.push_call(callee.link, &mut slots);
        let inferred = self.written_shape(&callee.definition.body, 0);
        self.pass.results.call_frame_mut().pop();
        inferred
            .map(|extent| ArrayShape::of(extent.rows, extent.columns))
            .transpose()
    }

    /// The shape `expression` has from what is written and the parameters'
    /// shapes alone: references, array constants, parameters, operators over
    /// them, and scalars. `None` for anything whose shape needs a value.
    fn written_shape(&self, expression: &Ast, depth: usize) -> Option<Extent> {
        if depth >= FORMULA_RECURSION_LIMIT {
            return None;
        }
        if let Some(range) = range_from_ast(expression, self.names()) {
            return Some(Extent {
                rows: (range.row_end - range.row_start) as usize + 1,
                columns: (range.col_end - range.col_start) as usize + 1,
            });
        }
        if !ast_produces_array(expression, self.shapes()) {
            return Some(Extent::CELL);
        }
        if let Ast::Parameter {
            depth: outer,
            index,
            ..
        } = expression
        {
            return parameter_shape(self.pass.results.call_frame(), *outer, *index);
        }
        if let Ast::Array(array) = expression {
            let columns = array.columns as usize;
            return array
                .values
                .len()
                .checked_div(columns)
                .map(|rows| Extent { rows, columns });
        }
        if let Ast::LetSlot {
            expression: bound, ..
        } = expression
        {
            return self.written_shape(bound, depth + 1);
        }
        if let Ast::DefinedName(id, _) = expression {
            let read = self.names().read(*id);
            return read
                .formula()
                .and_then(|formula| self.written_shape(formula, depth + 1));
        }
        if let Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) = expression {
            return self.written_shape(inner, depth + 1);
        }
        if let Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) = expression {
            let left_extent = self.written_shape(left, depth + 1)?;
            let right_extent = self.written_shape(right, depth + 1)?;
            // Sizes that do not broadcast are left to the evaluation.
            let broadcasts = |left: usize, right: usize| left == right || left == 1 || right == 1;
            return (broadcasts(left_extent.rows, right_extent.rows)
                && broadcasts(left_extent.columns, right_extent.columns))
            .then(|| Extent {
                rows: left_extent.rows.max(right_extent.rows),
                columns: left_extent.columns.max(right_extent.columns),
            });
        }
        None
    }

    /// One aggregation's value: an array must hold one cell; a scalar is
    /// kept, errors included.
    fn aggregation_value(&mut self, expression: &Ast) -> Result<Value, FormulaError> {
        if ast_produces_array(expression, self.shapes()) {
            let matrix = self.matrix(expression)?;
            if matrix.values.len() != 1 {
                return Err(CalcReason::NestedArray.error());
            }
            Ok(matrix.into_first())
        } else {
            Ok(self.scalar(expression))
        }
    }
}

/// Calls `function`, a LAMBDA, with `slots`, as GROUPBY and PIVOTBY call a
/// LAMBDA aggregation.
pub(in crate::eval) fn call_with_slots(
    mut context: Context<'_, '_>,
    function: &Ast,
    mut slots: Vec<Slot>,
) -> Result<Value, FormulaError> {
    let depth = context.depth;
    context.pass.results.call_frame_mut().enter(depth)?;
    let result = context.callee(function).and_then(|callee| {
        if callee.definition.parameters.len() != slots.len() {
            return Err(FormulaError::Value);
        }
        context.enter_call(&callee, &mut slots)?;
        let value = context.aggregation_value(&callee.definition.body);
        context.leave_call();
        value
    });
    context.pass.results.call_frame_mut().exit(depth);
    result
}

/// Evaluates `expression`, whose parameter uses at depth 0 read `slots`, as
/// GROUPBY and PIVOTBY call a built-in aggregation with arrays.
pub(in crate::eval) fn evaluate_with_slots(
    mut context: Context<'_, '_>,
    expression: &Ast,
    mut slots: Vec<Slot>,
) -> Result<Value, FormulaError> {
    context.push_call(NO_CALL, &mut slots);
    let result = context.aggregation_value(expression);
    context.pass.results.call_frame_mut().pop();
    result
}

/// Binds `slots` as the parameters of a call made outside every LAMBDA, for
/// the measures of a pivot cell; [`unbind_slots`] ends it.
pub(crate) fn bind_slots(results: &mut FormulaResults, mut slots: Vec<Slot>) {
    let let_base = results.let_base();
    results.call_frame_mut().push(NO_CALL, let_base, &mut slots);
}

pub(crate) fn unbind_slots(results: &mut FormulaResults) {
    results.call_frame_mut().pop();
}

#[cfg(test)]
mod tests {
    use crate::store::CellStore;

    fn calculate(formula: &str) -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(32, 16);
        for row in 0..2 {
            for column in 0..3 {
                store.set_number(sheet, row, column, (row * 3 + column + 1) as f64, 0);
            }
        }
        store.set_formula(sheet, 4, 4, formula, 0);
        store.recompute(sheet);
        (store, sheet)
    }

    fn number(formula: &str) -> f64 {
        let (store, sheet) = calculate(formula);
        let cell = store.get_cell(sheet, 4, 4);
        assert_eq!(cell.string(), None, "{formula}");
        cell.num()
    }

    #[test]
    fn microsoft_helper_examples() {
        // Microsoft Support examples, with A1:C2 = 1,2,3;4,5,6.
        // https://support.microsoft.com/en-us/excel/functions/map-function
        // https://support.microsoft.com/en-us/excel/functions/reduce-function
        // https://support.microsoft.com/en-us/excel/functions/scan-function
        // https://support.microsoft.com/en-us/excel/functions/byrow-function
        // https://support.microsoft.com/en-us/excel/functions/bycol-function
        // https://support.microsoft.com/en-us/excel/functions/makearray-function
        // https://support.microsoft.com/en-us/excel/functions/lambda-function
        // https://support.microsoft.com/en-us/excel/functions/isomitted-function
        let examples = [
            ("=LAMBDA(number,number+1)(2)", 1, 1, vec![3.0]),
            (
                "=MAP(A1:C2,LAMBDA(a,IF(a>4,a*a,a)))",
                2,
                3,
                vec![1.0, 2.0, 3.0, 4.0, 25.0, 36.0],
            ),
            ("=REDUCE(,A1:C2,LAMBDA(a,b,a+b^2))", 1, 1, vec![91.0]),
            (
                "=SCAN(1,A1:C2,LAMBDA(a,b,a*b))",
                2,
                3,
                vec![1.0, 2.0, 6.0, 24.0, 120.0, 720.0],
            ),
            (
                "=BYROW(A1:C2,LAMBDA(array,MAX(array)))",
                2,
                1,
                vec![3.0, 6.0],
            ),
            (
                "=BYCOL(A1:C2,LAMBDA(array,MAX(array)))",
                1,
                3,
                vec![4.0, 5.0, 6.0],
            ),
            (
                "=MAKEARRAY(3,3,LAMBDA(r,c,r*c))",
                3,
                3,
                vec![1.0, 2.0, 3.0, 2.0, 4.0, 6.0, 3.0, 6.0, 9.0],
            ),
            ("=LAMBDA(x,y,IF(ISOMITTED(y),x,x+y))(10,)", 1, 1, vec![10.0]),
        ];
        for (formula, rows, columns, expected) in examples {
            let (store, sheet) = calculate(formula);
            let positions = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
            for (row, column) in positions {
                let cell = store.get_cell(sheet, 4 + row, 4 + column);
                assert_eq!(cell.string(), None, "{formula}: {:?}", cell.string());
                assert_eq!(
                    cell.num(),
                    expected[row * columns + column],
                    "{formula} at {row},{column}"
                );
            }
        }
    }

    #[test]
    fn helper_errors_and_bounded_recursion() {
        let cases = [
            ("=LAMBDA(x,x+1)", "#CALC!"),
            ("=LAMBDA(x,x+1)(1,2)", "#VALUE!"),
            ("=LAMBDA(x,x,x)(1,2)", "#VALUE!"),
            ("=LAMBDA(a.b,a.b)(1)", "#VALUE!"),
            ("=MAP(A1:C2,LAMBDA(a,b,a+b))", "#VALUE!"),
            ("=MAP(A1:C2,5,LAMBDA(a,b,a+b))", "#VALUE!"),
            ("=MAP({1,2,3},#N/A,LAMBDA(x,y,x+y))", "#VALUE!"),
            ("=INDEX(MAP(A1:C2,A1:A2,LAMBDA(a,b,9)),1,2)", "#N/A"),
            ("=REDUCE(0,A1:C2,LAMBDA(a,a))", "#VALUE!"),
            ("=SCAN(0,A1:C2,LAMBDA(a,a))", "#VALUE!"),
            ("=BYROW(A1:C2,LAMBDA(a,b,a))", "#VALUE!"),
            ("=BYCOL(A1:C2,LAMBDA(a,b,a))", "#VALUE!"),
            ("=BYROW(A1:C2,LAMBDA(a,a))", "#CALC!"),
            ("=MAKEARRAY(0,3,LAMBDA(r,c,r*c))", "#VALUE!"),
            ("=MAKEARRAY(3,3,LAMBDA(r,r))", "#VALUE!"),
            ("=MAKEARRAY(1025,1024,LAMBDA(r,c,r*c))", "#NUM!"),
            ("=ISOMITTED()", "#VALUE!"),
            ("=LAMBDA(x,x)()", "#VALUE!"),
            ("=LAMBDA(f,f)(LAMBDA(x,x))", "#CALC!"),
            ("=LAMBDA(f,f(1))(2)", "#VALUE!"),
            // Deep recursion stops: by depth, and by the call budget.
            ("=LAMBDA(self,self(self))(LAMBDA(self,self(self)))", "#NUM!"),
            ("=LAMBDA(self,n,IF(n=0,0,self(self,n-1)+self(self,n-1)))(LAMBDA(self,n,IF(n=0,0,self(self,n-1)+self(self,n-1))),30)", "#NUM!"),
        ];
        for (formula, expected) in cases {
            let (store, sheet) = calculate(formula);
            assert_eq!(
                store.get_cell(sheet, 4, 4).string().as_deref(),
                Some(expected),
                "{formula}"
            );
        }
    }

    #[test]
    fn lexical_binding_omission_and_array_invocation() {
        let cases = [
            ("=LET(x,7,f,LAMBDA(x,x+1),f(2))", 3.0),
            ("=LET(x,7,f,LAMBDA(y,x+y),f(2))", 9.0),
            ("=LET(f,LAMBDA(x,x+1),MAP(A1:C2,f))", 2.0),
            ("=LAMBDA(x,LET(x,5,x))(2)", 5.0),
            (
                "=LET(f,LAMBDA(x,LET(y,x*2,y+y)),f(1)+f(2))",
                12.0,
            ),
            (
                "=LET(k,1,SUM(MAP({1,2,3},LAMBDA(n,LET(s,n*2,s+s)))))",
                24.0,
            ),
            (
                "=LET(k,1,f,LAMBDA(self,n,LET(a,n*2,IF(n=0,0,self(self,n-1)+a))),f(f,3))",
                12.0,
            ),
            (
                "=LET(a,1,b,a+a,c,b+b,d,c+c,e,d+d,f,e+e,g,f+f,h,g+g,i,h+h,j,i+i,k,j+j,l,k+k,m,l+l,n,m+m,o,n+n,p,o+o,p)",
                32768.0,
            ),
            (
                "=SUM(LET(naa,{1,2},nab,naa+naa,nac,nab+nab,nad,nac+nac,nae,nad+nad,naf,nae+nae,nag,naf+naf,nah,nag+nag,nai,nah+nah,naj,nai+nai,nak,naj+naj,nal,nak+nak,nam,nal+nal,nan,nam+nam,nao,nan+nan,nap,nao+nao,nap))",
                98304.0,
            ),
            ("=LAMBDA(x,LAMBDA(x,x+1)(4)+x)(2)", 7.0),
            ("=LAMBDA(x,IF(ISOMITTED(x),1,2))(A10)", 2.0),
            ("=LAMBDA(x,SUM(x))(A1:C2)", 21.0),
            ("=LAMBDA(self,n,IF(n=0,1,n*self(self,n-1)))(LAMBDA(self,n,IF(n=0,1,n*self(self,n-1))),6)", 720.0),
            // `%` after the call applies to its result.
            ("=LAMBDA(x,x*200)(3)%", 6.0),
        ];
        for (formula, expected) in cases {
            assert_eq!(number(formula), expected, "{formula}");
        }
        let (store, sheet) = calculate("=LAMBDA(x,SEQUENCE(x))(3)");
        assert_eq!(store.get_cell(sheet, 6, 4).num(), 3.0);
    }

    /// A LAMBDA inside another reads the outer parameters of the call it was
    /// created in, wherever it runs: written in place, bound by a LET and
    /// called under further LAMBDAs, or passed as an argument.
    #[test]
    fn nested_lambdas_read_their_enclosing_parameters() {
        let cases = [
            ("=SUM(LAMBDA(y,MAP(A1:C2,LAMBDA(x,x+y)))(10))", 81.0),
            (
                "=LAMBDA(y,LET(f,LAMBDA(x,x+y),SUM(MAP(A1:C2,LAMBDA(z,f(z))))))(1)",
                27.0,
            ),
            (
                "=LAMBDA(y,LET(a,y*2,SUM(MAP(A1:C2,LAMBDA(x,x+a)))))(1)",
                33.0,
            ),
            ("=LAMBDA(f,f(2))(LAMBDA(x,x*3))", 6.0),
            ("=LAMBDA(n,LAMBDA(f,f(n))(LAMBDA(x,x+n)))(4)", 8.0),
            ("=REDUCE(0,A1:C2,LAMBDA(a,v,a+LAMBDA(w,w*v)(2)))", 42.0),
            (
                "=LAMBDA(x,y,LAMBDA(z,LAMBDA(w,x*1000+y*100+z*10+w)(4))(3))(1,2)",
                1234.0,
            ),
        ];
        for (formula, expected) in cases {
            assert_eq!(number(formula), expected, "{formula}");
        }
    }

    /// Whether a call spills follows its arguments: an array argument makes
    /// the parameter an array, a single cell keeps it a value.
    #[test]
    fn a_call_spills_when_an_array_reaches_its_result() {
        let (store, sheet) = calculate("=LAMBDA(x,x*2)(A1:A2)");
        assert_eq!(store.get_cell(sheet, 4, 4).num(), 2.0);
        assert_eq!(store.get_cell(sheet, 5, 4).num(), 8.0);
        let (store, sheet) = calculate("=LAMBDA(x,x*2)(A2)");
        assert_eq!(store.get_cell(sheet, 4, 4).num(), 8.0);
        assert_eq!(store.get_cell(sheet, 5, 4).kind(), 0);
    }

    /// A call that spills is sized from its parameters' shapes, or charged
    /// for what its one evaluation produces: its body runs once per call,
    /// whether its shape is static (`x*TICK()`) or needs a value
    /// (`SEQUENCE(x)`). TICK is a host function that counts its calls.
    #[test]
    fn a_spilling_call_runs_its_body_once() {
        use crate::eval::custom::CustomFunction;
        use crate::types::Value;
        use std::cell::Cell;
        use std::rc::Rc;

        for (formula, cells) in [
            ("=LAMBDA(x,x*TICK())(A1:A3)", 3),
            ("=LAMBDA(x,SEQUENCE(x)*TICK())(A3)", 3),
            (
                "=LAMBDA(x,TRANSPOSE(--TEXTSPLIT(TICK()&\",2,3\",\",\")))(0)",
                3,
            ),
            ("=LAMBDA(x,x*2)(SEQUENCE(TICK()+2))", 3),
            ("=LAMBDA(x,y,x+y*TICK())(A1:A3,B1)", 3),
        ] {
            let calls = Rc::new(Cell::new(0));
            let counter = Rc::clone(&calls);
            let mut store = CellStore::new();
            let sheet = store.add_sheet(8, 8);
            for row in 0..3 {
                store.set_number(sheet, row, 0, (row + 1) as f64, 0);
            }
            store.set_number(sheet, 0, 1, 1.0, 0);
            assert!(store.install_custom_function(
                "TICK",
                CustomFunction {
                    implementation: Rc::new(move |_, _| {
                        counter.set(counter.get() + 1);
                        Value::number(1.0)
                    }),
                    volatile: false,
                }
            ));
            store.set_formula(sheet, 0, 4, formula, 0);
            store.recompute(sheet);
            assert!(
                store.get_cell(sheet, cells - 1, 4).num() >= 3.0,
                "{formula} spills"
            );
            assert_eq!(
                calls.get(),
                1,
                "{formula} ran its body {} times",
                calls.get()
            );
        }
    }

    /// A shared LAMBDA definition follows value changes, written in a cell or
    /// held by a defined name, and a cell's LAMBDA follows row edits. (The
    /// engine does not move defined names on row edits; core redefines them.)
    #[test]
    fn shared_lambda_references_follow_value_and_row_edits() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 8);
        store.set_number(sheet, 0, 0, 7.0, 0);
        assert!(store.set_named_formula("Add", -1, "=LAMBDA(x,x+$A$1)"));
        store.set_formula(sheet, 2, 1, "= LAMBDA(x, x + A1)(2)", 0);
        store.set_formula(sheet, 2, 2, "=Add(3)", 0);
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, 2, 1).num(), 9.0);
        assert_eq!(store.get_cell(sheet, 2, 2).num(), 10.0);

        store.set_number(sheet, 0, 0, 11.0, 0);
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, 2, 1).num(), 13.0);
        assert_eq!(store.get_cell(sheet, 2, 2).num(), 14.0);

        assert!(store.add_rows(sheet, 0, 1));
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, 3, 1).num(), 13.0);
        assert_eq!(
            store.formula_source(sheet, 3, 1).as_deref(),
            Some("= LAMBDA(x, x + A2)(2)")
        );
    }

    #[test]
    fn named_lambdas_call_themselves_and_keep_their_text() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 4);
        assert!(store.set_named_formula("Fact", -1, "=LAMBDA(n,IF(n<=1,1,n*Fact(n-1)))"));
        store.set_formula(sheet, 0, 0, "=Fact(5)", 0);
        store.set_formula(sheet, 1, 0, "=LAMBDA(Total,x,Total+x)(1,2)", 0);
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, 0, 0).num(), 120.0);
        assert_eq!(store.get_cell(sheet, 1, 0).num(), 3.0);
        assert_eq!(
            store.formula_source(sheet, 1, 0).as_deref(),
            Some("=LAMBDA(Total,x,Total+x)(1,2)")
        );
    }
}
