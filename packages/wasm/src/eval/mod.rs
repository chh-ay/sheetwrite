//! Formula recompute: dependency index, affected-set growth, evaluation.

#[cfg(feature = "analysis")]
pub(crate) mod analysis;
mod areas;
mod array;
mod branches;
mod criteria;
#[cfg(feature = "host-functions")]
pub(crate) mod custom;
mod date;
mod dependency;
#[cfg(test)]
mod excel_results_tests;
mod financial;
mod functions;
mod index;
mod info;
mod iteration;
mod let_slots;
mod lift;
mod lookup;
#[cfg(test)]
mod lookup_rule_tests;
mod math;
mod matrix;
pub(crate) mod number_format;
#[cfg(test)]
mod number_format_case_tests;
#[cfg(test)]
mod number_format_corpus_tests;
mod operators;
#[cfg(test)]
mod pass_rule_tests;
mod preview;
mod preview_limits;
#[cfg(test)]
mod preview_tests;
mod random;
mod range_criteria;
mod range_fold;
mod range_products;
mod range_reader;
mod range_view;
mod reference;
#[cfg(feature = "analysis")]
pub(crate) mod regex_patterns;
mod statistic_args;
pub(crate) mod statistics;
mod subtotal;
#[cfg(test)]
mod subtotal_tests;
mod text;
mod value;
mod wildcard;

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::Cell;
use std::cmp::Ordering;

use crate::calc::{write_col, Ast, Func, NameId, RangeFlags, RefFlags, SHEET_COLS, SHEET_ROWS};
use crate::cells::{encode_num, encode_str_id, payload_num, payload_str_id, DenseSourceRun};
use crate::formula_slots::{FormulaId, FormulaResults, FormulaStore, FormulaWork};
use crate::graph::DirtySeeds;
use crate::sheet::{formula_error_with_entry, SheetData};
use crate::sorting::{key96, sort_by_key96};
use crate::spill::{spill_ownership_within_budget, SpillRange, VacatedSpill};
use crate::store::names::{InPlace, NameScope};
use crate::store::CellStore;
use crate::types::{
    cell_key, string_from_pool_ref, AbsCellKey, CellRange, EvalResult, FormulaError, StringStorage,
    Value, FORMULA_RECURSION_LIMIT, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER,
    KIND_STRING, RANGE_CELL_LIMIT,
};

use areas::has_areas;
use array::dynamic_recompute_within_limit;
pub(crate) use array::{ast_produces_array, call_shape, node_shape, produces_array_with, Shapes};
pub(crate) use criteria::{sum_range_extent, Criterion};
pub(crate) use date::excel_date_parts;
use date::host_clock_serial;
pub(crate) use dependency::{build_dep_index, DepIndex};
use dependency::{
    collect_affected_formulas, direct_readers, seed_additional_depth_errors,
    seed_dependency_depth_errors,
};
use functions::{apply_func_inline, treats_cell_as_reference, FuncAccumulator, ReductionFold};
pub(crate) use iteration::IterationLimits;
use iteration::IterationPassGuard;
pub(crate) use let_slots::{resolve_let_names, LetFrame};
pub(crate) use lift::value_args;
use lookup::option_code;
pub(crate) use lookup::LookupStates;
pub(crate) use matrix::range_from_ast as static_range;
use matrix::{argument_range, range_from_ast, EvalMatrix};
pub(crate) use matrix::{intersection_range, matrix_resource_stats, reset_matrix_resource_stats};
#[cfg(feature = "analysis")]
pub(crate) use operators::comparison;
pub(crate) use random::RandomSource;
use reference::{finish_runtime_reads, start_runtime_reads, RewriteAt, RewriteScope, RuntimeReads};
use statistic_args::StatisticCall;
pub(crate) use statistic_args::{OrderedRange, OrderedRanges};
pub(crate) use subtotal::ast_calls_subtotal;
use value::{bool_from_value, cached_formula_value, compare_values};
pub(crate) use wildcard::Wildcard;

const LET_BINDING_LIMIT: usize = 126;
const LET_EXPANDED_NODE_LIMIT: usize = 16_384;

/// Where the expression being evaluated reads its cells from. One
/// thread-local holds both parts, so a positional name's read finds the cell
/// and sets the shift with one lookup: on some targets each lookup is a call.
struct EvaluationPlace {
    /// The cell whose formula is being evaluated. Each evaluation sets it
    /// and its guard restores the enclosing value, so nested evaluations keep
    /// a stack on the native stack without a heap list.
    origin: Cell<Option<(u32, u32)>>,
    /// Rows and columns that relative references of the expression being
    /// evaluated move by. A conditional-format rule's one parsed expression
    /// is written for the rule range's top-left cell; at every other cell it
    /// reads with that cell's distance from it. A defined name's formula is
    /// written for A1 and reads with the reading cell's row and column. Only
    /// [`read_shifted`] sets it, and the evaluation of a formula cell reads
    /// (0, 0) under any enclosing shift.
    shift: Cell<(u32, u32)>,
}

thread_local! {
    static EVALUATION_PLACE: EvaluationPlace = const {
        EvaluationPlace {
            origin: Cell::new(None),
            shift: Cell::new((0, 0)),
        }
    };
}

#[cfg(test)]
thread_local! {
    /// Formula evaluations on this thread. Tests read it to count how often a
    /// formula ran, which no value can show.
    pub(crate) static FORMULA_EVALUATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Sets the formula origin for one evaluation or binding and restores the
/// enclosing origin when dropped.
pub(crate) struct FormulaOriginGuard {
    enclosing: Option<(u32, u32)>,
}

impl FormulaOriginGuard {
    pub(crate) fn push(origin: (u32, u32)) -> Self {
        let enclosing = EVALUATION_PLACE.with(|place| place.origin.replace(Some(origin)));
        Self { enclosing }
    }
}

impl Drop for FormulaOriginGuard {
    fn drop(&mut self) {
        let enclosing = self.enclosing;
        EVALUATION_PLACE.with(|place| place.origin.set(enclosing));
    }
}

/// The cell whose formula is being evaluated, or nothing outside a formula.
pub(crate) fn current_formula_origin() -> Option<(u32, u32)> {
    EVALUATION_PLACE.with(|place| place.origin.get())
}

/// Run `bind` as the formula at `origin`, for work on a formula outside
/// evaluation that reads its defined names: a name whose formula is
/// relative to the cell that uses it is placed for `origin`.
pub(crate) fn with_formula_origin<R>(origin: (u32, u32), bind: impl FnOnce() -> R) -> R {
    let _origin = FormulaOriginGuard::push(origin);
    bind()
}

/// Run `read` with relative references moved by `shift`, then restore the
/// enclosing shift. A shift of (0, 0) reads a tree this evaluation parsed
/// itself, such as INDIRECT's text: it is placed for the target cell already,
/// so a conditional-format shift must not move it again.
pub(crate) fn read_shifted<T>(shift: (u32, u32), read: impl FnOnce() -> T) -> T {
    // The read runs outside the thread-local's access, so its value goes
    // straight to the caller instead of through the access's result. The
    // two accesses, and a positional name's read of the origin, share one
    // thread-local, so the compiler looks it up once where it sees them
    // together: on some targets each lookup is a call.
    let enclosing = EVALUATION_PLACE.with(|place| place.shift.replace(shift));
    let value = read();
    EVALUATION_PLACE.with(|place| place.shift.set(enclosing));
    value
}

/// The rows and columns relative references move by in this evaluation;
/// see [`EvaluationPlace::shift`].
#[inline]
pub(crate) fn reference_shift() -> (u32, u32) {
    EVALUATION_PLACE.with(|place| place.shift.get())
}

/// The cell at (`row`, `col`) with its relative axes moved by `shift` and
/// its `$` axes as written. The caller keeps every moved axis in the sheet.
#[inline]
pub(crate) const fn shifted_cell(
    (row_shift, col_shift): (u32, u32),
    row: u32,
    col: u32,
    flags: RefFlags,
) -> (u32, u32) {
    (
        if flags.row_abs() {
            row
        } else {
            row.wrapping_add(row_shift)
        },
        if flags.col_abs() {
            col
        } else {
            col.wrapping_add(col_shift)
        },
    )
}

/// The range from `start` to `end` on `sheet` with its relative axes moved
/// by `shift`; see [`shifted_cell`].
#[inline]
pub(crate) const fn shifted_range(
    shift: (u32, u32),
    sheet: u32,
    (row_start, col_start): (u32, u32),
    (row_end, col_end): (u32, u32),
    flags: RangeFlags,
) -> CellRange {
    let start = shifted_cell(shift, row_start, col_start, flags.start);
    let end = shifted_cell(shift, row_end, col_end, flags.end);
    CellRange::new(sheet, start.0, start.1, end.0, end.1)
}

/// Where a reference node's cell is read in this evaluation: its relative
/// axes moved by the reference shift, its `$` axes as written. The caller
/// that sets a shift keeps every shifted reference inside the sheet.
#[inline]
pub(crate) fn placed_cell(row: u32, col: u32, flags: RefFlags) -> (u32, u32) {
    shifted_cell(reference_shift(), row, col, flags)
}

/// The range a reference node names in this evaluation; see [`placed_cell`].
#[inline]
pub(crate) fn placed_range(
    sheet: u32,
    start: (u32, u32),
    end: (u32, u32),
    flags: RangeFlags,
) -> CellRange {
    shifted_range(reference_shift(), sheet, start, end, flags)
}

/// State shared by every evaluation in one recompute pass: the formulas the
/// pass recomputes, the results computed so far, and the formulas on the
/// current evaluation path, which detect cycles.
pub(crate) struct EvalPass<'a> {
    /// Selection is immutable while this evaluation reads indexed results.
    pub(crate) affected: &'a FormulaWork,
    /// Results and active-call bits exist only for this pass.
    pub(crate) results: &'a mut FormulaResults,
}

/// Where an evaluation runs: the sheet of the formula and the call depth that
/// [`FORMULA_RECURSION_LIMIT`] bounds. The function-call layer takes it with
/// the [`EvalPass`] instead of the two loose values. It is two words, which
/// Rust passes in two registers, so it costs nothing over separate arguments.
#[derive(Clone, Copy)]
pub(crate) struct EvalAt {
    pub(crate) sheet: usize,
    pub(crate) depth: usize,
}

impl EvalAt {
    pub(crate) const fn new(sheet: usize, depth: usize) -> Self {
        Self { sheet, depth }
    }

    /// The same sheet one call deeper, where a call's arguments evaluate.
    pub(crate) const fn deeper(self) -> Self {
        Self {
            sheet: self.sheet,
            depth: self.depth + 1,
        }
    }
}

impl EvalPass<'_> {
    /// What shape checks know about the LAMBDA parameters of the calls in
    /// progress, for a formula whose defined names `names` reads.
    #[cfg(feature = "analysis")]
    pub(crate) fn shapes<'a>(&'a self, names: NameScope<'a>) -> Shapes<'a> {
        Shapes::of(self.results.call_frame(), names)
    }

    #[cfg(not(feature = "analysis"))]
    pub(crate) const fn shapes<'a>(&self, names: NameScope<'a>) -> Shapes<'a> {
        Shapes::top(names)
    }
}

fn literal_cell_value(strings: &StringStorage, kind: u8, payload: u64) -> Value {
    match kind {
        KIND_NUMBER => Value::number(payload_num(payload)),
        KIND_STRING => string_from_pool_ref(strings, payload_str_id(payload))
            .map(Value::text)
            .unwrap_or(Value::Error(FormulaError::Ref)),
        KIND_BOOL => Value::Bool(payload_num(payload) != 0.0),
        KIND_ERROR => Value::Error(FormulaError::of_payload(payload)),
        _ => Value::Blank,
    }
}

/// The calculated-slot encoding of a result value; text joins the pool.
pub(crate) fn calculated_slot(strings: &mut StringStorage, value: &Value) -> (u8, u64) {
    match value {
        Value::Number(number) => (KIND_NUMBER, encode_num(*number)),
        Value::Text(text) => (KIND_STRING, encode_str_id(strings.intern(text))),
        Value::Bool(flag) => (KIND_BOOL, encode_num(f64::from(*flag))),
        Value::Blank => (KIND_EMPTY, 0),
        Value::Error(error) => (KIND_ERROR, error.slot() as u64),
    }
}

/// The value a formula's cell holds for the formula's result. In Excel a
/// formula cell is never blank: a result that ends in an empty cell (`=C1`,
/// `INDEX` or a lookup that finds one, a gap in a spilled range) is the
/// number 0, and only `""` shows nothing. Functions that take the reference
/// as an argument (`ISBLANK(C1)`, `COUNTBLANK`) still see the blank, so this
/// applies only where a result becomes a cell's value.
#[inline]
pub(crate) fn cell_value(result: Value) -> Value {
    match result {
        Value::Blank => Value::Number(0.0),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => result,
    }
}

/// [`calculated_slot`] of a spilled element, which [`cell_value`] turns from
/// an empty cell into 0.
fn spilled_slot(strings: &mut StringStorage, value: &Value) -> (u8, u64) {
    match value {
        Value::Blank => (KIND_NUMBER, encode_num(0.0)),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {
            calculated_slot(strings, value)
        }
    }
}

/// A cell's value as a formula reads it between passes: its literal source,
/// or the stored result of its formula or of the spill that covers it.
#[cfg(feature = "analysis")]
pub(crate) fn settled_cell_value(
    sheet: &SheetData,
    strings: &StringStorage,
    row: usize,
    col: usize,
    slots: &FormulaStore,
) -> Value {
    if !sheet.cells.contains_cell(row, col) {
        return Value::Error(FormulaError::Ref);
    }
    let Some((source_kind, source_payload)) = sheet.cells.loaded_source_at(row, col) else {
        return Value::Error(FormulaError::Loading);
    };

    let index = sheet.cells.idx(row, col);
    let (kind, payload) = if source_kind == KIND_EMPTY {
        sheet
            .cells
            .calculated_cell_at(index)
            .unwrap_or((KIND_EMPTY, 0))
    } else {
        (source_kind, source_payload)
    };
    if kind != KIND_FORMULA {
        return literal_cell_value(strings, kind, payload);
    }

    if let Some(key) = cell_key(row, col) {
        if let Some(entry) = sheet.formulas.get(key, slots) {
            let error = formula_error_with_entry(sheet, key, Some(entry));
            return cached_formula_value(sheet, strings, index, error);
        }
    }
    match sheet.cells.calculated_error_at(index) {
        Some(error) => Value::Error(error),
        None => Value::number(sheet.cells.num_at(index)),
    }
}

/// Dense literal reads use one whole-grid source run; paged sources go through
/// `eval_at`, which owns their load-state checks.
#[derive(Clone, Copy)]
struct LiteralSources<'a> {
    sources: DenseSourceRun<'a>,
}

impl<'a> LiteralSources<'a> {
    fn new(sheet: &'a SheetData, depth: usize) -> Option<Self> {
        if depth >= FORMULA_RECURSION_LIMIT {
            return None;
        }

        sheet.cells.dense_sources().map(|sources| Self { sources })
    }

    #[inline]
    fn value_at(self, strings: &StringStorage, index: usize) -> Option<Value> {
        let (kind, payload) = self.sources.literal(index)?;
        Some(literal_cell_value(strings, kind, payload))
    }
}

/// One LET binding in scope during an expansion.
#[derive(Clone, Copy)]
struct LetBinding<'a> {
    name: &'a str,
    expression: &'a Ast,
    /// How many earlier bindings its expression can see.
    visible: usize,
    /// The slot its value is kept in.
    slot: u32,
    /// How many LAMBDAs enclose it inside the expansion.
    bound_in: u16,
}

/// The state of one LET expansion: the bindings in scope, the nodes written
/// so far (bounded by `LET_EXPANDED_NODE_LIMIT`), and the next free slot.
struct LetExpansion<'a> {
    bindings: Vec<LetBinding<'a>>,
    nodes: usize,
    next_slot: u32,
}

/// Expands a LET call into an expression tree where every binding use carries
/// the slot its value is kept in, and reports how many slots the tree holds.
pub(super) fn expand_let_ast(args: &[Ast]) -> Result<(Ast, u32), FormulaError> {
    let mut expansion = LetExpansion::with_capacity(args.len() / 2)?;
    let expanded = expansion.expand_args(args, 0)?;
    Ok((expanded, expansion.next_slot))
}

/// Expands every LET reachable from `ast`, for the analysis passes that read
/// the expansion: dependency collection, volatility and array bounds.
pub(crate) fn expand_let_reachable_ast(ast: &Ast) -> Result<Ast, FormulaError> {
    LetExpansion::with_capacity(4)?.expand_node(ast, 0)
}

pub(super) fn valid_let_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch == '.' || ch.is_ascii_alphanumeric())
}

/// The LET name `ast` uses, kept by a resolved use as well as a plain name.
fn used_let_name(ast: &Ast) -> Option<&str> {
    match ast {
        Ast::Name(name) => Some(name.as_ref()),
        Ast::LetName { name, .. } => Some(&**name),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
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
        | Ast::Array { .. } => None,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => None,
    }
}

impl<'a> LetExpansion<'a> {
    fn with_capacity(bindings: usize) -> Result<Self, FormulaError> {
        let mut list = Vec::new();
        list.try_reserve(bindings).map_err(|_| FormulaError::Num)?;
        Ok(Self {
            bindings: list,
            nodes: 0,
            next_slot: 0,
        })
    }

    /// The innermost binding in scope named `name`, ignoring case.
    fn binding(&self, name: &str) -> Option<LetBinding<'a>> {
        self.bindings
            .iter()
            .rev()
            .find(|binding| binding.name.eq_ignore_ascii_case(name))
            .copied()
    }

    #[allow(
        clippy::wildcard_enum_match_arm,
        reason = "two Ast variants exist only with the analysis feature, so a full list differs by build; every node other than a name rejects the LET"
    )]
    fn expand_args(&mut self, args: &'a [Ast], lambdas: u16) -> Result<Ast, FormulaError> {
        if args.len() < 3 || args.len().is_multiple_of(2) || args.len() / 2 > LET_BINDING_LIMIT {
            return Err(FormulaError::Value);
        }
        let original_len = self.bindings.len();
        for pair in args[..args.len() - 1].as_chunks::<2>().0 {
            // A resolved LET keeps each binding's name in its `LetName`.
            let name = match &pair[0] {
                Ast::Name(name) => name.as_ref(),
                Ast::LetName { name, .. } => &**name,
                _ => {
                    self.bindings.truncate(original_len);
                    return Err(FormulaError::Value);
                }
            };
            if !valid_let_name(name) {
                self.bindings.truncate(original_len);
                return Err(FormulaError::Value);
            }
            let binding = LetBinding {
                name,
                expression: &pair[1],
                visible: self.bindings.len(),
                slot: self.next_slot,
                bound_in: lambdas,
            };
            self.next_slot = self.next_slot.checked_add(1).ok_or(FormulaError::Num)?;
            self.bindings.push(binding);
        }
        let result = self.expand_node(&args[args.len() - 1], lambdas);
        self.bindings.truncate(original_len);
        result
    }

    fn count_node(&mut self) -> Result<(), FormulaError> {
        self.nodes = self.nodes.checked_add(1).ok_or(FormulaError::Num)?;
        if self.nodes > LET_EXPANDED_NODE_LIMIT {
            Err(FormulaError::Num)
        } else {
            Ok(())
        }
    }

    /// `binding`'s expression expanded where it was written, with only the
    /// bindings it can see, then moved under `lambdas` LAMBDAs.
    fn expand_binding(
        &mut self,
        binding: LetBinding<'a>,
        lambdas: u16,
    ) -> Result<Ast, FormulaError> {
        let hidden = self.bindings.split_off(binding.visible);
        let expanded = self.expand_node(binding.expression, binding.bound_in);
        self.bindings.extend(hidden);
        let mut result = expanded?;
        shift_parameters(&mut result, lambdas - binding.bound_in);
        Ok(result)
    }

    /// Expands the LET bindings `ast` uses. `lambdas` counts the LAMBDAs
    /// around `ast` inside the expansion: a binding copied under more LAMBDAs
    /// than it was written under has its parameter uses reach that many
    /// further out.
    fn expand_node(&mut self, ast: &'a Ast, lambdas: u16) -> Result<Ast, FormulaError> {
        // A resolved use expands like the name it keeps.
        if let Some(binding) = used_let_name(ast).and_then(|name| self.binding(name)) {
            let expression = self.expand_binding(binding, lambdas)?;
            return Ok(Ast::LetSlot {
                slot: binding.slot,
                expression: Box::new(expression),
            });
        }
        self.count_node()?;
        #[cfg(feature = "analysis")]
        if let Ast::UnknownFunc(call) = ast {
            if let Some(binding) = self.binding(&call.name) {
                return self.expand_bound_call(binding, &call.args, lambdas);
            }
        }
        self.expand_children(ast, lambdas)
    }

    /// A call of a LET-bound LAMBDA by its name, as a call of the expanded
    /// LAMBDA with the expanded arguments.
    #[cfg(feature = "analysis")]
    fn expand_bound_call(
        &mut self,
        binding: LetBinding<'a>,
        args: &'a [Ast],
        lambdas: u16,
    ) -> Result<Ast, FormulaError> {
        let mut invocation = vec![self.expand_binding(binding, lambdas)?];
        invocation.extend(self.expand_list(args, lambdas)?);
        Ok(Ast::UnknownFunc(Box::new(crate::calc::UnknownCall {
            name: analysis::lambda::CALL.into(),
            args: invocation.into(),
        })))
    }

    fn expand_list(&mut self, args: &'a [Ast], lambdas: u16) -> Result<Vec<Ast>, FormulaError> {
        args.iter()
            .map(|arg| self.expand_node(arg, lambdas))
            .collect()
    }

    /// `ast` with each child expanded.
    fn expand_children(&mut self, ast: &'a Ast, lambdas: u16) -> Result<Ast, FormulaError> {
        Ok(match ast {
            // The body sits one LAMBDA deeper; the expansion is this tree's own
            // definition.
            #[cfg(feature = "analysis")]
            Ast::Lambda(definition) => {
                let body = self.expand_node(&definition.body, lambdas + 1)?;
                Ast::Lambda(std::rc::Rc::new(crate::calc::LambdaDefinition {
                    parameters: definition.parameters.clone(),
                    body,
                }))
            }
            Ast::Func(Func::Let, args, _) => return self.expand_args(args, lambdas),
            Ast::Func(func, args, _) => Ast::call(*func, self.expand_list(args, lambdas)?.into()),
            Ast::UnknownFunc(call) => Ast::UnknownFunc(Box::new(crate::calc::UnknownCall {
                name: call.name.clone(),
                args: self.expand_list(&call.args, lambdas)?.into(),
            })),
            Ast::Bin(op, left, right, _) => Ast::bin(
                *op,
                Box::new(self.expand_node(left, lambdas)?),
                Box::new(self.expand_node(right, lambdas)?),
            ),
            Ast::Cmp(op, left, right, _) => Ast::cmp(
                *op,
                Box::new(self.expand_node(left, lambdas)?),
                Box::new(self.expand_node(right, lambdas)?),
            ),
            Ast::Neg(inner, _) => Ast::neg(Box::new(self.expand_node(inner, lambdas)?)),
            Ast::Pos(inner, _) => Ast::pos(Box::new(self.expand_node(inner, lambdas)?)),
            Ast::Percent(inner, _) => Ast::percent(Box::new(self.expand_node(inner, lambdas)?)),
            other => other.clone(),
        })
    }
}

/// Makes the parameter uses in `ast` that reach outside it reach `by`
/// LAMBDAs further out, for a copy placed under `by` more LAMBDAs.
#[cfg(feature = "analysis")]
fn shift_parameters(ast: &mut Ast, by: u16) {
    fn shift(ast: &mut Ast, by: u16, inside: u16) {
        match ast {
            Ast::Parameter { depth, .. } if *depth >= inside => *depth += by,
            Ast::Lambda(definition) => {
                shift(&mut std::rc::Rc::make_mut(definition).body, by, inside + 1);
            }
            Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Parameter { .. }
            | Ast::RegexPattern(_)
            | Ast::Name(_)
            | Ast::DefinedName(..)
            | Ast::UnresolvedStructured(_)
            | Ast::Structured(_)
            | Ast::Cell(..)
            | Ast::SheetCell(_)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::SheetRange(_)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::InvalidRef
            | Ast::Func(..)
            | Ast::UnknownFunc(_)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::LetSlot { .. }
            | Ast::LetName { .. }
            | Ast::Array(_) => {
                ast.fold_children_mut(&mut |child| {
                    shift(child, by, inside);
                    false
                });
            }
        }
    }
    if by > 0 {
        shift(ast, by, 0);
    }
}

#[cfg(not(feature = "analysis"))]
const fn shift_parameters(_ast: &mut Ast, _by: u16) {}

/// The match and search modes of XMATCH and XLOOKUP. A missing argument takes
/// its default, and an argument error is returned unchanged.
fn lookup_modes(
    match_mode_arg: Option<Value>,
    search_mode_arg: Option<Value>,
) -> Result<(i32, i32), FormulaError> {
    let match_mode = match match_mode_arg.as_ref().map(option_code).transpose()? {
        None => 0,
        Some(mode @ -1..=2) => mode,
        Some(_) => return Err(FormulaError::Value),
    };
    let search_mode = match search_mode_arg.as_ref().map(option_code).transpose()? {
        None => 1,
        Some(mode @ (-2 | -1 | 1 | 2)) => mode,
        Some(_) => return Err(FormulaError::Value),
    };
    Ok((match_mode, search_mode))
}

fn address_text(
    row: usize,
    col: usize,
    abs: i32,
    a1: bool,
    sheet: Option<&str>,
) -> Result<String, FormulaError> {
    if row >= SHEET_ROWS as usize || col >= SHEET_COLS as usize {
        return Err(FormulaError::Value);
    }
    let mut output = String::new();
    if let Some(sheet_name) = sheet {
        output.push('\'');
        output.push_str(&sheet_name.replace('\'', "''"));
        output.push_str("'!");
    }
    let row_absolute = matches!(abs, 1 | 2);
    let col_absolute = matches!(abs, 1 | 3);
    if a1 {
        if col_absolute {
            output.push('$');
        }
        // The check above keeps the column inside the sheet, so it fits in `u32`.
        write_col(col as u32, &mut output);
        if row_absolute {
            output.push('$');
        }
        output.push_str(&(row + 1).to_string());
    } else {
        if row_absolute {
            output.push('R');
            output.push_str(&(row + 1).to_string());
        } else {
            output.push_str("R[");
            output.push_str(&(row + 1).to_string());
            output.push(']');
        }
        if col_absolute {
            output.push('C');
            output.push_str(&(col + 1).to_string());
        } else {
            output.push_str("C[");
            output.push_str(&(col + 1).to_string());
            output.push(']');
        }
    }
    Ok(output)
}

struct SpillChange {
    sheet: usize,
    sequence: usize,
    cells: Vec<(u32, u32)>,
    /// How many leading `cells` are spill output. The rest is the anchor,
    /// which a reader evaluates on demand, so runtime readers ignore it.
    output_cells: usize,
}

/// The bounding range of some cells of one sheet, or `None` without cells.
fn cells_bounds(sheet: usize, cells: &[(u32, u32)]) -> Option<CellRange> {
    let (&(row, col), rest) = cells.split_first()?;
    let first = CellRange::new(sheet as u32, row, col, row, col);
    Some(rest.iter().fold(first, |bounds, &(row, col)| {
        range_union(bounds, CellRange::new(sheet as u32, row, col, row, col))
    }))
}

/// The bounding range of two ranges on the same sheet.
fn range_union(left: CellRange, right: CellRange) -> CellRange {
    CellRange::new(
        left.sheet,
        left.row_start.min(right.row_start),
        left.col_start.min(right.col_start),
        left.row_end.max(right.row_end),
        left.col_end.max(right.col_end),
    )
}

const fn ranges_intersect(left: CellRange, right: CellRange) -> bool {
    left.sheet == right.sheet
        && spans_overlap(left.row_start, left.row_end, right.row_start, right.row_end)
        && spans_overlap(left.col_start, left.col_end, right.col_start, right.col_end)
}

/// Whether the inclusive spans `first_start..=first_end` and
/// `second_start..=second_end` share a value.
const fn spans_overlap(
    first_start: u32,
    first_end: u32,
    second_start: u32,
    second_end: u32,
) -> bool {
    first_start <= second_end && second_start <= first_end
}

/// One bounding range per sheet that covers every range of `ranges`.
fn sheet_envelopes(ranges: impl IntoIterator<Item = CellRange>) -> Vec<CellRange> {
    let mut envelopes: Vec<CellRange> = Vec::new();
    for range in ranges {
        match envelopes
            .iter_mut()
            .find(|envelope| envelope.sheet == range.sheet)
        {
            Some(envelope) => *envelope = range_union(*envelope, range),
            None => envelopes.push(range),
        }
    }
    envelopes
}

/// A formula that may have read a spill output changed after it was
/// evaluated.
struct StaleReader {
    reader: AbsCellKey,
    /// The sequence of the latest such change.
    changed_at: usize,
    /// Only merged runtime reads cover the change, so the reader may not
    /// have read it.
    approximate: bool,
}

/// The spill outputs changed in one round, sorted by sheet and first row,
/// with a max tree over their last rows. A read visits only outputs whose
/// row band meets its own, so checking n readers against m changes costs
/// about (n + k) log m for k row-overlapping pairs instead of n * m.
struct ChangedOutputs {
    outputs: Vec<(CellRange, usize)>,
    /// Node `i` holds the largest last row below it; its children are `2i`
    /// and `2i + 1`, and leaf `leaves + k` is output `k`.
    last_rows: Vec<u32>,
    leaves: usize,
}

impl ChangedOutputs {
    fn new(changes: &[SpillChange]) -> Self {
        let mut outputs: Vec<(CellRange, usize)> = changes
            .iter()
            .filter_map(|change| {
                let bounds = cells_bounds(change.sheet, &change.cells[..change.output_cells])?;
                Some((bounds, change.sequence))
            })
            .collect();
        sort_by_key96(&mut outputs, |(bounds, _)| {
            key96(0, bounds.sheet, bounds.row_start)
        });

        let leaves = outputs.len().next_power_of_two();
        let mut last_rows = vec![0; leaves * 2];
        for (index, (bounds, _)) in outputs.iter().enumerate() {
            last_rows[leaves + index] = bounds.row_end;
        }
        for node in (1..leaves).rev() {
            last_rows[node] = last_rows[2 * node].max(last_rows[2 * node + 1]);
        }

        Self {
            outputs,
            last_rows,
            leaves,
        }
    }

    /// The latest change among the outputs that meet `read`.
    fn latest_meeting(&self, read: CellRange) -> Option<usize> {
        // Outputs of the read's sheet that start at or above its last row;
        // the tree then skips those that end above its first row.
        let first = self
            .outputs
            .partition_point(|(bounds, _)| bounds.sheet < read.sheet);
        let end = self.outputs.partition_point(|(bounds, _)| {
            (bounds.sheet, bounds.row_start) <= (read.sheet, read.row_end)
        });

        let mut latest = None;
        if first < end {
            self.visit(1, (0, self.leaves), (first, end), read, &mut latest);
        }
        latest
    }

    fn visit(
        &self,
        node: usize,
        (start, stop): (usize, usize),
        (first, end): (usize, usize),
        read: CellRange,
        latest: &mut Option<usize>,
    ) {
        if stop <= first || end <= start || self.last_rows[node] < read.row_start {
            return;
        }

        if stop - start == 1 {
            let (bounds, sequence) = self.outputs[start];
            if ranges_intersect(read, bounds) {
                *latest = (*latest).max(Some(sequence));
            }
            return;
        }

        let middle = start + (stop - start) / 2;
        self.visit(2 * node, (start, middle), (first, end), read, latest);
        self.visit(2 * node + 1, (middle, stop), (first, end), read, latest);
    }
}

/// Runtime readers whose recorded reads meet a spill output changed in this
/// round, each with the latest such change.
fn stale_runtime_readers(
    readers: &FxHashMap<AbsCellKey, RuntimeReads>,
    outputs: &ChangedOutputs,
) -> Vec<StaleReader> {
    readers
        .iter()
        .filter_map(|(&reader, reads)| {
            reads
                .ranges
                .iter()
                .filter_map(|&read| outputs.latest_meeting(read))
                .max()
                .map(|changed_at| StaleReader {
                    reader,
                    changed_at,
                    approximate: reads.merged,
                })
        })
        .collect()
}

impl CellStore {
    pub(crate) fn recompute_sheet(&mut self, sheet: usize) {
        self.recompute_seed_sheets(&[sheet]);
    }

    /// The edit barrier. Any source change recalculates every volatile formula
    /// in the workbook, host functions registered as volatile included, so
    /// sheets that hold volatile formulas join the seeds even when only
    /// another sheet changed. A barrier without changes does no work,
    /// volatile formulas included.
    pub(crate) fn recompute_changed(&mut self) {
        let mut seeds: Vec<usize> = self
            .sheets
            .iter()
            .enumerate()
            .filter_map(|(sheet, data)| data.formulas.has_dirty().then_some(sheet))
            .collect();

        if !seeds.is_empty() {
            seeds.extend(self.sheets.iter().enumerate().filter_map(|(sheet, data)| {
                (data.formulas.has_volatile() && !data.formulas.has_dirty()).then_some(sheet)
            }));
            #[cfg(feature = "host-functions")]
            {
                seeds = self.with_custom_volatile_seeds(seeds);
            }
        }

        self.recompute_seed_sheets(&seeds);
    }

    /// The host clock barrier: recalculates every volatile formula and its
    /// dependents at the instant the host already stored. Pending source
    /// changes of those sheets join the same pass.
    pub(crate) fn recompute_volatile_formulas(&mut self) {
        let volatile_sheets: Vec<usize> = self
            .sheets
            .iter()
            .enumerate()
            .filter_map(|(sheet, data)| data.formulas.has_volatile().then_some(sheet))
            .collect();
        #[cfg(feature = "host-functions")]
        let seeds = self.with_custom_volatile_seeds(volatile_sheets);
        #[cfg(not(feature = "host-functions"))]
        let seeds = volatile_sheets;

        self.recompute_at_volatile_serial(&seeds);
    }

    /// Recalculates the formulas that the dirty cells of the `seeds` sheets
    /// affect. A pass with volatile formulas reads the host clock once, as
    /// Excel does, so all NOW and TODAY formulas of the pass see the same
    /// instant. A pass without volatile formulas never reads the clock.
    pub(crate) fn recompute_seed_sheets(&mut self, seeds: &[usize]) {
        // Without formulas or pivot tables an edit can change no calculated
        // value, so the barrier only ends the pass. Doing that here keeps the
        // formula pass, the largest function of the engine, out of plain value
        // edits: a WebAssembly runtime that sees it run on every edit compiles
        // it while the host edits a data grid.
        if self.pivots.is_none() && !self.has_formulas() {
            self.finish_formula_free_pass(seeds);
            return;
        }

        let has_volatile = seeds.iter().any(|&sheet| {
            self.sheets
                .get(sheet)
                .is_some_and(|data| data.formulas.has_volatile())
        });
        if has_volatile {
            let serial = host_clock_serial();
            if serial.is_finite() {
                self.volatile_serial = serial;
            }

            // Runtime references can reach another volatile sheet without a
            // static graph edge. Evaluate both in one pass to expose cycles.
            let mut volatile_seeds = seeds.to_vec();
            volatile_seeds.extend(self.sheets.iter().enumerate().filter_map(|(sheet, data)| {
                (data.formulas.has_volatile() && !seeds.contains(&sheet)).then_some(sheet)
            }));
            self.recompute_at_volatile_serial(&volatile_seeds);
            return;
        }

        self.recompute_at_volatile_serial(seeds);
    }

    /// Recalculates the formulas of `seeds`, then the pivot tables whose
    /// sources or outputs the pass changed (the default engine places saved
    /// output). A workbook without pivots skips the pivot step entirely.
    fn recompute_at_volatile_serial(&mut self, seeds: &[usize]) {
        self.recompute_formulas(seeds);

        if self.pivots.is_some() {
            self.settle_pivots();
        }
    }

    /// Ends a pass for `sheets`. The pivot step first records which source
    /// rows and output blockers the pass changed, because finishing clears
    /// the dirty seeds.
    fn finish_recompute<I>(&mut self, sheets: I, affected: Option<&FormulaWork>)
    where
        I: IntoIterator<Item = usize> + Clone,
    {
        if let (Some(changes), Some(work)) = (self.recalculation.as_deref_mut(), affected) {
            for key in work.keys(&self.formula_slots) {
                changes.cell(key.sheet, key.row, key.col);
            }
        }
        if self.pivots.is_some() {
            self.capture_pivot_changes(sheets.clone(), affected);
        }

        for sheet in sheets {
            if let Some(data) = self.sheets.get_mut(sheet) {
                if let Some(changes) = self.recalculation.as_deref_mut() {
                    changes.dirty_seeds(sheet, data);
                }
                data.finish_recompute();
            }
        }
    }

    fn has_formulas(&self) -> bool {
        self.sheets.iter().any(|sheet| !sheet.formulas.is_empty())
    }

    /// Ends a pass of a workbook without formulas. No formula reads the edited
    /// values, so the pass only clears the dirty seeds and drops the formula
    /// state: the dependency index, the formula store and the results of the
    /// last pass, with their cached range sums.
    fn finish_formula_free_pass(&mut self, seeds: &[usize]) {
        self.finish_recompute(seeds.iter().copied(), None);
        self.graph.invalidate();
        self.formula_slots = FormulaStore::default();
        self.formula_results = None;
    }

    /// Recalculates the formulas that the dirty cells of the `seeds` sheets
    /// affect. It does not settle pivot tables, which is why the pivot settle
    /// loops call it between their own steps.
    pub(crate) fn recompute_formulas(&mut self, seeds: &[usize]) {
        if seeds.is_empty() {
            return;
        }

        if !self.has_formulas() {
            self.finish_formula_free_pass(seeds);
            return;
        }

        let _iteration_pass = IterationPassGuard::begin(self.iteration.is_some());

        let mut memo = self.formula_results.take().unwrap_or_default();
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        self.formula_slots.release_retired();
        let mut affected = collect_affected_formulas(
            &self.sheets,
            &self.formula_slots,
            seeds,
            index,
            memo.take_work(),
        );

        for &sheet in seeds {
            let data = &self.sheets[sheet];

            // A dirty cell inside a spilled range invalidates that anchor.
            match data.formulas.dirty_seeds() {
                DirtySeeds::All => {
                    for anchor in data.spill.anchors() {
                        affected.select(&self.sheets, AbsCellKey::from_local(sheet, anchor));
                    }
                }
                DirtySeeds::Cells(cells) => data.spill.for_each_anchor_covering(cells, |anchor| {
                    affected.select(&self.sheets, AbsCellKey::from_local(sheet, anchor));
                }),
                DirtySeeds::Ranges(rects) => {
                    data.spill.for_each_anchor_intersecting(rects, |anchor| {
                        affected.select(&self.sheets, AbsCellKey::from_local(sheet, anchor));
                    })
                }
            }
        }

        if affected.is_empty() {
            self.finish_recompute(seeds.iter().copied(), None);
            memo.finish(affected);
            self.formula_results = Some(memo);
            return;
        }

        let found_cycle = self.graph.index().is_some_and(|index| {
            seed_dependency_depth_errors(
                &self.sheets,
                &self.formula_slots,
                &affected,
                index,
                &mut memo,
            )
        });

        let mut processed_arrays: FxHashSet<AbsCellKey> = FxHashSet::default();

        if self
            .graph
            .index()
            .is_some_and(|index| !index.has_dynamic_arrays())
        {
            if self.independent_pass() {
                self.evaluate_independent_pass(&affected, &mut memo);
            } else {
                self.evaluate_selected(&affected, &mut memo, found_cycle);
            }

            self.finish_recompute(seeds.iter().copied(), Some(&affected));
            memo.finish(affected);
            self.formula_results = Some(memo);

            return;
        }

        self.flush_seeded(&mut memo);
        if let Some(limits) = self.iteration.as_deref().copied().filter(|_| found_cycle) {
            self.settle_circular_references(&affected, &mut memo, limits, false);
        }

        let mut seeded_sheets: FxHashSet<usize> = seeds.iter().copied().collect();
        let mut spill_work = 0usize;

        // Spills are evaluated in cell order, so a spill can read another
        // spill before that one is installed. `evaluated_at` and the change
        // log find readers that ran before a spill they read changed, and the
        // next pass evaluates them again. A reader that keeps coming back
        // reads its own output through other spills: that is a cycle.
        let mut sequence = 0usize;
        let mut evaluated_at: FxHashMap<AbsCellKey, usize> = FxHashMap::default();
        let mut requeued: FxHashMap<AbsCellKey, usize> = FxHashMap::default();
        // Requeues caused only by merged runtime reads cannot prove a cycle;
        // they are capped per reader instead.
        let mut approximately_requeued: FxHashMap<AbsCellKey, usize> = FxHashMap::default();
        let mut approximate_requeues = 0usize;
        let mut cyclic: FxHashSet<AbsCellKey> = FxHashSet::default();
        // Ranges that OFFSET and INDIRECT resolved to in each anchor's last
        // evaluation of this pass. The graph does not list them, so a spill
        // change inside one makes that anchor stale. Dropped with the pass.
        let mut runtime_readers: FxHashMap<AbsCellKey, RuntimeReads> = FxHashMap::default();
        // The spill each anchor held before it runs again, reused by every anchor.
        let mut vacated_spill = VacatedSpill::default();

        loop {
            let mut pending: Vec<(AbsCellKey, bool)> = affected
                .keys(&self.formula_slots)
                .filter(|key| !processed_arrays.contains(key))
                .filter_map(|key| {
                    let entry = self
                        .sheets
                        .get(key.sheet as usize)?
                        .formulas
                        .get(key.local(), &self.formula_slots)?;

                    if !entry.produces_array() {
                        return None;
                    }

                    let ast = entry.ast.as_ref()?;
                    let mut pass = EvalPass {
                        affected: &affected,
                        results: &mut memo,
                    };
                    self.dynamic_array_bound(ast, key.sheet as usize, &mut pass)
                        .is_some()
                        .then(|| (key, entry.has_spill_refs()))
                })
                .collect();

            if pending.is_empty() {
                break;
            }

            sort_by_key96(&mut pending, |(key, ..)| key96(key.sheet, key.row, key.col));

            let mut changed_sheets = FxHashSet::default();
            let mut spill_changes: Vec<SpillChange> = Vec::new();

            for (key, has_spill_refs) in pending {
                let Some(id) = self.formula_id(key) else {
                    continue;
                };
                // The entry is read in place: evaluating anchors changes
                // values and spills, never formulas.
                let Some(stored_ast) = self
                    .formula_slots
                    .get(id)
                    .and_then(|entry| entry.ast.as_ref())
                else {
                    continue;
                };
                processed_arrays.insert(key);
                sequence += 1;
                evaluated_at.insert(key, sequence);

                let local = key.local();
                let output_sheet = key.sheet as usize;
                let data = &mut self.sheets[output_sheet];
                let vacated_range = data
                    .spill
                    .vacate(local, &mut data.cells, &mut vacated_spill);

                memo.unsettle(id);
                let mut pass = EvalPass {
                    affected: &affected,
                    results: &mut memo,
                };
                let _origin = FormulaOriginGuard::push(local);
                pass.results.visiting.insert(id);
                if self.iteration.is_some() {
                    iteration::enter_runtime_formula(key);
                }
                #[cfg(test)]
                FORMULA_EVALUATIONS.with(|count| count.set(count.get() + 1));
                let enclosing_reads = has_spill_refs.then(start_runtime_reads);
                let resolved;
                let ast = if has_spill_refs {
                    resolved = self.resolve_spill_refs(stored_ast, output_sheet, &mut pass, 0);
                    &resolved
                } else {
                    stored_ast
                };

                let evaluated = match self.dynamic_array_bound(ast, output_sheet, &mut pass) {
                    _ if cyclic.contains(&key) => Err(FormulaError::Cycle),
                    Some(Ok(bound)) => match dynamic_recompute_within_limit(spill_work, bound) {
                        Some(total) => {
                            spill_work = total;
                            let _origin = FormulaOriginGuard::push(local);
                            // After its spill references resolve, an
                            // expression such as a LET over one cell can leave
                            // no array expression; its scalar value is the
                            // result.
                            let evaluated =
                                match self.eval_dynamic_array(ast, output_sheet, &mut pass, 0) {
                                    Some(result) => result,
                                    None if has_spill_refs => {
                                        match self.eval_ast(ast, output_sheet, &mut pass, 0) {
                                            Value::Error(error) => Err(error),
                                            value @ (Value::Number(_)
                                            | Value::Text(_)
                                            | Value::Bool(_)
                                            | Value::Blank) => {
                                                Ok(EvalMatrix::new(1, 1, vec![value]))
                                            }
                                        }
                                    }
                                    None => Err(FormulaError::Value),
                                };

                            // A bound is an upper limit except for shapes known
                            // only after evaluation (OFFSET, INDIRECT); charge
                            // whatever the result holds beyond it. An overrun
                            // spends the whole budget, so later formulas of the
                            // pass fail before reading their ranges.
                            evaluated.and_then(|matrix| {
                                let excess = matrix.values.len().saturating_sub(bound);
                                if let Some(total) =
                                    dynamic_recompute_within_limit(spill_work, excess)
                                {
                                    spill_work = total
                                } else {
                                    spill_work = usize::MAX;
                                    return Err(FormulaError::Num);
                                }
                                Ok(matrix)
                            })
                        }
                        None => Err(FormulaError::Num),
                    },
                    Some(Err(error)) => Err(error),
                    // Resolving a missing spill removes its array marker.
                    // Keep the scalar expression's error instead of replacing it.
                    None => match self.eval_ast(ast, output_sheet, &mut pass, 0) {
                        Value::Error(error) => Err(error),
                        // A runtime reference that resolved to one cell can
                        // leave a scalar expression; its value is the result.
                        value @ (Value::Number(_)
                        | Value::Text(_)
                        | Value::Bool(_)
                        | Value::Blank)
                            if has_spill_refs =>
                        {
                            Ok(EvalMatrix::new(1, 1, vec![value]))
                        }
                        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                            Err(FormulaError::Value)
                        }
                    },
                };
                pass.results.visiting.remove(id);
                if let Some(enclosing) = enclosing_reads {
                    let reads = finish_runtime_reads(enclosing);
                    if reads.ranges.is_empty() {
                        runtime_readers.remove(&key);
                    } else {
                        runtime_readers.insert(key, reads);
                    }
                }

                let changed = match evaluated {
                    // A reference that resolved to one cell is a plain value,
                    // as in Excel: it owns no spill cell and spends none of
                    // the spill-owner budget.
                    Ok(matrix) if has_spill_refs && matrix.values.len() == 1 => {
                        let data = &mut self.sheets[output_sheet];
                        if data.spill.attempt(local).is_some() {
                            data.spill.forget(local, &mut data.cells);
                        }
                        pass.results.pull(id, cell_value(matrix.into_first()));
                        Vec::new()
                    }
                    result => self.install_spill_result(key, result, &vacated_spill, pass.results),
                };
                if self.iteration.is_some() {
                    if let Some(value) = self.finish_runtime_formula(key, &mut pass) {
                        pass.results.pull(id, value);
                    }
                }
                // The anchor and any formula it pulled are written before the
                // next anchor runs, after its spill is installed.
                self.flush_pulled(&mut memo);

                // Formulas that use `A1#` read only the anchor cell. The anchor
                // counts as changed when its spill range or spilled cells
                // changed. A new anchor value alone needs no notice: a reader
                // evaluates the anchor formula on demand when it reads it.
                let installed_range = self.sheets[output_sheet].spill.installed(local);

                // Attempts blocked by the vacated range may spill now. A spill
                // that comes back over the same range blocks them exactly as
                // before, and a one-cell spill vacates only its anchor, which
                // keeps its formula; skipping the scan then keeps recalculating
                // many volatile spills (OFFSET, INDIRECT) linear.
                if let Some(vacated) = vacated_range
                    .filter(|range| installed_range != Some(*range) && !range.is_anchor_only())
                {
                    let colliding = self.sheets[output_sheet]
                        .spill
                        .anchors_colliding_with(local, vacated);

                    for anchor in colliding {
                        let dependent = AbsCellKey::from_local(output_sheet, anchor);
                        affected.select(&self.sheets, dependent);
                        processed_arrays.remove(&dependent);
                    }
                }

                // The install reported the cells whose value changed; the
                // vacated cells it did not write back were cleared.
                let cleared = vacated_spill.cleared_outside(installed_range);
                if !cleared.is_empty() {
                    spill_changes.push(SpillChange {
                        sheet: output_sheet,
                        sequence,
                        output_cells: cleared.len(),
                        cells: cleared.clone(),
                    });
                    self.record_recalculated_cells(output_sheet, &cleared);
                    self.sheets[output_sheet].formulas.mark_cells_dirty(cleared);
                    changed_sheets.insert(output_sheet);
                    seeded_sheets.insert(output_sheet);
                }

                if installed_range != vacated_range || !changed.is_empty() {
                    let mut cells = changed.clone();
                    cells.push(local);
                    spill_changes.push(SpillChange {
                        sheet: output_sheet,
                        sequence,
                        cells,
                        output_cells: changed.len(),
                    });
                }

                if !changed.is_empty() {
                    self.record_recalculated_cells(output_sheet, &changed);
                    self.sheets[output_sheet].formulas.mark_cells_dirty(changed);
                    changed_sheets.insert(output_sheet);
                    seeded_sheets.insert(output_sheet);
                }
            }

            let Some(index) = self.graph.index() else {
                self.flush_pulled(&mut memo);
                memo.finish(affected);
                self.formula_results = Some(memo);
                return;
            };

            for changed_sheet in changed_sheets {
                affected.extend(collect_affected_formulas(
                    &self.sheets,
                    &self.formula_slots,
                    &[changed_sheet],
                    index,
                    FormulaWork::default(),
                ));
            }

            let mut stale_readers = Vec::new();
            if !runtime_readers.is_empty() {
                let outputs = ChangedOutputs::new(&spill_changes);
                stale_readers.extend(stale_runtime_readers(&runtime_readers, &outputs));
            }
            for change in spill_changes {
                stale_readers.extend(
                    direct_readers(index, &self.formula_slots, change.sheet, &change.cells)
                        .into_iter()
                        .map(|reader| StaleReader {
                            reader,
                            changed_at: change.sequence,
                            approximate: false,
                        }),
                );
            }

            for stale in stale_readers {
                let reader = stale.reader;
                let is_stale = evaluated_at
                    .get(&reader)
                    .is_some_and(|&evaluated| evaluated < stale.changed_at);

                if !is_stale || cyclic.contains(&reader) || !processed_arrays.contains(&reader) {
                    continue;
                }

                if stale.approximate {
                    let count = approximately_requeued.entry(reader).or_insert(0);
                    if *count >= affected.len() {
                        continue;
                    }
                    *count += 1;
                    approximate_requeues += 1;
                } else {
                    let count = requeued.entry(reader).or_insert(0);
                    *count += 1;

                    // Without a cycle, a reader comes back at most once per
                    // spill in front of it, plus once per approximate
                    // requeue, whose new output it may read.
                    if *count > affected.len() + approximate_requeues {
                        cyclic.insert(reader);
                    }
                }

                processed_arrays.remove(&reader);
            }

            if self.iteration.is_some() {
                seed_additional_depth_errors(
                    &self.sheets,
                    &self.formula_slots,
                    &affected,
                    index,
                    &mut memo,
                );
            } else {
                seed_dependency_depth_errors(
                    &self.sheets,
                    &self.formula_slots,
                    &affected,
                    index,
                    &mut memo,
                );
            }
            self.flush_seeded(&mut memo);
        }

        let found_cycle = self.graph.index().is_some_and(|index| {
            if self.iteration.is_some() {
                seed_additional_depth_errors(
                    &self.sheets,
                    &self.formula_slots,
                    &affected,
                    index,
                    &mut memo,
                )
            } else {
                seed_dependency_depth_errors(
                    &self.sheets,
                    &self.formula_slots,
                    &affected,
                    index,
                    &mut memo,
                )
            }
        });

        self.evaluate_selected(&affected, &mut memo, found_cycle);

        self.finish_recompute(seeded_sheets.iter().copied(), Some(&affected));
        memo.finish(affected);
        self.formula_results = Some(memo);
    }

    fn install_spill_result(
        &mut self,
        key: AbsCellKey,
        result: Result<EvalMatrix, FormulaError>,
        vacated: &VacatedSpill,
        results: &mut FormulaResults,
    ) -> Vec<(u32, u32)> {
        let sheet = key.sheet as usize;
        let local = key.local();
        let Some(id) = self.formula_id(key) else {
            return Vec::new();
        };
        let matrix = match result {
            Ok(matrix) => matrix,
            Err(error) => {
                let data = &mut self.sheets[sheet];
                data.spill.forget(local, &mut data.cells);
                results.pull(id, Value::Error(error));
                return Vec::new();
            }
        };
        let Some(range) = SpillRange::new(local, matrix.rows, matrix.cols) else {
            let data = &mut self.sheets[sheet];
            data.spill.forget(local, &mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        };
        let data = &mut self.sheets[sheet];
        if let Err(error) = data.spill.admit(range, &mut data.cells, &data.formulas) {
            results.pull(id, Value::Error(error));
            return Vec::new();
        }

        let current_owner_cells = self.sheets.iter().try_fold(0usize, |total, data| {
            total.checked_add(data.spill.owner_count())
        });
        let within_budget = current_owner_cells
            .and_then(|total| total.checked_add(matrix.values.len()))
            .is_some_and(|owners| {
                owners <= self.spill_owner_cell_limit && spill_ownership_within_budget(owners)
            });
        let data = &mut self.sheets[sheet];
        if !within_budget {
            data.spill.compact(&mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        }
        if !data.spill.reserve(range, &mut data.cells) {
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        }

        let first = cell_value(matrix.values.first().cloned().unwrap_or(Value::Blank));
        results.pull(id, first);
        let strings = &mut self.strings;
        let value_at = |offset: usize| spilled_slot(strings, &matrix.values[offset]);
        if vacated.owned_cells() == 0 {
            data.spill.install(range, &mut data.cells, value_at)
        } else {
            data.spill
                .reinstall(range, &mut data.cells, vacated, value_at)
        }
    }

    /// Whether no selected formula can read another one during the pass: no
    /// static formula-to-formula reads, no runtime references (`OFFSET` and
    /// `INDIRECT` are volatile) and no iteration. Each formula then reads
    /// only stored values, so its result can go to storage at once.
    fn independent_pass(&self) -> bool {
        self.iteration.is_none()
            && !self.formula_slots.has_volatile()
            && self
                .graph
                .index()
                .is_some_and(|index| !index.has_formula_dependencies())
    }

    /// Evaluates each selected formula once and writes its result to storage
    /// at once: no pass result table, active-call bits or second write loop.
    fn evaluate_independent_pass(&mut self, affected: &FormulaWork, memo: &mut FormulaResults) {
        for id in affected.ids() {
            let mut pass = EvalPass {
                affected,
                results: memo,
            };
            let result = self.eval_formula_body(id, &mut pass, 0);
            self.store_formula_result(id, result);
        }
    }

    /// Writes the pulled results to storage and marks them settled. Most
    /// formulas pull nothing, so the check stays inline and the loop does not.
    #[inline]
    pub(super) fn flush_pulled(&mut self, results: &mut FormulaResults) {
        if results.has_pulled() {
            self.write_pulled(results);
        }
    }

    #[inline(never)]
    fn write_pulled(&mut self, results: &mut FormulaResults) {
        while let Some((id, result)) = results.pop_pulled() {
            self.settle_result(id, result, results);
        }
    }

    /// Writes the errors the depth walk seeded. With iteration on, `#CYCLE!`
    /// results wait in the pulled list: the component pass replaces them and
    /// starts from the values the cells held before this pass.
    fn flush_seeded(&mut self, results: &mut FormulaResults) {
        if !results.seeded.is_empty() {
            self.write_seeded(results);
        }
    }

    #[inline(never)]
    fn write_seeded(&mut self, results: &mut FormulaResults) {
        let mut seeded = std::mem::take(&mut results.seeded);
        let iterating = self.iteration.is_some();
        for &(id, error) in &seeded {
            if iterating && error == FormulaError::Cycle {
                results.pull(id, Value::Error(error));
            } else {
                self.settle_result(id, Value::Error(error), results);
            }
        }
        // Hand the emptied buffer back, so the next pass reuses its capacity.
        seeded.clear();
        results.seeded = seeded;
    }

    /// Evaluates every selected formula once, each after the formulas it
    /// reads, and writes its result before the next one runs.
    fn evaluate_selected(
        &mut self,
        affected: &FormulaWork,
        results: &mut FormulaResults,
        found_cycle: bool,
    ) {
        self.flush_seeded(results);
        match self.iteration.as_deref().copied() {
            Some(limits) if found_cycle => {
                self.settle_circular_references(affected, results, limits, true)
            }
            _ => self.flush_pulled(results),
        }
        if results.ordered {
            // The walk lists every selected formula it did not resolve to an
            // error, and those errors are already written.
            let order = std::mem::take(&mut results.order);
            for &id in &order {
                self.evaluate_one(id, affected, results);
            }
            results.order = order;
        } else {
            for id in affected.ids() {
                self.evaluate_one(id, affected, results);
            }
        }
    }

    /// Evaluates `id` unless this pass already has its result, then writes it
    /// and any formula it pulled.
    pub(super) fn evaluate_one(
        &mut self,
        id: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        // Between top-level formulas only iteration's seeded cycles wait in
        // the pulled list, so most checks need only the settled bit.
        if results.is_settled(id) || (results.has_pulled() && results.has(id)) {
            return;
        }
        let mut pass = EvalPass { affected, results };
        if self.iteration.is_some() {
            let _ = self.eval_formula_id(id, &mut pass, 0);
        } else {
            // Without iteration nothing on the evaluation path needs this
            // result before it is written, so it goes straight to the cell.
            pass.results.visiting.insert(id);
            let result = self.eval_formula_body(id, &mut pass, 0);
            pass.results.visiting.remove(id);
            self.settle_result(id, result, results);
        }
        self.flush_pulled(results);
    }

    /// Writes `id`'s result and marks it settled for this pass. One
    /// out-of-line copy serves every writer; the call is small next to the
    /// evaluation it follows.
    #[inline(never)]
    pub(super) fn settle_result(
        &mut self,
        id: FormulaId,
        result: EvalResult,
        results: &mut FormulaResults,
    ) {
        self.store_formula_result(id, result);
        results.settle(id);
    }

    fn store_formula_result(&mut self, id: FormulaId, result: EvalResult) {
        // A pass already owns the id; only liveness needs checking at write-back.
        if self.formula_slots.get(id).is_none() {
            return;
        }

        let Some(key) = self.formula_slots.location(id) else {
            return;
        };

        let interned = match &result {
            Value::Text(text) => Some(self.intern(text)),
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
        };
        let sheet = key.sheet as usize;
        let Some(data) = self.sheets.get_mut(sheet) else {
            return;
        };

        let (row, col) = key.local();
        if !data.cells.contains_cell(row as usize, col as usize) {
            return;
        }

        let index = data.cells.idx(row as usize, col as usize);

        let (kind, payload) = match result {
            Value::Number(value) => (KIND_NUMBER, encode_num(value)),
            Value::Text(_) => (KIND_STRING, interned.map_or(0, encode_str_id)),
            Value::Bool(value) => (KIND_BOOL, encode_num(f64::from(value))),
            Value::Blank => (KIND_EMPTY, 0),
            Value::Error(error) => (KIND_ERROR, error.slot() as u64),
        };

        assert!(
            data.cells.set_derived(index, kind, payload),
            "calculated overlay allocation failed"
        );
    }

    pub(crate) fn eval_at(
        &self,
        at: EvalAt,
        row: usize,
        col: usize,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if depth > FORMULA_RECURSION_LIMIT {
            return Value::Error(FormulaError::Num);
        }

        let Some(s) = self.sheets.get(sheet) else {
            return Value::Error(FormulaError::Ref);
        };
        if !s.cells.contains_cell(row, col) {
            return Value::Error(FormulaError::Ref);
        }

        let Some((source_kind, source_payload)) = s.cells.loaded_source_at(row, col) else {
            return Value::Error(FormulaError::Loading);
        };

        let i = s.cells.idx(row, col);
        // Literal sources cannot be shadowed by calculated output. Decode their
        // payload directly instead of resolving the overlay a second time.
        let (kind, payload) = if source_kind == KIND_EMPTY {
            s.cells.calculated_cell_at(i).unwrap_or((KIND_EMPTY, 0))
        } else {
            (source_kind, source_payload)
        };

        // A literal value needs no formula or calculated-error lookup.
        if kind != KIND_FORMULA {
            debug_assert!(
                cell_key(row, col).is_none_or(|key| { !s.formulas.contains(key) }),
                "a cell stored as a literal has no formula"
            );
            return literal_cell_value(&self.strings, kind, payload);
        }

        if let Some(key) = cell_key(row, col) {
            if let Some(id) = s.formulas.id(key) {
                // A formula this pass settled has its result in its cell
                // already; iteration still records the read.
                if pass.affected.contains(id) {
                    if !pass.results.is_settled(id) {
                        // A formula evaluated inside a shifted read, such as
                        // a dependency a defined name reads before the pass
                        // has computed it, reads its own references where
                        // they are written. Top-level evaluations start
                        // unshifted.
                        if reference_shift() != (0, 0) {
                            return self.eval_unshifted_family(id, pass, depth + 1);
                        }
                        return self.eval_formula_id(id, pass, depth + 1);
                    }
                    if self.iteration.is_some() {
                        iteration::record_iteration_read(AbsCellKey::from_local(sheet, key));
                    }
                    // This pass wrote the whole result, errors included, to
                    // the calculated slot, so no source-error lookup is needed.
                    return match s.cells.calculated_cell_at(i) {
                        Some((kind, payload)) => literal_cell_value(&self.strings, kind, payload),
                        None => Value::number(s.cells.num_at(i)),
                    };
                }

                return cached_formula_value(
                    s,
                    &self.strings,
                    i,
                    formula_error_with_entry(s, key, self.formula_slots.get(id)),
                );
            }
            if let Some(error) = s.cells.calculated_error_at(i) {
                return Value::Error(error);
            }
        }

        // A `KIND_FORMULA` cell without a formula entry keeps its last number.
        Value::number(s.cells.num_at(i))
    }

    /// [`Self::eval_formula_id`] under no reference shift. Cold and out of
    /// line: only a dependency met inside a shifted read needs it, and
    /// `eval_at` keeps its plain call.
    #[cold]
    #[inline(never)]
    fn eval_unshifted_family(
        &self,
        id: FormulaId,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        read_shifted((0, 0), || self.eval_formula_id(id, pass, depth))
    }

    /// Evaluate a selected id without repeating its address-index lookup.
    pub(crate) fn eval_formula_id(
        &self,
        id: FormulaId,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        if depth > FORMULA_RECURSION_LIMIT {
            return Value::Error(FormulaError::Num);
        }
        let Some(key) = self.formula_slots.location(id) else {
            return Value::Error(FormulaError::Ref);
        };
        if pass.results.is_settled(id) {
            let (row, col) = key.local();
            return self.eval_at(
                EvalAt::new(key.sheet as usize, depth),
                row as usize,
                col as usize,
                pass,
            );
        }
        if let Some(result) = pass.results.pulled(id) {
            if self.iteration.is_some() {
                iteration::record_iteration_read(key);
            }
            return result.clone();
        }
        if !pass.results.visiting.insert(id) {
            return self.back_edge_value(key);
        }

        if self.iteration.is_some() {
            iteration::enter_runtime_formula(key);
        }
        let result = self.eval_formula_body(id, pass, depth);
        pass.results.visiting.remove(id);
        pass.results.pull(id, result.clone());
        if self.iteration.is_some() {
            self.finish_runtime_formula(key, pass).unwrap_or(result)
        } else {
            result
        }
    }

    /// Evaluates a formula without consulting or filling its pass result.
    fn eval_formula_body(
        &self,
        id: FormulaId,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        #[cfg(test)]
        FORMULA_EVALUATIONS.with(|count| count.set(count.get() + 1));
        let Some(key) = self.formula_slots.location(id) else {
            return Value::Error(FormulaError::Ref);
        };

        let sheet = key.sheet as usize;
        let local = key.local();
        match self.formula_slots.get(id) {
            Some(entry) => match &entry.ast {
                Some(ast) => {
                    let _origin = FormulaOriginGuard::push(local);
                    let result = if entry.has_spill_refs() {
                        let resolved = self.resolve_spill_refs(ast, sheet, pass, depth + 1);
                        if range_from_ast(&resolved, self.name_scope(sheet)).is_some() {
                            self.eval_matrix_arg(&resolved, sheet, pass, depth + 1)
                                .map(EvalMatrix::into_first)
                                .unwrap_or_else(Value::Error)
                        } else {
                            self.eval_ast(&resolved, sheet, pass, depth + 1)
                        }
                    } else {
                        self.eval_ast(ast, sheet, pass, depth + 1)
                    };
                    cell_value(result)
                }
                None => Value::Error(entry.source_error().unwrap_or(FormulaError::Value)),
            },
            None => Value::Number(0.0),
        }
    }

    /// Evaluate a conditional-format rule's parsed expression at one target
    /// cell. `shift` is the target's distance from the cell the expression
    /// is written for, which its relative references move by; the caller
    /// keeps every shifted reference inside the sheet. The pass recomputes
    /// nothing, so referenced formula cells give their stored results. The
    /// origin guard gives zero-argument ROW/COLUMN the target cell's
    /// coordinates.
    pub(crate) fn eval_conditional_ast(
        &self,
        ast: &Ast,
        sheet: usize,
        target: (u32, u32),
        shift: (u32, u32),
        results: &mut FormulaResults,
    ) -> EvalResult {
        let affected = FormulaWork::default();
        let mut pass = EvalPass {
            affected: &affected,
            results,
        };
        let _origin = FormulaOriginGuard::push(target);
        read_shifted(shift, || self.eval_ast(ast, sheet, &mut pass, 0))
    }

    pub(crate) fn eval_ast(
        &self,
        ast: &Ast,
        sheet: usize,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        if depth > FORMULA_RECURSION_LIMIT {
            return Value::Error(FormulaError::Num);
        }

        match ast {
            // LAMBDA parameters and values, and REGEX patterns, take one call
            // out of line, so the full engine's `eval_ast` is the default's.
            #[cfg(feature = "analysis")]
            Ast::Parameter { .. } | Ast::RegexPattern(_) | Ast::Lambda(_) => {
                self.eval_analysis_node_family(ast, pass)
            }
            Ast::Num(n) => Value::number(*n),
            Ast::Str(text) => Value::Text(std::rc::Rc::clone(text)),
            Ast::Bool(value) => Value::Bool(*value),
            Ast::Error(error) => Value::Error(*error),
            Ast::Missing => Value::Blank,
            Ast::Array(array) => {
                let crate::calc::ArrayLiteral { values, .. } = &**array;
                values.first().cloned().unwrap_or(Value::Blank)
            }
            Ast::Cell(row, col, flags) => {
                let (placed_row, placed_col) = placed_cell(*row, *col, *flags);
                self.eval_at(
                    EvalAt::new(sheet, depth + 1),
                    placed_row as usize,
                    placed_col as usize,
                    pass,
                )
            }
            Ast::AbsCell(sheet_ref, row, col, flags) => {
                let (placed_row, placed_col) = placed_cell(*row, *col, *flags);
                self.eval_at(
                    EvalAt::new(sheet_ref.handle as usize, depth + 1),
                    placed_row as usize,
                    placed_col as usize,
                    pass,
                )
            }
            // A sheet reference that ingest did not resolve names another
            // workbook, which has no values here.
            Ast::SheetCell(..) | Ast::SheetRange(..) | Ast::InvalidRef => {
                Value::Error(FormulaError::Ref)
            }
            Ast::LetSlot { slot, expression } => {
                let known = pass
                    .results
                    .let_frame()
                    .and_then(|frame| frame.expanded_value(*slot));
                if let Some(value) = known {
                    value
                } else {
                    let value = self.eval_ast(expression, sheet, pass, depth);
                    if let Some(frame) = pass.results.existing_let_frame_mut() {
                        frame.remember_expanded(*slot, value.clone());
                    }
                    value
                }
            }
            Ast::LetName { slot, .. } => self.eval_let_name_family(*slot, sheet, pass, depth),
            Ast::DefinedName(id, _) => self.eval_defined_name_family(*id, sheet, pass, depth),
            #[cfg(feature = "host-functions")]
            Ast::UnknownFunc(call) => self.eval_unknown_call_family(call, sheet, pass, depth),
            // With host functions the arm above takes every unknown call, so
            // the `UnknownFunc` pattern here is unreachable in that build. One
            // arm serves both builds, so the default engine compiles the same code.
            #[cfg_attr(
                feature = "host-functions",
                allow(
                    unreachable_patterns,
                    reason = "the `UnknownFunc` arm above takes these calls"
                )
            )]
            Ast::Name(_) | Ast::UnresolvedStructured(_) | Ast::UnknownFunc(_) => {
                Value::Error(FormulaError::Name)
            }
            Ast::Structured(reference) if reference.row_start == reference.row_end => self.eval_at(
                EvalAt::new(reference.sheet as usize, depth + 1),
                reference.row_start as usize,
                reference.col as usize,
                pass,
            ),
            Ast::Structured(_) | Ast::Range(..) | Ast::AbsRange(..) | Ast::SheetSpan(_) => {
                Value::Error(FormulaError::Value)
            }
            Ast::Neg(expr, _) | Ast::Pos(expr, _) | Ast::Percent(expr, _) => {
                let op = match ast {
                    Ast::Neg(..) => operators::UnaryOp::Neg,
                    Ast::Pos(..) => operators::UnaryOp::Pos,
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
                    | Ast::Percent(..)
                    | Ast::LetSlot { .. }
                    | Ast::LetName { .. }
                    | Ast::Array { .. } => operators::UnaryOp::Percent,
                    #[cfg(feature = "analysis")]
                    Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
                        operators::UnaryOp::Percent
                    }
                };
                operators::unary(op, &self.eval_ast(expr, sheet, pass, depth + 1))
            }
            Ast::Bin(op, left, right, _) => {
                let left_value = self.eval_ast(left, sheet, pass, depth + 1);
                operators::binary(*op, &left_value, || {
                    self.eval_ast(right, sheet, pass, depth + 1)
                })
            }
            Ast::Cmp(op, left, right, _) => {
                let left_value = self.eval_ast(left, sheet, pass, depth + 1);
                let right_value = self.eval_ast(right, sheet, pass, depth + 1);
                operators::comparison(*op, &left_value, &right_value)
            }
            Ast::Func(
                Func::Filter
                | Func::Sort
                | Func::Unique
                | Func::Transpose
                | Func::Sequence
                | Func::Take
                | Func::Drop
                | Func::ChooseCols
                | Func::ChooseRows
                | Func::TrimRange,
                ..,
            ) => {
                match self
                    .eval_dynamic_array(ast, sheet, pass, depth + 1)
                    .unwrap_or(Err(FormulaError::Value))
                {
                    Ok(matrix) => matrix.into_first(),
                    Err(error) => Value::Error(error),
                }
            }
            // `eval_func_family` would check the depth of the call, then try
            // the same `SUM` path; `None` there reads no argument.
            Ast::Func(Func::Sum, args, _) if depth < FORMULA_RECURSION_LIMIT => self
                .eval_sum_family(args, sheet, pass, depth + 2)
                .unwrap_or_else(|| {
                    self.eval_func_family(Func::Sum, args, EvalAt::new(sheet, depth + 1), pass)
                }),
            Ast::Func(func, args, _) => {
                self.eval_func_family(*func, args, EvalAt::new(sheet, depth + 1), pass)
            }
        }
    }

    /// The value of a LAMBDA parameter, a LAMBDA (not a value until it is
    /// called) or a REGEX pattern. Out of line, so the full engine's
    /// `eval_ast` holds no LAMBDA code; see [`Self::eval_func_family`].
    #[cfg(feature = "analysis")]
    #[inline(never)]
    #[allow(
        clippy::wildcard_enum_match_arm,
        reason = "`eval_ast` sends only LAMBDA parameters, LAMBDAs and REGEX patterns here"
    )]
    fn eval_analysis_node_family(&self, ast: &Ast, pass: &EvalPass<'_>) -> EvalResult {
        match ast {
            Ast::Parameter { depth, index, .. } => {
                analysis::lambda::parameter_value(self, pass.results.call_frame(), *depth, *index)
            }
            Ast::RegexPattern(pattern) => Value::text(pattern.text()),
            _ => Value::Error(FormulaError::Calc),
        }
    }

    /// A call of a name that is no built-in: a LAMBDA called on its value
    /// (`LAMBDA(x,x)(1)`, or a name holding one) on the full engine, else a
    /// host function. Out of line; see [`Self::eval_func_family`].
    #[cfg(feature = "host-functions")]
    #[inline(never)]
    fn eval_unknown_call_family(
        &self,
        call: &crate::calc::UnknownCall,
        sheet: usize,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let crate::calc::UnknownCall {
            name,
            args: arguments,
        } = call;
        #[cfg(feature = "analysis")]
        if name == analysis::lambda::CALL {
            return analysis::lambda::evaluate(
                self,
                analysis::lambda::Invocation::Call,
                arguments,
                EvalAt::new(sheet, depth + 1),
                pass,
            );
        }
        self.eval_custom_function(name, arguments, EvalAt::new(sheet, depth + 1), pass)
    }

    /// The value of a defined name for a formula on `sheet`. A formula read
    /// in place is evaluated here; every other name takes
    /// [`Self::eval_defined_name_read_family`]. Out of line, so the name adds
    /// one call to `eval_ast`; see [`Self::eval_func_family`] for why. The
    /// read path has its own function, so this one keeps a small frame and
    /// its calls stay tail calls.
    #[inline(never)]
    fn eval_defined_name_family(
        &self,
        id: NameId,
        sheet: usize,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        match self.name_scope(sheet).in_place(id) {
            Some(InPlace::Range(range)) => self.named_range_value(range, pass, depth),
            Some(InPlace::Formula(expression)) => self.eval_ast(expression, sheet, pass, depth + 1),
            Some(InPlace::Shifted(expression, shift)) => {
                read_shifted(shift, || self.eval_ast(expression, sheet, pass, depth + 1))
            }
            None => self.eval_defined_name_read_family(id, sheet, pass, depth),
        }
    }

    /// The value of a defined name read through [`NameScope::read`]: its
    /// range's value, its formula's value, or `#NAME?` while undefined
    /// (`#REF!` for a linked workbook's name the link does not hold).
    #[inline(never)]
    fn eval_defined_name_read_family(
        &self,
        id: NameId,
        sheet: usize,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let read = self.name_scope(sheet).read(id);
        if let Some(value) =
            read.with_formula(|expression| self.eval_ast(expression, sheet, pass, depth + 1))
        {
            return value;
        }
        match read.range() {
            Some(range) => self.named_range_value(range, pass, depth),
            None => Value::Error(read.error().unwrap_or(FormulaError::Name)),
        }
    }

    /// A name's range as a value: its one cell, or `#VALUE!` for a range of
    /// more than one cell, as a range written there is.
    #[inline]
    fn named_range_value(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        if range.row_start == range.row_end && range.col_start == range.col_end {
            self.eval_at(
                EvalAt::new(range.sheet as usize, depth + 1),
                range.row_start as usize,
                range.col_start as usize,
                pass,
            )
        } else {
            Value::Error(FormulaError::Value)
        }
    }

    /// Routes a function call. Only the hottest calls run here: `LET`, `IF`,
    /// `IFERROR`, `IFNA`, `SUM` over one range and streamed reductions. The
    /// argument collection of scalar functions runs in
    /// [`Self::eval_scalar_call_family`], and every other family in an
    /// out-of-line `*_family` handler.
    ///
    /// `eval_ast` calls this function without inlining it, though it is the
    /// only caller. Every operand of every formula recurses through
    /// `eval_ast`, so its frame and the registers it saves are paid per cell
    /// reference, number and operator, by formulas without a function call
    /// too. With the routing inlined, any change to it or to what LLVM inlines
    /// into it moved those costs: building the engine with the analysis
    /// functions made `=$A$1+1` recalculation 3–5% slower on JavaScriptCore
    /// on Apple Silicon, though no line of that path changed. Out of line, a
    /// function call pays one more call and every other node is faster.
    /// `SUM` over one range keeps its own arm in `eval_ast`: its call is
    /// cheaper than the routing, and the routing is first compiled by
    /// JavaScriptCore's optimizing tier only once other functions have run.
    ///
    /// The routing keeps every family in an out-of-line `*_family` handler, so
    /// no function grows near 100,000 bytes, the size from which
    /// JavaScriptCore never compiles a WebAssembly function with its
    /// optimizing tier. wasm-opt inlines one-caller functions after LLVM, so
    /// `packages/wasm/Cargo.toml` passes it `--no-inline=*_family`, and the
    /// suffix keeps these out of line too.
    #[allow(
        clippy::wildcard_enum_match_arm,
        reason = "every function without its own arm takes the generic path; listing the 200 other Func variants adds nothing"
    )]
    #[inline(never)]
    fn eval_func_family(
        &self,
        func: Func,
        args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if depth > FORMULA_RECURSION_LIMIT {
            return Value::Error(FormulaError::Num);
        }

        #[cfg(feature = "analysis")]
        if let Func::Analysis(id) = func {
            if let Some(result) = self.eval_analysis_call_family(id, args, at, pass) {
                return result;
            }
        }

        if func == Func::Let {
            if matches!(args.first(), Some(Ast::LetName { .. })) {
                return self.eval_let_family(args, sheet, pass, depth);
            }
            return match expand_let_ast(args) {
                Ok((expanded_ast, slots)) => {
                    let enclosing = pass.results.let_frame_mut().open_expanded(slots);
                    let rewrite = RewriteAt {
                        at: EvalAt::new(sheet, depth + 1),
                        scope: RewriteScope::Nested,
                    };
                    let expanded = self.resolve_let_runtime_refs(args, expanded_ast, rewrite, pass);
                    let value = self.eval_ast(&expanded, sheet, pass, depth + 1);
                    pass.results.let_frame_mut().close_expanded(enclosing);
                    value
                }
                Err(error) => Value::Error(error),
            };
        }

        match func {
            Func::Offset
            | Func::Indirect
            | Func::Intersect
            | Func::Single
            | Func::Union
            | Func::Areas
            | Func::Choose
            | Func::Row
            | Func::Column
            | Func::Rows
            | Func::Columns
            | Func::Address => return self.eval_reference_family(func, args, at, pass),
            _ => {}
        }

        if func == Func::If {
            if !(2..=3).contains(&args.len()) {
                return Value::Error(FormulaError::Value);
            }
            let condition = self.eval_ast(&args[0], sheet, pass, depth + 1);
            let use_true_branch = match bool_from_value(&condition) {
                Ok(value) => value,
                Err(error) => return Value::Error(error),
            };
            let chosen = if use_true_branch {
                args.get(1)
            } else {
                args.get(2)
            };
            // As in Excel: an omitted `value_if_false` gives FALSE, and an
            // empty branch (`IF(TRUE,)`, `IF(FALSE,1,)`) gives 0.
            return match chosen {
                Some(Ast::Missing) => Value::Number(0.0),
                Some(branch) => self.eval_ast(branch, sheet, pass, depth + 1),
                None => Value::Bool(false),
            };
        }

        if func == Func::IfError {
            if !(1..=2).contains(&args.len()) {
                return Value::Error(FormulaError::Value);
            }
            let primary = &args[0];
            let value = self.eval_ast(primary, sheet, pass, depth + 1);
            // As in Excel, a missing or empty fallback gives 0.
            return if matches!(value, Value::Error(_)) {
                match args.get(1) {
                    Some(Ast::Missing) | None => Value::Number(0.0),
                    Some(fallback) => self.eval_ast(fallback, sheet, pass, depth + 1),
                }
            } else {
                value
            };
        }

        if func == Func::IfNa {
            if args.len() != 2 {
                return Value::Error(FormulaError::Value);
            }
            let value = self.eval_ast(&args[0], sheet, pass, depth + 1);
            return if value == Value::Error(FormulaError::Na) {
                match &args[1] {
                    Ast::Missing => Value::Number(0.0),
                    fallback => self.eval_ast(fallback, sheet, pass, depth + 1),
                }
            } else {
                value
            };
        }

        match func {
            Func::Ifs | Func::Switch => return self.eval_conditional_family(func, args, at, pass),
            Func::IsBlank
            | Func::IsNumber
            | Func::IsText
            | Func::IsLogical
            | Func::IsError
            | Func::IsErr
            | Func::IsNa
            | Func::Type
            | Func::N
            | Func::T
            | Func::FormulaText
            | Func::IsFormula
            | Func::Hyperlink
            | Func::Cell
            | Func::ErrorType
            | Func::Info
            | Func::IsNonText
            | Func::IsRef
            | Func::Sheet
            | Func::Sheets => return self.eval_information_family(func, args, at, pass),
            // Excel refuses an argument to a function that takes none when
            // the formula is entered, so the argument is never evaluated:
            // `=PI(1/0)` is #VALUE!, not #DIV/0!.
            Func::Pi | Func::True | Func::False | Func::Na if !args.is_empty() => {
                return Value::Error(FormulaError::Value)
            }
            Func::Today | Func::Now | Func::Rand | Func::RandBetween => {
                return self.eval_volatile_family(func, args, at, pass)
            }
            Func::CountIf
            | Func::CountIfs
            | Func::SumIf
            | Func::SumIfs
            | Func::AverageIfs
            | Func::AverageIf
            | Func::MaxIfs
            | Func::MinIfs => return self.eval_criteria_family(func, args, at.deeper(), pass),
            Func::Lookup => return self.eval_vector_lookup(args, sheet, pass, depth + 1),
            Func::Index
            | Func::Match
            | Func::VLookup
            | Func::HLookup
            | Func::XLookup
            | Func::XMatch => return self.eval_lookup_family(func, args, at.deeper(), pass),
            _ => {}
        }

        if func == Func::SumProduct {
            if let Some(result) = self
                .sum_product_range_family(args, sheet, depth + 1)
                .or_else(|| self.sum_product_streamed_family(args, sheet, pass, depth + 1))
            {
                return result;
            }
        }

        if let Some(statistic) = statistics::number_statistic(func) {
            let call = StatisticCall {
                statistic,
                func,
                args,
                sheet,
                depth,
            };
            return self.eval_statistics_family(&call, pass);
        }

        if func == Func::Subtotal {
            return self.eval_subtotal_family(args, sheet, pass, depth);
        }

        if func == Func::Sum {
            if let Some(result) = self.eval_sum_family(args, sheet, pass, depth + 1) {
                return result;
            }
        }

        if let Some(result) = self.streamed_reduction(func, args, at.deeper(), pass) {
            return result;
        }

        self.eval_scalar_call_family(func, args, sheet, pass, depth)
    }

    /// The argument collection of a scalar built-in and the built-in itself
    /// (`apply_func_inline`). Out of line, so the routing in
    /// [`Self::eval_func_family`] keeps a small frame for the calls it
    /// finishes itself, such as `IF` and `SUM` over one range.
    #[inline(never)]
    #[allow(
        clippy::too_many_arguments,
        reason = "forwards the arguments of `eval_func_family` unchanged"
    )]
    #[allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "the argument loop `eval_func_family` held, moved out of line whole; helpers per argument kind would add a call per argument"
    )]
    fn eval_scalar_call_family(
        &self,
        func: Func,
        args: &[Ast],
        sheet: usize,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let mut values = FuncAccumulator::for_func(func);
        let counts_errors = values.counts_errors();
        // An argument's error ends the collection; the list goes back for
        // the next call either way.
        let collected = 'collect: {
            for arg in args {
                // An array parameter's values go straight into the accumulator.
                #[cfg(feature = "analysis")]
                if let Some(read) = analysis::lambda::read_parameter_values(
                    self,
                    pass.results.call_frame(),
                    arg,
                    &mut |value| {
                        if let (Value::Error(error), false) = (&value, counts_errors) {
                            return Err(*error);
                        }
                        values.push_range(value)
                    },
                ) {
                    let finished = read
                        .and_then(|(rows, cols)| values.finish_arg_with_missing(rows, cols, false));
                    if let Err(error) = finished {
                        break 'collect Err(error);
                    }
                    continue;
                }
                let shape = if let Some(area) = argument_range(arg, self.name_scope(sheet)) {
                    match self.eval_range_values(area, pass, depth + 1, &mut values) {
                        Ok(shape) => shape,
                        Err(error) => break 'collect Err(error),
                    }
                } else if has_areas(arg, self.name_scope(sheet)) {
                    let areas = self.area_ranges(func, arg, sheet, depth + 1);
                    match self.eval_area_values(areas, pass, &mut values) {
                        Ok(shape) => shape,
                        Err(error) => break 'collect Err(error),
                    }
                } else if produces_array_with(arg, || pass.shapes(self.name_scope(sheet))) {
                    match self.eval_dynamic_array(arg, sheet, pass, depth + 1) {
                        Some(Ok(matrix)) => {
                            if let Err(error) = matrix.validate_copies(2) {
                                break 'collect Err(error);
                            }
                            let shape = (matrix.rows, matrix.cols);
                            for value in &matrix.values {
                                if let (Value::Error(error), false) = (value, counts_errors) {
                                    break 'collect Err(*error);
                                }
                                if let Err(error) = values.push_range(value.clone()) {
                                    break 'collect Err(error);
                                }
                            }
                            shape
                        }
                        Some(Err(error)) => break 'collect Err(error),
                        None => {
                            let value = self.eval_ast(arg, sheet, pass, depth + 1);
                            if let (Value::Error(error), false) = (&value, counts_errors) {
                                break 'collect Err(*error);
                            }
                            let pushed = if matches!(arg, Ast::Cell(..) | Ast::AbsCell(..))
                                && treats_cell_as_reference(func)
                            {
                                values.push_range(value)
                            } else {
                                values.push_scalar(value)
                            };
                            if let Err(error) = pushed {
                                break 'collect Err(error);
                            }
                            (1, 1)
                        }
                    }
                } else {
                    let value = self.eval_ast(arg, sheet, pass, depth + 1);
                    if let (Value::Error(error), false) = (&value, counts_errors) {
                        break 'collect Err(*error);
                    }
                    let pushed = if matches!(arg, Ast::Cell(..) | Ast::AbsCell(..))
                        && treats_cell_as_reference(func)
                    {
                        values.push_range(value)
                    } else {
                        values.push_scalar(value)
                    };
                    if let Err(error) = pushed {
                        break 'collect Err(error);
                    }
                    (1, 1)
                };
                if let Err(error) =
                    values.finish_arg_with_missing(shape.0, shape.1, matches!(arg, Ast::Missing))
                {
                    break 'collect Err(error);
                }
            }
            Ok(())
        };

        let result = match collected {
            Ok(()) => apply_func_inline(func, &values),
            Err(error) => Value::Error(error),
        };
        values.finish_call();
        result
    }

    /// An analysis function's call when its family evaluates it: `#LOADING!`
    /// while the family is not resident, an array call through the family's
    /// array hooks, a call its family evaluates from the arguments' trees,
    /// and the sums of squares streamed from their ranges. `None` leaves the
    /// call to the argument collection of [`Self::eval_scalar_call_family`].
    /// Out of line, so a built-in call pays one comparison for the analysis
    /// functions.
    #[cfg(feature = "analysis")]
    #[inline(never)]
    fn eval_analysis_call_family(
        &self,
        id: u16,
        args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        if !analysis::resident(id) {
            return Some(Value::Error(FormulaError::Loading));
        }
        let family = analysis::family(id);
        if let Some(hooks) = &family.array {
            if (hooks.produces_array)(id, args, pass.shapes(self.name_scope(sheet))) {
                return Some(
                    match (hooks.evaluate)(self, id, args, at, pass).and_then(|matrix| {
                        matrix.validate_bytes()?;
                        Ok(matrix)
                    }) {
                        Ok(matrix) => matrix.into_first(),
                        Err(error) => Value::Error(error),
                    },
                );
            }
        }
        if let Some(evaluate) = family.evaluate_ast {
            return Some(evaluate(self, id, args, at, pass));
        }
        match id {
            analysis::SUMSQ_ID => {
                analysis::math::streamed_sum_squares(self, args, sheet, pass, depth + 1)
            }
            analysis::SUMX2MY2_ID | analysis::SUMX2PY2_ID | analysis::SUMXMY2_ID => {
                analysis::math::streamed_paired_squares(
                    self,
                    analysis::math::Function::of(id),
                    args,
                    at.deeper(),
                    pass,
                )
            }
            _ => None,
        }
    }

    /// `IFS` and `SWITCH`; `IF`, `IFERROR` and `IFNA` stay in
    /// `eval_func_family`.
    #[inline(never)]
    fn eval_conditional_family(
        &self,
        func: Func,
        args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if func == Func::Ifs {
            if args.len() < 2 || !args.len().is_multiple_of(2) {
                return Value::Error(FormulaError::Value);
            }
            for pair in args.as_chunks::<2>().0 {
                let condition = self.eval_ast(&pair[0], sheet, pass, depth + 1);
                match bool_from_value(&condition) {
                    Ok(true) => {
                        return self.eval_ast(&pair[1], sheet, pass, depth + 1);
                    }
                    Ok(false) => {}
                    Err(error) => return Value::Error(error),
                }
            }
            return Value::Error(FormulaError::Na);
        }

        if func == Func::Switch {
            if args.len() < 3 {
                return Value::Error(FormulaError::Value);
            }
            let expression = self.eval_ast(&args[0], sheet, pass, depth + 1);
            if let Value::Error(error) = expression {
                return Value::Error(error);
            }
            let pairs_end = if args.len().is_multiple_of(2) {
                args.len() - 1
            } else {
                args.len()
            };
            for pair in args[1..pairs_end].as_chunks::<2>().0 {
                let case = self.eval_ast(&pair[0], sheet, pass, depth + 1);
                match compare_values(&expression, &case) {
                    Ok(Ordering::Equal) => {
                        return self.eval_ast(&pair[1], sheet, pass, depth + 1);
                    }
                    Ok(_) => {}
                    Err(error) => return Value::Error(error),
                }
            }
            return if pairs_end < args.len() {
                self.eval_ast(&args[pairs_end], sheet, pass, depth + 1)
            } else {
                Value::Error(FormulaError::Na)
            };
        }
        Value::Error(FormulaError::Value)
    }

    /// `TODAY`, `NOW`, `RAND` and `RANDBETWEEN`.
    #[cold]
    #[inline(never)]
    fn eval_volatile_family(
        &self,
        func: Func,
        args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        if matches!(func, Func::Today | Func::Now) {
            if !args.is_empty() {
                return Value::Error(FormulaError::Value);
            }
            return Value::number(if func == Func::Today {
                self.volatile_serial.floor()
            } else {
                self.volatile_serial
            });
        }

        if matches!(func, Func::Rand | Func::RandBetween) {
            return self.eval_random_func(func == Func::RandBetween, args, at.deeper(), pass);
        }
        Value::Error(FormulaError::Value)
    }

    /// Folds the reduction functions straight from their ranges instead of
    /// materializing every cell first. `None` keeps the accumulator path,
    /// which also handles computed arguments, missing arguments and the
    /// functions that need their whole input.
    fn streamed_reduction(
        &self,
        func: Func,
        args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        let mut fold = ReductionFold::new(func)?;
        #[cfg(feature = "analysis")]
        if let Some(folded) =
            analysis::lambda::fold_row_parameters(self, pass.results.call_frame(), args, &mut fold)
        {
            return Some(folded.map_or_else(Value::Error, |()| fold.finish()));
        }
        let mut ranges = Vec::with_capacity(args.len());
        for arg in args {
            ranges.push(range_from_ast(arg, self.name_scope(sheet))?);
        }
        for range in ranges {
            if let Err(error) = self.fold_range(range, &mut fold, pass, depth) {
                return Some(Value::Error(error));
            }
        }
        Some(fold.finish())
    }

    /// Pushes the cells of `range` as one argument.
    fn eval_range_values(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
        values: &mut FuncAccumulator,
    ) -> Result<(usize, usize), FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let sheet = range.sheet as usize;
        let Some(s) = self.sheets.get(sheet) else {
            return Err(FormulaError::Ref);
        };
        if s.cells.row_count() == 0
            || s.cells.n_cols() == 0
            || range.row_start as usize >= s.cells.row_count()
            || range.col_start as usize >= s.cells.n_cols()
        {
            return Err(FormulaError::Ref);
        }

        let row_start = range.row_start as usize;
        let col_start = range.col_start as usize;
        let row_end = (range.row_end as usize).min(s.cells.row_count() - 1);
        let col_end = (range.col_end as usize).min(s.cells.n_cols() - 1);

        let row_len = row_end - row_start + 1;
        let col_len = col_end - col_start + 1;
        let total = (row_len as u64).saturating_mul(col_len as u64);
        if total > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }
        preview_limits::range(
            s,
            (row_start, col_start),
            (row_len, col_len),
            preview_limits::RangeRead::Cells,
        )?;

        values.reserve(total as usize)?;
        let literals = LiteralSources::new(s, depth);

        for row in row_start..=row_end {
            for col in col_start..=col_end {
                if !s.cells.is_loaded(row, col) {
                    return Err(FormulaError::Loading);
                }

                let i = s.cells.idx(row, col);
                let value = if let Some(value) =
                    literals.and_then(|sources| sources.value_at(&self.strings, i))
                {
                    value
                } else if s.cells.kind_at(i) == KIND_EMPTY {
                    Value::Blank
                } else {
                    self.eval_at(EvalAt::new(sheet, depth + 1), row, col, pass)
                };
                if let (Value::Error(error), false) = (&value, values.counts_errors()) {
                    return Err(*error);
                }
                values.push_range(value)?;
            }
        }

        Ok((row_len, col_len))
    }
}
