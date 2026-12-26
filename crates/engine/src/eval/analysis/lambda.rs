//! A LAMBDA's parameters are numbered when its formula is entered ([`resolve_parameters`]). A call
//! binds its arguments in the pass's [`CallFrame`] and evaluates the LAMBDA's own body; nothing is
//! copied. Each call record links to the call its LAMBDA was created in, through which a nested
//! LAMBDA reads its enclosing parameters. No LAMBDA outlives that call: a cell cannot hold one
//! (`#CALC!`), a LET-bound one is called only inside its LET, and a named one has no enclosing
//! parameters.

use crate::formula_slots::FormulaResults;
use crate::sheet_handle::SheetHandle;
use std::cell::Cell;
use std::rc::Rc;

use super::super::argument::{Argument, ArgumentList, Reference, ValueSource};
use super::super::array::ast_produces_array;
use super::super::matrix::{EvalMatrix, SPILL_MAX_RECOMPUTE_CELLS};
use super::super::reference::is_single_cell;
use super::super::reference_list::{may_be_reference_list, ReferenceList};
use super::super::shape::{Extent, SizeBound};
use super::super::value::number_from_value;
use super::super::{calc_reason::CalcReason, EvalAt, EvalPass};
use crate::calc::{Ast, ChainStep, Func, LambdaDefinition};
use crate::convert::u32_from_usize;
use crate::eval::CallId;
use crate::families::Module;
use crate::store::names::{InPlace, NameScope};
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT,
};

mod accumulate;
mod resolve;

use accumulate::{reduce, reduce_produces_array, scan};
pub(crate) use resolve::resolve_parameters;
use resolve::valid_parameters;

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

/// One of the helper functions, or a call of a LAMBDA value.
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
const CALL_DEPTH_LIMIT: usize = 64;
/// Evaluation levels through all nested helpers and calls: 226 calls of a one-parameter recursion.
/// Excel goes 5,460 calls deep; here the host's stack is the limit. Of 54 bodies that nest one
/// function eight times, SUMPRODUCT needs the most at this many levels, 88% of Node's.
const LAMBDA_LEVEL_LIMIT: usize = 2048;
/// What a helper or call counts for itself: its own frames take about as much stack as four
/// expression levels.
const ENTRY_LEVELS: usize = 4;
/// What an array inside a call counts beyond its own level: its frames take more stack than those
/// of one value.
const ARRAY_LEVELS: usize = 1;
/// Calls nested inside one another are bounded by [`LAMBDA_LEVEL_LIMIT`] and the stack, not by the
/// levels of one expression.
const BODY_DEPTH: usize = 1;
const CALL_WORK_LIMIT: usize = 2_000_000;
const NO_CALL: u32 = u32::MAX;

/// The cells a parameter's value was read from. Excel passes a LAMBDA the reference itself, so
/// SUBTOTAL or OFFSET of the parameter needs them.
pub(crate) type Source = Option<CellRange>;

#[derive(Clone)]
pub(crate) enum Slot {
    /// A value every shape check sees as a scalar.
    Value(Value, Source),
    /// A blank or an error: one value to read, but a one-cell array to shape
    /// checks.
    OneCell(Value, Source),
    Array {
        matrix: Rc<EvalMatrix>,
        source: Source,
    },
    References(ReferenceList),
    /// The definition is shared with the tree that wrote it, so a closure costs one handle.
    Closure {
        definition: Rc<LambdaDefinition>,
        link: u32,
        let_base: usize,
    },
    /// An argument left out (`ISOMITTED` is TRUE); it reads as a blank.
    Missing,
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

    pub(in crate::eval) fn array(matrix: EvalMatrix, source: Source) -> Self {
        Self::Array {
            matrix: Rc::new(matrix),
            source,
        }
    }

    const fn is_array(&self) -> bool {
        match self {
            Self::OneCell(..) | Self::Array { .. } | Self::References(_) => true,
            Self::Value(..) | Self::Missing | Self::Closure { .. } => false,
        }
    }
}

#[derive(Clone, Copy)]
struct CallRecord {
    id: CallId,
    base: u32,
    link: u32,
    caller_let_base: usize,
}

/// The parameter values of the calls in progress, and the call budget of the outermost helper.
#[derive(Default)]
pub(crate) struct CallFrame {
    calls: Vec<CallRecord>,
    slots: Vec<Slot>,
    last_id: CallId,
    nesting: usize,
    /// Calls made since the outermost began, and what [`Self::charge_too_deep`] adds.
    work: Cell<usize>,
    work_at_too_deep: Cell<usize>,
    /// The levels at which the evaluations in progress were reached, summed: a body starts again at
    /// [`BODY_DEPTH`], so this is how deep the evaluation is.
    levels: usize,
    stack_base: usize,
}

impl CallFrame {
    fn top(&self) -> u32 {
        self.calls
            .len()
            .checked_sub(1)
            .map_or(NO_CALL, |top| top as u32)
    }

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

    fn push(&mut self, link: u32, caller_let_base: usize) {
        let base = self.slots.len() as u32;
        self.last_id = self.last_id.next();
        self.calls.push(CallRecord {
            id: self.last_id,
            base,
            link,
            caller_let_base,
        });
    }

    /// Gives the last call, whose arguments were cleared, those of the next element. It counts as a
    /// new call, so nothing that `LET` kept for the element before is found again.
    fn next_arguments(&mut self, arguments: impl IntoIterator<Item = Slot>) {
        self.last_id = self.last_id.next();
        if let Some(call) = self.calls.last_mut() {
            call.id = self.last_id;
        }
        self.slots.extend(arguments);
    }

    /// Fills the last call up to the `parameters` of its LAMBDA.
    fn add_left_out(&mut self, parameters: usize) {
        if let Some(call) = self.calls.last() {
            let end = call.base as usize + parameters;
            self.slots.resize_with(end, || Slot::Missing);
        }
    }

    /// Which arguments of the last call are arrays, one bit each after a leading 1. `None` with a
    /// LAMBDA among them, which has a shape of its own, or with too many.
    fn argument_kinds(&self) -> Option<u32> {
        let base = self.calls.last()?.base as usize;
        self.slots[base..].iter().try_fold(1_u32, |kinds, slot| {
            let is_known = !matches!(slot, Slot::Closure { .. }) && kinds.leading_zeros() > 0;
            is_known.then(|| kinds << 1 | u32::from(slot.is_array()))
        })
    }

    fn clear_arguments(&mut self) {
        if let Some(call) = self.calls.last() {
            self.slots.truncate(call.base as usize);
        }
    }

    fn pop(&mut self) -> usize {
        let Some(call) = self.calls.pop() else {
            return 0;
        };
        self.slots.truncate(call.base as usize);
        call.caller_let_base
    }

    /// Returns the call `lambdas` LAMBDAs out from the last one, or no call.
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

    /// The outermost evaluation starts a new work budget. [`Self::exit`] takes the same `depth`.
    fn enter(&mut self, depth: usize) -> Result<(), FormulaError> {
        if self.work.get() >= CALL_WORK_LIMIT {
            return Err(FormulaError::Num);
        }
        if self.nesting == 0 {
            self.stack_base = crate::stack::address();
        }
        let levels = self.levels + depth + ENTRY_LEVELS;
        if levels > LAMBDA_LEVEL_LIMIT || crate::stack::low(self.stack_base) {
            self.charge_too_deep();
            return Err(FormulaError::Num);
        }
        self.nesting += 1;
        self.levels = levels;
        Ok(())
    }

    /// Whether too little stack is left to go deeper: the primary module's or, where `family_low`
    /// says so, a family's. Such an evaluation is charged as [`Self::charge_too_deep`] says.
    #[inline(always)]
    pub(in crate::eval) fn stack_low(&self, family_low: bool) -> bool {
        let low = self.nesting > 0 && (family_low || crate::stack::low(self.stack_base));
        if low {
            self.charge_too_deep();
        }
        low
    }

    /// Charges an evaluation that can't go deeper for every level it is down, when only a few new
    /// calls led there from the last one that couldn't. This ends an endless recursion that calls
    /// itself twice after some thousand calls, not after all of [`CALL_WORK_LIMIT`]. A helper whose
    /// elements each go too deep makes all the calls down for each, and pays only for those.
    #[cold]
    fn charge_too_deep(&self) {
        let work = self.work.get();
        let new_calls = work - self.work_at_too_deep.get();
        let charge = if new_calls > 0 && new_calls * 8 < self.nesting {
            self.levels
        } else {
            0
        };
        self.work.set(work + charge);
        self.work_at_too_deep.set(work + charge);
    }

    fn exit(&mut self, depth: usize) {
        self.levels -= depth + ENTRY_LEVELS;
        self.nesting -= 1;
        if self.nesting == 0 {
            self.work.set(0);
            self.work_at_too_deep.set(0);
        }
    }

    /// Counts an array that is being calculated inside a call. [`Self::exit_array`] takes it back;
    /// the calls in progress are the same then.
    pub(in crate::eval) const fn enter_array(&mut self) {
        if self.nesting > 0 {
            self.levels += ARRAY_LEVELS;
        }
    }

    pub(in crate::eval) const fn exit_array(&mut self) {
        if self.nesting > 0 {
            self.levels -= ARRAY_LEVELS;
        }
    }

    fn charge(&self) -> Result<(), FormulaError> {
        self.work.set(self.work.get() + 1);
        if self.work.get() > CALL_WORK_LIMIT {
            Err(FormulaError::Num)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Shapes<'a> {
    frame: Option<&'a CallFrame>,
    /// The call record parameters resolve from; [`NO_CALL`] for the top.
    call: u32,
    scope: Option<&'a ShapeScope<'a>>,
    nesting: usize,
    names: NameScope<'a>,
}

pub(crate) struct ShapeScope<'a> {
    kinds: &'a [Kind<'a>],
    /// Where the called LAMBDA was created.
    outer: Shapes<'a>,
    callee: &'a LambdaDefinition,
    caller: Option<&'a Self>,
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    Scalar,
    Array,
    References,
    Closure(&'a LambdaDefinition, Shapes<'a>),
}

impl<'a> Shapes<'a> {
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
        let slot = frame.slot_from(from, depth, index)?;
        let Slot::Closure {
            definition, link, ..
        } = slot
        else {
            return Some(if matches!(slot, Slot::References(_)) {
                Kind::References
            } else if slot.is_array() {
                Kind::Array
            } else {
                Kind::Scalar
            });
        };

        let created = Shapes {
            frame: Some(frame),
            call: *link,
            scope: None,
            nesting: self.nesting,
            names: self.names,
        };
        Some(Kind::Closure(definition, created))
    }

    /// A parameter nothing binds is taken as an array, so its formula still decides its shape when
    /// it runs.
    pub(crate) fn parameter_is_array(self, depth: u16, index: u16) -> bool {
        !matches!(
            self.kind(depth, index),
            Some(Kind::Scalar | Kind::Closure(..))
        )
    }

    pub(in crate::eval) fn parameter_is_reference_list(self, depth: u16, index: u16) -> bool {
        matches!(self.kind(depth, index), Some(Kind::References))
    }

    /// Returns the shapes that the LAMBDA was created in, too.
    fn callee(self, function: &'a Ast) -> Option<(&'a LambdaDefinition, Self)> {
        if let Ast::Parameter { depth, index, .. } = function {
            match self.kind(*depth, *index)? {
                Kind::Closure(definition, created) => Some((definition, created)),
                Kind::Scalar | Kind::Array | Kind::References => None,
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
        if may_be_reference_list(argument, self) {
            Kind::References
        } else if ast_produces_array(argument, self) {
            Kind::Array
        } else {
            Kind::Scalar
        }
    }
}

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

/// Returns `None` when the argument was not a reference, or outside a call.
pub(in crate::eval) fn parameter_reference(
    frame: Option<&CallFrame>,
    argument: &Ast,
) -> Option<Argument> {
    let Ast::Parameter { depth, index, .. } = argument else {
        return None;
    };
    match frame?.slot(*depth, *index)? {
        Slot::Value(_, source) | Slot::OneCell(_, source) | Slot::Array { source, .. } => {
            source.map(|range| Argument::Reference(Reference::Range(range)))
        }
        Slot::References(list) => Some(Argument::References(list.clone())),
        Slot::Closure { .. } | Slot::Missing => None,
    }
}

pub(crate) fn parameter_value(frame: Option<&CallFrame>, depth: u16, index: u16) -> Value {
    match frame.and_then(|active| active.slot(depth, index)) {
        Some(Slot::Value(value, _) | Slot::OneCell(value, _)) => value.clone(),
        Some(Slot::Array { matrix, .. }) => matrix.value(0, 0),
        Some(Slot::References(list)) => list.values().into_first(),
        Some(Slot::Missing) => Value::Blank,
        // A LAMBDA is not a value, as `=LAMBDA(x,x)` is not.
        Some(Slot::Closure { .. }) => Value::Error(CalcReason::Lambda.error()),
        None => Value::Error(FormulaError::Name),
    }
}

/// Adds the values of an array or one-cell parameter to `list` without copying the array; `None` for
/// any other argument.
pub(in crate::eval) fn push_parameter(
    frame: Option<&CallFrame>,
    argument: &Ast,
    list: &mut dyn ArgumentList,
) -> Option<FormulaResult<Extent>> {
    let Ast::Parameter { depth, index, .. } = argument else {
        return None;
    };
    match frame?.slot(*depth, *index)? {
        Slot::OneCell(value, reference) => {
            let source = if reference.is_some() {
                ValueSource::Cell
            } else {
                ValueSource::Typed
            };
            Some(
                list.push_value(value.clone(), source)
                    .map(|()| Extent::CELL),
            )
        }
        Slot::Array {
            matrix,
            source: Some(_),
        } => Some(
            matrix
                .try_each(&mut |value| list.push_value(value, ValueSource::Cell))
                .map(|()| matrix.cells().size()),
        ),
        Slot::Array {
            matrix,
            source: None,
        } => Some(list.push_matrix(matrix)),
        Slot::Value(..) | Slot::References(_) | Slot::Missing | Slot::Closure { .. } => None,
    }
}

fn map_bound(store: &CellStore, sources: &[Ast], sheet: SheetHandle) -> SizeBound {
    sources.iter().fold(SizeBound::CELL, |covered, source| {
        covered.covering(store.argument_bound(source, sheet))
    })
}

pub(in crate::eval) fn helper_bound(
    store: &CellStore,
    helper: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
) -> SizeBound {
    match (helper, arguments) {
        (Function::MAP, [sources @ .., _]) => map_bound(store, sources, sheet),
        (Function::SCAN, [_, array, _]) => store.argument_bound(array, sheet),
        (Function::BYROW, [array, _]) => store
            .argument_bound(array, sheet)
            .and_then(|extent| SizeBound::exactly(extent.rows, 1)),
        (Function::BYCOL, [array, _]) => store
            .argument_bound(array, sheet)
            .and_then(|extent| SizeBound::exactly(1, extent.columns)),
        _ => SizeBound::UNKNOWN,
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

/// Each parameter is an array exactly when its argument is and `one_value` doesn't say otherwise.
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
    // A LAMBDA whose shape is being decided further out calls itself here. The call adds nothing to
    // the shape of its other paths, and checking it again would double the work at each level.
    let mut deciding = shapes.scope;
    while let Some(scope) = deciding {
        if std::ptr::eq(scope.callee, callee) {
            return false;
        }
        deciding = scope.caller;
    }
    if !callee.accepts(supplied.len()) {
        return false;
    }
    let mut kinds: Vec<Kind<'a>> = supplied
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
    while kinds.len() < callee.parameters.len() {
        kinds.push(Kind::Scalar);
    }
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

struct Callee {
    definition: Rc<LambdaDefinition>,
    link: u32,
    let_base: usize,
}

/// A LAMBDA in progress: every call of one begins with [`Context::open`] and ends with this. A
/// helper keeps it open for all its elements.
struct OpenCall<'h, 'a, 'p> {
    context: &'h mut Context<'a, 'p>,
    callee: Callee,
    /// Which arguments were arrays when the body's shape was asked last, and whether it is one. The
    /// shape depends on nothing else.
    known_shape: Option<(u32, bool)>,
}

impl OpenCall<'_, '_, '_> {
    fn take(&mut self, arguments: impl IntoIterator<Item = Slot>) -> Result<(), FormulaError> {
        // A result preview counts calls, not the nodes each call evaluates.
        super::super::preview_limits::work(1)?;
        let frame = self.context.pass.results.call_frame_mut();
        frame.charge()?;
        frame.next_arguments(arguments);
        frame.add_left_out(self.callee.definition.parameters.len());
        Ok(())
    }

    /// Tells whether the body gives an array for these arguments. The caller evaluates the body and
    /// then clears them, so that a helper can use an argument's memory again.
    fn begin(&mut self, arguments: impl IntoIterator<Item = Slot>) -> Result<bool, FormulaError> {
        self.take(arguments)?;
        let kinds = self.context.pass.results.call_frame_mut().argument_kinds();
        let is_array = match self.known_shape {
            Some((known, is_array)) if kinds == Some(known) => is_array,
            _ => ast_produces_array(&self.callee.definition.body, self.context.shapes()),
        };
        self.known_shape = kinds.map(|asked| (asked, is_array));
        Ok(is_array)
    }

    fn clear_arguments(&mut self) {
        self.context.pass.results.call_frame_mut().clear_arguments();
    }

    /// An error is the element's value; `Err` ends the whole helper.
    fn value(&mut self, arguments: impl IntoIterator<Item = Slot>) -> Result<Value, FormulaError> {
        let is_array = self.begin(arguments)?;
        let body = &self.callee.definition.body;
        let value = if is_array {
            match self.context.body_matrix(body) {
                Ok(matrix) if matrix.cell_count() == 1 => Ok(matrix.into_first()),
                Ok(_) => Err(CalcReason::NestedArray.error()),
                Err(error) => Ok(Value::Error(error)),
            }
        } else {
            Ok(self.context.body_scalar(body))
        };
        self.clear_arguments();
        value
    }

    /// REDUCE keeps an array. A step's error is what the next step gets, which can recover.
    fn accumulated(&mut self, arguments: [Slot; 2]) -> Result<Slot, FormulaError> {
        let is_array = self.begin(arguments)?;
        let body = &self.callee.definition.body;
        let result = if is_array {
            match self.context.body_matrix(body) {
                Ok(matrix) => Slot::array(matrix, None),
                Err(error) => Slot::element(Value::Error(error), None),
            }
        } else {
            Slot::element(self.context.body_scalar(body), None)
        };
        self.clear_arguments();
        Ok(result)
    }
}

impl Drop for OpenCall<'_, '_, '_> {
    fn drop(&mut self) {
        let caller_let_base = self.context.pass.results.call_frame_mut().pop();
        self.context.move_let_base(caller_let_base);
    }
}

struct HelperSource {
    matrix: EvalMatrix,
    range: Source,
    list: Option<PassedList>,
}

/// A list of references, of which BYROW passes a line on, and MAP the cells of each
/// entry.
struct PassedList {
    references: ReferenceList,
    entries: Vec<Slot>,
}

impl HelperSource {
    fn element(&self, index: usize) -> Slot {
        if let Some(list) = &self.list {
            return list.entries[index].clone();
        }

        let source = self.range.map(|range| {
            let row = range.row_start + u32_from_usize(index.div_euclid(self.matrix.columns));
            let column = range.col_start + u32_from_usize(index.rem_euclid(self.matrix.columns));
            CellRange::new(range.sheet, row, column, row, column)
        });

        Slot::element(self.matrix.value_at(index), source)
    }

    const fn holds(&self, row: usize, column: usize) -> bool {
        row < self.matrix.rows && column < self.matrix.columns
    }

    fn element_at(&self, row: usize, column: usize) -> Slot {
        self.element(row * self.matrix.columns + column)
    }
}

pub(in crate::eval) struct Context<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    depth: usize,
}

impl<'a, 'p> Context<'a, 'p> {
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

    /// A defined name's LAMBDA is placed for the formula's cell first, as its evaluation reads it.
    fn lambda(&self, expression: &Ast) -> Option<Rc<LambdaDefinition>> {
        let names = self.names();
        let Ast::DefinedName(used, _) = expression else {
            return definition(expression, names).ok().cloned();
        };
        // A formula read in place holds no LAMBDA when it is shifted: a
        // name's LAMBDA is always placed in a copy.
        let read;
        let formula = match names.in_place(*used) {
            Some(InPlace::Formula(formula) | InPlace::Shifted(formula, _)) => formula,
            Some(InPlace::Range(_)) => return None,
            None => {
                read = names.read(*used);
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

    /// A single value is a 1×1 array, as Excel reads `MAP(3,LAMBDA(a,a+1))`. A computed error ends
    /// the helper; an error in a cell is an element.
    fn source(&mut self, expression: &Ast) -> Result<HelperSource, FormulaError> {
        if matches!(expression, Ast::Missing) {
            return Err(FormulaError::Value);
        }

        let at = EvalAt::new(self.sheet, self.depth + 1);
        let evaluated = self.store.eval_argument(expression, at, self.pass);
        let one_value = |value| HelperSource {
            matrix: EvalMatrix::new(1, 1, vec![value]),
            range: None,
            list: None,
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
                    list: None,
                })
            }
            Argument::References(list) => {
                let entries = list.entries().iter().map(|entry| match entry {
                    Ok(range) => self.passed_range(*range, !is_single_cell(*range)),
                    Err(error) => Ok(Slot::element(Value::Error(*error), None)),
                });
                let passed = entries.collect::<FormulaResult<_>>()?;

                Ok(HelperSource {
                    matrix: list.values(),
                    range: None,
                    list: Some(PassedList {
                        references: list,
                        entries: passed,
                    }),
                })
            }
            Argument::Array(matrix) => Ok(HelperSource {
                matrix,
                range: None,
                list: None,
            }),
            Argument::Value(Value::Error(error)) => Err(error),
            Argument::Value(value) => Ok(one_value(value)),
        }
    }

    /// A reference as an argument: its cells, or its one cell.
    fn passed_range(&mut self, source: CellRange, is_array: bool) -> FormulaResult<Slot> {
        if is_array {
            let depth = self.depth + 1;
            let cells = self.store.eval_range_matrix(source, self.pass, depth)?;
            return Ok(Slot::array(cells, Some(source)));
        }

        let cell = Reference::Range(source);
        let value = self.store.eval_one_cell(&cell, self.depth + 2, self.pass);
        Ok(Slot::element(value, Some(source)))
    }

    fn dimension(&mut self, expression: &Ast) -> Result<usize, FormulaError> {
        if matches!(expression, Ast::Missing) {
            return Ok(1);
        }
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
            Argument::Reference(Reference::Range(range)) => self.passed_range(range, is_array)?,
            Argument::Reference(Reference::Union(_)) => return Err(FormulaError::Value),
            Argument::References(list) => Slot::References(list),
            Argument::Array(matrix) => Slot::array(matrix, None),
            Argument::Value(Value::Error(error)) if is_array => return Err(error),
            // The body was shaped for an array here.
            Argument::Value(value) if is_array => Slot::OneCell(value, None),
            // The body can handle an error: `LAMBDA(x,IFERROR(x,0))(1/0)` is 0.
            Argument::Value(value) => Slot::element(value, None),
        })
    }

    /// Opens a call that takes `supplied` arguments, once or for each element of a helper.
    fn open(
        &mut self,
        callee: Callee,
        supplied: usize,
    ) -> Result<OpenCall<'_, 'a, 'p>, FormulaError> {
        if !callee.definition.accepts(supplied) {
            return Err(FormulaError::Value);
        }
        let caller_let_base = self.pass.results.let_base();
        let frame = self.pass.results.call_frame_mut();
        frame.push(callee.link, caller_let_base);
        self.move_let_base(callee.let_base);
        Ok(OpenCall {
            context: self,
            callee,
            known_shape: None,
        })
    }

    fn move_let_base(&mut self, base: usize) {
        if let Some(frame) = self.pass.results.existing_let_frame_mut() {
            frame.move_expanded_base(base);
        }
    }

    /// Binds the arguments in the caller's call, then opens the new one with them.
    fn open_with(&mut self, arguments: &[Ast]) -> Result<OpenCall<'_, 'a, 'p>, FormulaError> {
        let (function, supplied) = arguments.split_first().ok_or(FormulaError::Value)?;
        let callee = self.callee(function)?;
        if !callee.definition.accepts(supplied.len()) {
            return Err(FormulaError::Value);
        }
        let slots = supplied
            .iter()
            .map(|argument| self.bind(argument))
            .collect::<Result<Vec<_>, _>>()?;

        let mut call = self.open(callee, slots.len())?;
        call.take(slots)?;
        Ok(call)
    }

    fn call_value(&mut self, arguments: &[Ast]) -> Result<Value, FormulaError> {
        let call = self.open_with(arguments)?;
        Ok(call.context.body_scalar(&call.callee.definition.body))
    }

    fn call_matrix(&mut self, arguments: &[Ast]) -> Result<EvalMatrix, FormulaError> {
        let call = self.open_with(arguments)?;
        call.context.body_matrix(&call.callee.definition.body)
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
    let result = match context.open_with(arguments) {
        Ok(call) => {
            let body_at = EvalAt::new(at.sheet, BODY_DEPTH);
            eval_body(&call.callee.definition.body, body_at, call.context.pass)
        }
        Err(error) => Argument::error(error),
    };

    context.pass.results.call_frame_mut().exit(at.depth);
    result
}

/// A helper gives `#GETTING_DATA` while the lambda family is not resident; a call runs in the
/// primary module.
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

/// A call stays in the primary module, with the code it reaches: from the lambda family, each call
/// made nine calls back into the primary module, which cost about 12% more instructions. The suffix
/// keeps it out of line.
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

/// The suffix keeps it out of line.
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

/// Gives `#GETTING_DATA` while the lambda family is not resident.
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

/// The suffix keeps it out of line.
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
    let mut call = context.open(callee, 2)?;
    let mut values = Vec::with_capacity(cells);
    for row in 1..=rows {
        for column in 1..=columns {
            let position = [row, column];
            values
                .push(call.value(position.map(|at| Slot::Value(Value::number(at as f64), None)))?);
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

/// A unary plus gives its operand as it is, so one written last calculates
/// nothing.
fn is_calculated_value(source: &Ast) -> bool {
    matches!(
        source,
        Ast::Bin(..) | Ast::Cmp(..) | Ast::Neg(..) | Ast::Percent(..)
    ) || matches!(
        source,
        Ast::Chain(chain, _) if !matches!(chain.steps.last(), Some(ChainStep::Pos))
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
    if sources.iter().skip(1).any(is_written_value) {
        return Err(FormulaError::Value);
    }

    let check_size = |Extent { rows, columns }: Extent| {
        let cells = EvalMatrix::validate_shape(rows, columns, sources.len() + 1, 0)?;
        cells
            .checked_mul(sources.len())
            .filter(|&work| work <= SPILL_MAX_RECOMPUTE_CELLS)
            .map(|_| cells)
            .ok_or(FormulaError::Num)
    };
    let bound = map_bound(context.store, sources, context.sheet);
    bound.refuse_too_large()?;
    if let Some(extent) = bound.known() {
        check_size(extent)?;
    }

    let arrays = sources
        .iter()
        .map(|source| context.source(source))
        .collect::<Result<Vec<_>, _>>()?;
    let extents = arrays.iter().map(|array| &array.matrix);
    let rows = extents.clone().map(|matrix| matrix.rows).max().unwrap_or(0);
    let columns = extents.map(|matrix| matrix.columns).max().unwrap_or(0);
    let cells = check_size(Extent { rows, columns })?;

    let is_lone_value = |(source, array): (&Ast, &HelperSource)| {
        !ast_produces_array(source, context.shapes())
            && (is_calculated_value(source) || (cells > 1 && array.range.is_none()))
    };
    if sources.iter().zip(&arrays).skip(1).any(is_lone_value) {
        return Err(FormulaError::Value);
    }

    let callee = context.callee(function)?;
    let mut call = context.open(callee, arrays.len())?;
    let mut values = Vec::with_capacity(cells);
    for row in 0..rows {
        for column in 0..columns {
            values.push(if arrays.iter().all(|array| array.holds(row, column)) {
                call.value(arrays.iter().map(|array| array.element_at(row, column)))?
            } else {
                Value::Error(FormulaError::Na)
            });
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

/// Gives `#CALC!` without a lambda.
fn by_line(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
    by_row: bool,
) -> Result<EvalMatrix, FormulaError> {
    match arguments.len() {
        1 => return Err(FormulaError::Calc),
        2 => {}
        _ => return Err(FormulaError::Value),
    }
    let HelperSource {
        matrix: array,
        range,
        list,
    } = context.source(&arguments[0])?;
    let count = if by_row { array.rows } else { array.columns };
    let callee = context.callee(&arguments[1])?;
    let mut values = Vec::with_capacity(count);
    let columns: Vec<usize> = (0..array.columns).collect();
    let line_at = |index: usize| {
        let cells = if by_row {
            array.cells().part(index..index + 1, &columns)
        } else {
            array.cells().part(0..array.rows, &columns[index..=index])
        };
        Rc::new(EvalMatrix::from(cells))
    };
    let value_at = |index: usize, offset: usize| {
        let (row, column) = if by_row {
            (index, offset)
        } else {
            (offset, index)
        };
        array.value(row, column)
    };

    let mut line = line_at(0);
    let mut call = context.open(callee, 1)?;
    for index in 0..count {
        if let Some(passed) = &list {
            let entries = passed.references.line(index, by_row);
            values.push(call.value([Slot::References(entries)])?);
            continue;
        }

        // A line that the last call didn't keep takes the next values.
        match Rc::get_mut(&mut line).and_then(EvalMatrix::short_values_mut) {
            _ if index == 0 => {}
            Some(held) => {
                for (offset, value) in held.iter_mut().enumerate() {
                    *value = value_at(index, offset);
                }
            }
            None => line = line_at(index),
        }
        values.push(call.value([Slot::Array {
            matrix: Rc::clone(&line),
            source: range.map(|cells| line_of(cells, index, by_row)),
        }])?);
    }
    Ok(EvalMatrix::new(
        if by_row { count } else { 1 },
        if by_row { 1 } else { count },
        values,
    ))
}

impl Context<'_, '_> {
    /// An array must hold one cell; a scalar is kept, errors included.
    fn aggregation_value(&mut self, expression: &Ast) -> Result<Value, FormulaError> {
        if ast_produces_array(expression, self.shapes()) {
            let matrix = self.matrix(expression)?;
            if matrix.cell_count() != 1 {
                return Err(CalcReason::NestedArray.error());
            }
            Ok(matrix.into_first())
        } else {
            Ok(self.scalar(expression))
        }
    }
}

/// GROUPBY and PIVOTBY call a LAMBDA aggregation through this.
pub(in crate::eval) fn call_with_slots(
    mut context: Context<'_, '_>,
    function: &Ast,
    slots: Vec<Slot>,
) -> Result<Value, FormulaError> {
    let depth = context.depth;
    context.pass.results.call_frame_mut().enter(depth)?;
    let result = context.callee(function).and_then(|callee| {
        let mut call = context.open(callee, slots.len())?;
        call.take(slots)?;
        call.context.aggregation_value(&call.callee.definition.body)
    });
    context.pass.results.call_frame_mut().exit(depth);
    result
}

/// GROUPBY and PIVOTBY call a built-in aggregation through this: its parameter uses at depth 0 read
/// `slots`.
pub(in crate::eval) fn evaluate_with_slots(
    mut context: Context<'_, '_>,
    expression: &Ast,
    slots: Vec<Slot>,
) -> Result<Value, FormulaError> {
    bind_slots(context.pass.results, slots);
    let result = context.aggregation_value(expression);
    unbind_slots(context.pass.results);
    result
}

/// Binds the parameters of an expression that isn't a LAMBDA: a built-in aggregation, or the
/// measures of a pivot cell. [`unbind_slots`] ends it.
pub(crate) fn bind_slots(results: &mut FormulaResults, mut slots: Vec<Slot>) {
    let let_base = results.let_base();
    let frame = results.call_frame_mut();
    frame.push(NO_CALL, let_base);
    frame.slots.append(&mut slots);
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
                "=SUM(LET(a,{1,2},b,a+a,c,b+b,d,c+c,e,d+d,f,e+e,g,f+f,h,g+g,i,h+h,j,i+i,k,j+j,l,k+k,m,l+l,n,m+m,o,n+n,p,o+o,p))",
                98304.0,
            ),
            ("=LAMBDA(x,LAMBDA(x,x+1)(4)+x)(2)", 7.0),
            ("=LAMBDA(x,IF(ISOMITTED(x),1,2))(A10)", 2.0),
            ("=LAMBDA(x,SUM(x))(A1:C2)", 21.0),
            ("=LAMBDA(self,n,IF(n=0,1,n*self(self,n-1)))(LAMBDA(self,n,IF(n=0,1,n*self(self,n-1))),6)", 720.0),
            // `%` after the call applies to its result.
            ("=LAMBDA(x,x*200)(3)%", 6.0),
            // The first MAP ends at its third element, and the second starts afresh.
            (
                "=IFERROR(SUM(MAP(A1:C2,LAMBDA(a,IF(a=3,A1:A2,a)))),100)+SUM(MAP(A1:C2,LAMBDA(a,a*2)))",
                142.0,
            ),
            // The accumulator starts as one value and becomes an array.
            ("=ROWS(REDUCE(0,A1:C2,LAMBDA(a,b,VSTACK(a,b))))", 7.0),
            ("=REDUCE(0,A1:A4,LAMBDA(a,b,a+b))", 5.0),
            // The LET binds an array or an empty cell and ends in one value.
            ("=SUM(MAP(A1:A2,LAMBDA(a,LET(r,A1:C2,SUM(r)+a))))", 47.0),
            ("=SUM(MAP(A1:A4,LAMBDA(a,LET(unused,a,7))))", 28.0),
            ("=ROWS(VSTACK(LET(r,A1:C2,SUM(r)),1))", 2.0),
            // Recorded: an argument that is only an error makes the whole VSTACK that error.
            ("=IFNA(ROWS(VSTACK(LET(r,A1:C2,NA()),1)),9)", 9.0),
            (
                "=REDUCE(0,A1:C1,LAMBDA(s,a,LET(r,A1:C2,IF(a=2,NA(),IFERROR(s,0)+SUM(r)))))",
                21.0,
            ),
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

    /// A recursion that calls itself twice and never ends reaches the depth
    /// limit again and again, which must not take all the calls a formula has.
    #[test]
    fn a_branching_recursion_without_end_stops_soon() {
        use crate::eval::custom::CustomFunction;
        use crate::tests::support::shown;
        use crate::types::Value;
        use std::cell::Cell;
        use std::rc::Rc;

        let calls = Rc::new(Cell::new(0));
        let counter = Rc::clone(&calls);
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 8);
        assert!(store.install_custom_function(
            "TICK",
            CustomFunction {
                implementation: Rc::new(move |_, _| {
                    counter.set(counter.get() + 1);
                    Value::number(0.0)
                }),
                volatile: false,
            }
        ));
        for (name, source) in [
            ("Twice", "=LAMBDA(n,TICK()+Twice(n+1)+Twice(n+2))"),
            ("Folded", "=LAMBDA(n,TICK()+SUM(MAP({1,2},Folded)))"),
            ("Down", "=LAMBDA(n,IF(n=0,0,1+Down(n-1)))"),
        ] {
            assert!(store.set_named_formula(name, -1, source));
        }

        for formula in ["=Twice(1)", "=Folded(1)"] {
            calls.set(0);
            store.set_formula(sheet, 0, 0, formula, 0);
            store.recompute(sheet);
            assert_eq!(shown(&store, sheet, 0, 0), "#NUM!", "{formula}");
            assert!(calls.get() < 100_000, "{formula}: {} calls", calls.get());
        }

        // Elements that go too deep leave the others their results.
        store.set_formula(sheet, 1, 0, "=MAP({3,9999,100},Down)", 0);
        let many = "=INDEX(MAP(VSTACK(SEQUENCE(3000,1,9999,0),5),Down),3001)";
        store.set_formula(sheet, 2, 0, many, 0);
        store.recompute(sheet);
        let results = [0, 1, 2].map(|column| shown(&store, sheet, 1, column));
        assert_eq!(results, ["3", "#NUM!", "100"]);
        assert_eq!(shown(&store, sheet, 2, 0), "5");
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

        assert!(store.add_rows(sheet, 0, 1).is_some());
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
