//! Formula recompute: dependency index, affected-set growth, evaluation.

mod almost_whole;
#[cfg(test)]
pub(crate) mod alone;
pub(crate) mod analysis;
mod areas;
mod argument;
mod array;
mod array_products;
mod branches;
mod calc_reason;
#[expect(
    dead_code,
    reason = "calculated arrays move to it in the next change, and the ranges that functions read after them"
)]
mod cells;
mod clipped_range;
#[cfg(test)]
mod count_past_sheet_tests;
mod criteria;
pub(crate) mod custom;
pub(crate) mod date;
mod day_count;
mod dependency;
mod equal_numbers;
#[cfg(test)]
mod excel_results_tests;
mod financial;
mod functions;
mod index;
mod info;
mod iteration;
mod let_expansion;
mod let_slots;
mod lift;
mod lookup;
#[cfg(test)]
mod lookup_rule_tests;
mod loop_members;
mod math;
pub(crate) mod matrix;
mod near_zero;
pub(crate) mod needed_code;
pub(crate) mod not_loaded;
pub(crate) mod number_format;
#[cfg(test)]
mod number_format_case_tests;
#[cfg(test)]
mod number_format_corpus_tests;
pub(crate) mod number_locale;
#[cfg(test)]
mod number_locale_tests;
mod operators;
mod paired_sums;
#[cfg(test)]
mod pass_rule_tests;
pub(crate) mod place;
mod preview;
mod preview_limits;
#[cfg(test)]
mod preview_tests;
mod random;
mod range_blocks;
mod range_fold;
mod range_operator;
mod range_products;
mod range_reader;
mod range_view;
mod read_size;
mod recompute;
mod rectangles;
#[cfg(test)]
mod rectangles_tests;
mod reference;
pub(crate) mod regex_patterns;
mod row_column;
mod settled_columns;
#[cfg(test)]
mod settled_columns_tests;
mod shape;
mod statistic_args;
pub(crate) mod statistics;
mod subtotal;
#[cfg(test)]
mod subtotal_tests;
mod text;
#[cfg(test)]
mod text_tests;
mod unfinished;
mod value;
mod wildcard;

#[cfg(test)]
use std::cell::Cell;
use std::cmp::Ordering;
use std::fmt::Write;

use crate::calc::{
    excel_quotes_sheet_name, write_column_letters, write_sheet_name, Ast, Func, NameUse, RefFlags,
    LAMBDA_CALL, SHEET_COLS, SHEET_ROWS,
};
use crate::cells::{encode_num, encode_str_id, payload_num, payload_str_id, DenseSourceRun};
use crate::formula_slots::{FormulaId, FormulaResults, FormulaStore, FormulaWork};
use crate::graph::DirtySeeds;
use crate::sheet::{formula_error_with_entry, SheetData};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::names::{InPlace, NameScope};
use crate::store::CellStore;
use crate::types::{
    cell_key, string_from_pool_ref, AbsCellKey, CellRange, EvalResult, FormulaError, FormulaResult,
    StringStorage, Value, FORMULA_RECURSION_LIMIT, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
    KIND_NUMBER, KIND_STRING, RANGE_CELL_LIMIT,
};

use areas::has_areas;
use argument::ArgumentSlot;
pub(crate) use array::{
    ast_produces_array, call_shape, gives_several, node_shape, produces_array_with, written_extent,
    Shapes,
};
use clipped_range::ClippedRange;
pub(crate) use criteria::{sum_range_extent, Criterion};
pub(crate) use date::excel_date_parts;
pub(crate) use date::YearMonthDay;
use dependency::collect_affected_formulas;
pub(crate) use dependency::{
    always_calculated_formulas, build_dep_index, direct_readers, DepIndex,
};
use functions::{
    apply_func_inline, counts_empty_value, empty_is_left_out, refuses_logical_value,
    treats_cell_as_reference, FuncAccumulator, ReductionFold,
};
pub(crate) use iteration::IterationLimits;
use iteration::IterationPassGuard;
pub(crate) use let_expansion::expand_let_reachable_ast;
use let_expansion::{expand_let_ast, valid_let_name};
pub(crate) use let_slots::{resolve_let_names, CallId, KeptBinding, LetFrame};
pub(crate) use lift::ValueArgs;
pub(crate) use lookup::lookup_result_extent;
pub(crate) use lookup::KnownList;
pub(crate) use lookup::ListPart;
pub(crate) use lookup::LookupRangeState;
pub(crate) use lookup::LookupStates;
pub(crate) use lookup::RememberedLists;
pub(crate) use lookup::SearchState;
pub(crate) use matrix::range_from_ast as static_range;
use matrix::{argument_range, range_from_ast, EvalMatrix};
pub(crate) use matrix::{intersection_range, matrix_resource_stats, reset_matrix_resource_stats};
pub(crate) use random::RandomSource;
pub(crate) use range_operator::read_envelopes;
use range_view::RangeView;
use read_size::ReadSize;

pub(crate) use recompute::SpillPass;
use reference::{RewriteAt, RewriteScope};
pub(crate) use settled_columns::SettledStore;
pub(crate) use settled_columns::INDEX_ENTRY_BYTES;
use shape::Extent;
use statistic_args::StatisticCall;
pub(crate) use statistic_args::{OrderedRange, OrderedRanges};
pub(crate) use subtotal::ast_calls_subtotal;
pub(crate) use unfinished::UnfinishedFormulas;
pub(crate) use value::boolean_text;
pub(crate) use value::calculated_slot;
pub(crate) use value::fold_case_into;
pub(crate) use value::number_from_text;
pub(crate) use value::text_entry;
pub(crate) use value::text_from_value;
use value::{bool_from_value, cached_formula_value, compare_operands};
pub(crate) use wildcard::Wildcard;

#[cfg(test)]
thread_local! {
    /// Formula evaluations on this thread. Tests read it to count how often a
    /// formula ran, which no value can show.
    pub(crate) static FORMULA_EVALUATIONS: Cell<usize> = const { Cell::new(0) };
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
    pub(crate) sheet: SheetHandle,
    pub(crate) depth: usize,
}

impl EvalAt {
    pub(crate) const fn new(sheet: SheetHandle, depth: usize) -> Self {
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
    pub(crate) fn shapes<'a>(&'a self, names: NameScope<'a>) -> Shapes<'a> {
        Shapes::of(self.results.call_frame(), names)
    }
}

fn literal_cell_value(strings: &StringStorage, kind: u8, payload: u64) -> Value {
    cell_value_of(kind, payload, |id| {
        string_from_pool_ref(strings, id).map(Value::text)
    })
}

/// The value of a cell with this kind and payload; `text` finds the text with
/// an id.
#[inline]
fn cell_value_of(kind: u8, payload: u64, text: impl FnOnce(u32) -> Option<Value>) -> Value {
    match kind {
        KIND_NUMBER => Value::number(payload_num(payload)),
        KIND_STRING => text(payload_str_id(payload)).unwrap_or(Value::Error(FormulaError::Ref)),
        KIND_BOOL => Value::Bool(payload_num(payload) != 0.0),
        KIND_ERROR => Value::Error(FormulaError::from_calculated_or_value_error(payload)),
        _ => Value::Blank,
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
pub(crate) fn settled_cell_value(
    sheet: &SheetData,
    strings: &StringStorage,
    row: usize,
    column: usize,
    slots: &FormulaStore,
) -> Value {
    if !sheet.cells.contains_cell(row, column) {
        return Value::Error(FormulaError::Ref);
    }
    let Some((source_kind, source_payload)) = sheet.cells.loaded_source_at(row, column) else {
        return Value::Error(not_loaded::unread_cell());
    };

    let index = sheet.cells.index(row, column);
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

    if let Some(key) = cell_key(row, column) {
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

fn address_text(
    row: usize,
    column: usize,
    abs: i32,
    a1: bool,
    sheet: Option<&str>,
) -> Result<String, FormulaError> {
    if row >= SHEET_ROWS as usize || column >= SHEET_COLS as usize {
        return Err(FormulaError::Value);
    }
    let mut output = String::new();
    if let Some(sheet_name) = sheet {
        write_sheet_name(sheet_name, excel_quotes_sheet_name(sheet_name), &mut output);
        output.push('!');
    }
    let row_absolute = matches!(abs, 1 | 2);
    let col_absolute = matches!(abs, 1 | 3);
    // Writing to a `String` cannot fail.
    if a1 {
        if col_absolute {
            output.push('$');
        }
        // The check above keeps the column inside the sheet, so it fits in `u32`.
        write_column_letters(column as u32, &mut output);
        if row_absolute {
            output.push('$');
        }
        _ = write!(output, "{}", row + 1);
    } else {
        let (row_open, row_close) = if row_absolute { ("R", "") } else { ("R[", "]") };
        let (col_open, col_close) = if col_absolute { ("C", "") } else { ("C[", "]") };
        _ = write!(
            output,
            "{row_open}{}{row_close}{col_open}{}{col_close}",
            row + 1,
            column + 1
        );
    }
    Ok(output)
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

/// Where [`CellStore::eval_conditional_ast`] evaluates an expression: the
/// sheet, the target cell as (row, column), and the target's distance from
/// the cell the expression is written for, which its relative references
/// move by. The caller keeps every shifted reference inside the sheet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ConditionalPlace {
    pub(crate) sheet: SheetHandle,
    pub(crate) target: (u32, u32),
    pub(crate) shift: (u32, u32),
}

impl CellStore {
    pub(crate) fn eval_at(
        &self,
        at: EvalAt,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if depth > FORMULA_RECURSION_LIMIT {
            return Value::Error(FormulaError::Num);
        }

        let Some(data) = self.sheets.get(sheet.index()) else {
            return Value::Error(FormulaError::Ref);
        };
        if !data.cells.contains_cell(row, column) {
            return self.unstored_cell(sheet);
        }

        let Some((source_kind, source_payload)) = data.cells.loaded_source_at(row, column) else {
            return Value::Error(not_loaded::unread_cell());
        };

        let i = data.cells.index(row, column);
        // Literal sources cannot be shadowed by calculated output. Decode their
        // payload directly instead of resolving the overlay a second time.
        let (kind, payload) = if source_kind == KIND_EMPTY {
            match data.cells.calculated_cell_at(i) {
                Some(_) if self.waits_for_filler(sheet, (row, column), pass) => (KIND_EMPTY, 0),
                filled => filled.unwrap_or((KIND_EMPTY, 0)),
            }
        } else {
            (source_kind, source_payload)
        };

        // A literal value needs no formula or calculated-error lookup.
        if kind != KIND_FORMULA {
            debug_assert!(
                cell_key(row, column).is_none_or(|key| { !data.formulas.contains(key) }),
                "a cell stored as a literal has no formula"
            );
            return literal_cell_value(&self.strings, kind, payload);
        }

        self.formula_cell_value(sheet, data, (row, column), pass)
    }

    /// [`Self::eval_at`] for a cell that holds a formula. Apart, so that the read
    /// of a plain value stays short.
    #[inline(never)]
    fn formula_cell_value(
        &self,
        sheet: SheetHandle,
        data: &SheetData,
        (row, column): (usize, usize),
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let i = data.cells.index(row, column);
        // A `KIND_FORMULA` cell without a formula entry keeps its last number.
        let Some(key) = cell_key(row, column) else {
            return Value::number(data.cells.num_at(i));
        };
        let Some(id) = data.formulas.id(key) else {
            return match data.cells.calculated_error_at(i) {
                Some(error) => Value::Error(error),
                None => Value::number(data.cells.num_at(i)),
            };
        };
        if !pass.affected.contains(id) {
            let error = formula_error_with_entry(data, key, self.formula_slots.get(id));
            if let Some(shown) = error {
                not_loaded::read_error(shown);
            }

            let value = cached_formula_value(data, &self.strings, i, error);
            pass.results.unfinished.met_loop |= value == Value::Error(FormulaError::Circular);
            return value;
        }

        if pass.results.unfinished.is_watched() {
            let cell = AbsCellKey::from_local(sheet, key);
            pass.results.unfinished.note_watched_read(cell);
        }
        // A formula this pass settled has its result in its cell already;
        // iteration still records the read.
        if !pass.results.is_settled(id) {
            return self.read_unfinished(id, AbsCellKey::from_local(sheet, key), pass);
        }
        if self.circular.keeps_values() && self.circular.formulas().contains(id) {
            pass.results.unfinished.met_loop = true;
        }
        if self.circular.is_iterating() && pass.results.unfinished.is_run_complete() {
            iteration::record_iteration_read(AbsCellKey::from_local(sheet, key));
        }
        // This pass wrote the whole result, errors included, to the
        // calculated slot, so no source-error lookup is needed.
        match data.cells.calculated_cell_at(i) {
            Some((kind, payload)) => {
                if kind == KIND_ERROR {
                    let error = FormulaError::from_calculated_or_value_error(payload);
                    pass.results.unfinished.met_loop |= error == FormulaError::Circular;
                    not_loaded::read_error(error);
                }

                literal_cell_value(&self.strings, kind, payload)
            }
            None => Value::number(data.cells.num_at(i)),
        }
    }

    /// Evaluates a formula without consulting or filling its pass result.
    fn eval_formula_body(&self, id: FormulaId, pass: &mut EvalPass<'_>) -> EvalResult {
        #[cfg(test)]
        FORMULA_EVALUATIONS.with(|count| count.set(count.get() + 1));
        let Some(key) = self.formula_slots.location(id) else {
            return Value::Error(FormulaError::Ref);
        };

        let sheet = key.sheet;
        let local = key.local();
        let Some(entry) = self.formula_slots.get(id) else {
            return Value::Number(0.0);
        };
        let Some(ast) = &entry.ast else {
            return Value::Error(entry.source_error().unwrap_or(FormulaError::Value));
        };
        let _origin = place::FormulaOriginGuard::push(local);
        let calculation = not_loaded::Calculation::start();
        debug_assert!(!pass.results.unfinished.met_loop, "each run clears it");
        let recorded = match pass.results.spill_pass.as_deref_mut() {
            Some(spill_pass) if entry.volatile() || entry.reads_at_runtime() => {
                Some(Box::new(spill_pass.start(id, entry, &self.random)))
            }
            _ => None,
        };
        let result = if entry.has_spill_refs() {
            let resolved = self.resolve_spill_refs(ast, sheet, pass, 1);
            if range_from_ast(&resolved, self.name_scope(sheet)).is_some() {
                self.eval_matrix_arg(&resolved, sheet, pass, 1)
                    .map(EvalMatrix::into_first)
                    .unwrap_or_else(Value::Error)
            } else {
                self.eval_ast(&resolved, sheet, pass, 1)
            }
        } else {
            self.eval_ast(ast, sheet, pass, 1)
        };
        if let Some(run) = recorded {
            if let Some(spill_pass) = pass.results.spill_pass.as_deref_mut() {
                spill_pass.finish(*run, &self.random);
            }
        }

        if pass.results.unfinished.met_loop {
            pass.results.unfinished.met_loop = false;
            if !self.circular.is_iterating() {
                return Value::Error(FormulaError::Circular);
            }
        }
        if calculation.waits() {
            return Value::Error(FormulaError::Loading);
        }

        cell_value(result)
    }

    /// Evaluate a conditional-format rule's or a measure's parsed expression
    /// at `place`. The pass recomputes nothing, so referenced formula cells
    /// give their stored results. The origin guard gives zero-argument
    /// ROW/COLUMN the target cell's coordinates.
    pub(crate) fn eval_conditional_ast(
        &self,
        ast: &Ast,
        place: ConditionalPlace,
        results: &mut FormulaResults,
    ) -> EvalResult {
        let ConditionalPlace {
            sheet,
            target,
            shift,
        } = place;
        let affected = FormulaWork::default();
        let mut pass = EvalPass {
            affected: &affected,
            results,
        };
        let _origin = place::FormulaOriginGuard::push(target);
        let calculation = not_loaded::Calculation::start();
        let result = place::read_shifted(shift, || self.eval_ast(ast, sheet, &mut pass, 0));

        if calculation.waits() {
            return Value::Error(FormulaError::Loading);
        }

        result
    }

    /// The value of the cell written as `cell` in the formula being calculated,
    /// on the sheet of `at`. `#[inline(always)]`: every cell read in a formula
    /// comes through here, and a call of its own costs `=IF(A1>B1,B1,C1)` 2%.
    #[inline(always)]
    fn eval_placed_cell(
        &self,
        cell: (u32, u32, RefFlags),
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let (row, column, flags) = cell;
        let (placed_row, placed_col) = place::placed_cell(row, column, flags);
        self.eval_at(at, placed_row as usize, placed_col as usize, pass)
    }

    pub(crate) fn eval_ast(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        if depth > FORMULA_RECURSION_LIMIT || branches::stack_low_at(pass, depth) {
            return Value::Error(FormulaError::Num);
        }

        match ast {
            Ast::Parameter { .. } | Ast::RegexPattern(_) | Ast::Lambda(_) => {
                self.eval_analysis_node_family(ast, pass)
            }
            Ast::Num(number) => Value::number(*number),
            Ast::Str(text) => Value::Text(std::rc::Rc::clone(text)),
            Ast::Bool(value) => Value::Bool(*value),
            Ast::Error(error) => Value::Error(*error),
            Ast::Missing => Value::Blank,
            Ast::Array(array) => {
                let crate::calc::ArrayLiteral { values, .. } = &**array;
                values.first().cloned().unwrap_or(Value::Blank)
            }
            Ast::Cell(row, column, flags) => {
                let at = EvalAt::new(sheet, depth + 1);
                self.eval_placed_cell((*row, *column, *flags), at, pass)
            }
            Ast::AbsCell(sheet_ref, row, column, flags) => {
                let at = EvalAt::new(sheet_ref.handle, depth + 1);
                self.eval_placed_cell((*row, *column, *flags), at, pass)
            }
            // A sheet that this workbook misses has no values here.
            Ast::Detached(_) | Ast::InvalidRef => Value::Error(FormulaError::Ref),
            Ast::LetSlot {
                slot,
                lambdas,
                expression,
            } => {
                let name = let_slots::LetUse {
                    slot: *slot,
                    lambdas: *lambdas,
                    expression,
                };
                self.eval_expanded_name(name, sheet, pass, depth)
            }
            Ast::LetName { slot, .. } => self.eval_let_name_family(*slot, sheet, pass, depth),
            Ast::DefinedName(used, _) => self.eval_defined_name_family(*used, sheet, pass, depth),
            Ast::UnknownFunc(call) => self.eval_unknown_call_family(call, sheet, pass, depth),
            Ast::Name(_) | Ast::UnresolvedStructured(_) => Value::Error(FormulaError::Name),
            Ast::Structured(reference) => match reference.cells() {
                Ok(_) if reference.covers_many() => Value::Error(FormulaError::Value),
                Ok(cell) => self.eval_at(
                    EvalAt::new(cell.sheet, depth + 1),
                    cell.row_start as usize,
                    cell.col_start as usize,
                    pass,
                ),
                Err(error) => Value::Error(error),
            },
            Ast::Range(..) | Ast::AbsRange(..) | Ast::SheetSpan(_) => {
                Value::Error(FormulaError::Value)
            }
            // Excel's unary plus returns its operand unchanged: text stays text.
            Ast::Pos(expr, _) => self.eval_ast(expr, sheet, pass, depth + 1),
            Ast::Neg(expr, _) => operators::unary(
                operators::UnaryOp::Neg,
                &self.eval_ast(expr, sheet, pass, depth + 1),
            ),
            Ast::Percent(expr, _) => operators::unary(
                operators::UnaryOp::Percent,
                &self.eval_ast(expr, sheet, pass, depth + 1),
            ),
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
            Ast::Chain(chain, _) => self.eval_chain_family(chain, sheet, pass, depth),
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
            Ast::Func(Func::Sum, arguments, _) if depth < FORMULA_RECURSION_LIMIT => self
                .eval_sum_family(arguments, sheet, pass, depth + 2)
                .unwrap_or_else(|| {
                    self.eval_func_family(Func::Sum, arguments, EvalAt::new(sheet, depth + 1), pass)
                }),
            Ast::Func(func, arguments, _) => {
                self.eval_func_family(*func, arguments, EvalAt::new(sheet, depth + 1), pass)
            }
        }
    }

    /// Out of line; see [`Self::eval_func_family`].
    #[inline(never)]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`eval_ast` sends only LAMBDA parameters, LAMBDAs and REGEX patterns here"
    )]
    fn eval_analysis_node_family(&self, ast: &Ast, pass: &EvalPass<'_>) -> EvalResult {
        match ast {
            Ast::Parameter { depth, index, .. } => {
                analysis::lambda::parameter_value(pass.results.call_frame(), *depth, *index)
            }
            Ast::RegexPattern(pattern) => Value::text(pattern.text()),
            _ => Value::Error(calc_reason::CalcReason::Lambda.error()),
        }
    }

    /// A called LAMBDA value (`LAMBDA(x,x)(1)`), else a host function. Out of
    /// line; see [`Self::eval_func_family`].
    #[inline(never)]
    fn eval_unknown_call_family(
        &self,
        call: &crate::calc::UnknownCall,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let crate::calc::UnknownCall {
            name,
            args: arguments,
        } = call;
        if name == LAMBDA_CALL {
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
        used: NameUse,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        match self.name_scope(sheet).in_place(used) {
            Some(InPlace::Range(range)) => self.named_range_value(range, pass, depth),
            Some(InPlace::Formula(expression)) => self.eval_ast(expression, sheet, pass, depth + 1),
            Some(InPlace::Shifted(expression, shift)) => {
                place::read_shifted(shift, || self.eval_ast(expression, sheet, pass, depth + 1))
            }
            None => self.eval_defined_name_read_family(used, sheet, pass, depth),
        }
    }

    /// The value of a defined name read through [`NameScope::read`]: its
    /// range's value, its formula's value, or `#NAME?` while undefined
    /// (`#REF!` for a linked workbook's name the link does not hold).
    #[inline(never)]
    fn eval_defined_name_read_family(
        &self,
        used: NameUse,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let read = self.name_scope(sheet).read(used);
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
                EvalAt::new(range.sheet, depth + 1),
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
    /// Every other family runs in its own out-of-line handler: see "Keep the
    /// `*_family` handlers out of line" in `docs/contributing/rust.md`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every function without its own arm takes the generic path; listing the 200 other Func variants adds nothing"
    )]
    #[inline(never)]
    fn eval_func_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if depth > FORMULA_RECURSION_LIMIT {
            return Value::Error(FormulaError::Num);
        }

        if let Func::Analysis(id) = func {
            if let Some(result) = self.eval_analysis_call_family(id, arguments, at, pass) {
                return result;
            }
        }

        if func == Func::Let {
            if matches!(arguments.first(), Some(Ast::LetName { .. })) {
                return self.eval_let_family(arguments, sheet, pass, depth);
            }
            let rewrite = RewriteAt {
                at: at.deeper(),
                scope: RewriteScope::Nested,
            };
            let value = self.with_expanded_let(arguments, rewrite.at, pass, |tree, tree_pass| {
                let resolved = self.resolve_let_runtime_refs(arguments, tree, rewrite, tree_pass);
                self.eval_ast(&resolved, sheet, tree_pass, depth + 1)
            });
            return value.unwrap_or_else(Value::Error);
        }

        match func {
            Func::Offset
            | Func::Indirect
            | Func::RangeOp
            | Func::TrimRef(_)
            | Func::Intersect
            | Func::Single
            | Func::Union
            | Func::Areas
            | Func::Choose
            | Func::Row
            | Func::Column
            | Func::Rows
            | Func::Columns
            | Func::Address => return self.eval_reference_family(func, arguments, at, pass),
            _ => {}
        }

        if func == Func::If {
            if !(2..=3).contains(&arguments.len()) {
                return Value::Error(FormulaError::Value);
            }
            let condition = self.eval_ast(&arguments[0], sheet, pass, depth + 1);
            let use_true_branch = match bool_from_value(&condition) {
                Ok(value) => value,
                Err(error) => return Value::Error(error),
            };
            let chosen = if use_true_branch {
                arguments.get(1)
            } else {
                arguments.get(2)
            };
            // As in Excel: an omitted `value_if_false` gives FALSE, and an
            // empty branch (`IF(TRUE,)`, `IF(FALSE,1,)`) an empty value.
            return match chosen {
                Some(branch) => self.eval_ast(branch, sheet, pass, depth + 1),
                None => Value::Bool(false),
            };
        }

        if func == Func::IfError {
            if !(1..=2).contains(&arguments.len()) {
                return Value::Error(FormulaError::Value);
            }
            let primary = &arguments[0];
            let value = self.eval_ast(primary, sheet, pass, depth + 1);
            // As in Excel, a missing or empty fallback gives 0.
            return if matches!(value, Value::Error(_)) {
                match arguments.get(1) {
                    Some(Ast::Missing) | None => Value::Number(0.0),
                    Some(fallback) => self.eval_ast(fallback, sheet, pass, depth + 1),
                }
            } else {
                value
            };
        }

        if func == Func::IfNa {
            if arguments.len() != 2 {
                return Value::Error(FormulaError::Value);
            }
            let value = self.eval_ast(&arguments[0], sheet, pass, depth + 1);
            return if value == Value::Error(FormulaError::Na) {
                match &arguments[1] {
                    Ast::Missing => Value::Number(0.0),
                    fallback => self.eval_ast(fallback, sheet, pass, depth + 1),
                }
            } else {
                value
            };
        }

        match func {
            Func::Ifs | Func::Switch => {
                return self.eval_conditional_family(func, arguments, at, pass)
            }
            Func::IsBlank
            | Func::IsNumber
            | Func::IsText
            | Func::IsLogical
            | Func::IsError
            | Func::IsErr
            | Func::IsNa
            | Func::Type
            | Func::ToNumber
            | Func::ToText
            | Func::FormulaText
            | Func::IsFormula
            | Func::Hyperlink
            | Func::Cell
            | Func::ErrorType
            | Func::Info
            | Func::IsNonText
            | Func::IsRef
            | Func::Sheet
            | Func::Sheets => return self.eval_information_family(func, arguments, at, pass),
            // Excel refuses an argument to a function that takes none when
            // the formula is entered, so the argument is never evaluated:
            // `=PI(1/0)` is #VALUE!, not #DIV/0!.
            Func::Pi | Func::True | Func::False | Func::Na if !arguments.is_empty() => {
                return Value::Error(FormulaError::Value)
            }
            Func::Today | Func::Now | Func::Rand | Func::RandBetween => {
                return self.eval_volatile_family(func, arguments, at, pass)
            }
            Func::CountIf
            | Func::CountIfs
            | Func::SumIf
            | Func::SumIfs
            | Func::AverageIfs
            | Func::AverageIf
            | Func::MaxIfs
            | Func::MinIfs
            | Func::CountBlank => {
                return self.eval_criteria_family(func, arguments, at.deeper(), pass)
            }
            Func::Lookup => return self.eval_vector_lookup(arguments, sheet, pass, depth + 1),
            Func::Index
            | Func::Match
            | Func::VLookup
            | Func::HLookup
            | Func::XLookup
            | Func::XMatch => return self.eval_lookup_family(func, arguments, at.deeper(), pass),
            _ => {}
        }

        if func == Func::SumProduct {
            if let Some(result) = self
                .sum_product_range_family(arguments, sheet, depth + 1)
                .or_else(|| self.sum_product_streamed_family(arguments, sheet, pass, depth + 1))
                .or_else(|| self.sum_product_arrays(arguments, at.deeper(), pass))
            {
                return result;
            }
        }

        if let Some(statistic) = statistics::number_statistic(func) {
            let call = StatisticCall {
                statistic,
                func,
                args: arguments,
                sheet,
                depth,
            };
            return self.eval_statistics_family(&call, pass);
        }

        if func == Func::Subtotal {
            return self.eval_subtotal_family(arguments, sheet, pass, depth);
        }

        if func == Func::Sum {
            if let Some(result) = self.eval_sum_family(arguments, sheet, pass, depth + 1) {
                return result;
            }
        }

        if let Some(result) = self.streamed_reduction(func, arguments, at.deeper(), pass) {
            return result;
        }

        self.eval_scalar_call_family(func, arguments, sheet, pass, depth)
    }

    /// The argument collection of a scalar built-in and the built-in itself
    /// (`apply_func_inline`). Out of line, so the routing in
    /// [`Self::eval_func_family`] keeps a small frame for the calls it
    /// finishes itself, such as `IF` and `SUM` over one range.
    #[inline(never)]
    #[expect(
        clippy::too_many_arguments,
        reason = "forwards the arguments of `eval_func_family` unchanged"
    )]
    #[expect(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "the argument loop `eval_func_family` held, moved out of line whole; helpers per argument kind would add a call per argument"
    )]
    fn eval_scalar_call_family(
        &self,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let read_size = ReadSize::of_call(self, func, arguments, sheet);
        let mut values = FuncAccumulator::for_func(func, read_size);
        let keeps_errors = values.keeps_errors();
        // An error in a later argument wins over a refused TRUE or FALSE:
        // `OCT2BIN(FALSE,#N/A)` is `#N/A`.
        let mut refuses_argument = false;
        // An argument's error ends the collection; the list goes back for
        // the next call either way.
        let collected = 'collect: {
            for argument in arguments {
                // A number written in the call needs none of the checks below.
                if let Ast::Num(number) = argument {
                    let pushed = values
                        .push_scalar(Value::number(*number))
                        .and_then(|()| values.finish_arg_with_missing(1, 1, false));
                    if let Err(error) = pushed {
                        break 'collect Err(error);
                    }
                    continue;
                }

                // An array parameter's values go straight into the accumulator.
                if let Some(read) = analysis::lambda::read_parameter_values(
                    pass.results.call_frame(),
                    argument,
                    &mut |value| {
                        if let (Value::Error(error), false) = (&value, keeps_errors) {
                            return Err(*error);
                        }
                        values.push_range(value)
                    },
                ) {
                    let finished = read.and_then(|extent| {
                        values.finish_arg_with_missing(extent.rows, extent.columns, false)
                    });
                    if let Err(error) = finished {
                        break 'collect Err(error);
                    }
                    continue;
                }
                let shape = if let Some(area) = argument_range(argument, self.name_scope(sheet)) {
                    match self.eval_range_values(area, pass, depth + 1, &mut values) {
                        Ok(shape) => shape,
                        Err(error) => break 'collect Err(error),
                    }
                } else if has_areas(argument, self.name_scope(sheet)) {
                    let areas = self.area_ranges(func, argument, sheet, depth + 1);
                    match self.eval_area_values(areas, pass, &mut values) {
                        Ok(shape) => shape,
                        Err(error) => break 'collect Err(error),
                    }
                } else if produces_array_with(argument, || pass.shapes(self.name_scope(sheet))) {
                    match self.eval_dynamic_array(argument, sheet, pass, depth + 1) {
                        Some(Ok(matrix)) => {
                            if let Err(error) = matrix.validate_copies(2) {
                                break 'collect Err(error);
                            }
                            let shape = Extent {
                                rows: matrix.rows,
                                columns: matrix.columns,
                            };
                            // One calculated error counts as given directly, not as read
                            // from a cell.
                            let is_one = matrix.cell_count() == 1;
                            let pushed = matrix.try_each(&mut |value| match value {
                                Value::Error(error) if !keeps_errors => Err(error),
                                Value::Error(_) if is_one => values.push_scalar(value),
                                Value::Error(_)
                                | Value::Number(_)
                                | Value::Text(_)
                                | Value::Bool(_)
                                | Value::Blank => values.push_range(value),
                            });
                            if let Err(error) = pushed {
                                break 'collect Err(error);
                            }
                            shape
                        }
                        // An array that fails as a whole is one error, given directly.
                        // `#NUM!` can also be a size that the engine refuses, which
                        // the counting functions must not count.
                        Some(Err(error))
                            if keeps_errors
                                && !matches!(
                                    error,
                                    FormulaError::Loading | FormulaError::Circular
                                )
                                && (error != FormulaError::Num
                                    || matches!(func, Func::Analysis(_))) =>
                        {
                            if let Err(full) = values.push_scalar(Value::Error(error)) {
                                break 'collect Err(full);
                            }
                            Extent::CELL
                        }
                        Some(Err(error)) => break 'collect Err(error),
                        None => {
                            let value = self.eval_ast(argument, sheet, pass, depth + 1);
                            if let (Value::Error(error), false) = (&value, keeps_errors) {
                                break 'collect Err(*error);
                            }
                            refuses_argument |= matches!(value, Value::Bool(_))
                                && refuses_logical_value(func, values.arg_count());
                            let pushed = if matches!(argument, Ast::Cell(..) | Ast::AbsCell(..))
                                && treats_cell_as_reference(func)
                            {
                                values.push_range(value)
                            } else {
                                values.push_scalar(value)
                            };
                            if let Err(error) = pushed {
                                break 'collect Err(error);
                            }
                            Extent::CELL
                        }
                    }
                } else if let Some(pushed) = self.push_passed_argument(
                    ArgumentSlot {
                        func,
                        index: values.arg_count(),
                        argument,
                    },
                    EvalAt::new(sheet, depth + 1),
                    pass,
                    &mut values,
                ) {
                    match pushed {
                        Ok(shape) => shape,
                        Err(error) => break 'collect Err(error),
                    }
                } else {
                    let value = self.eval_ast(argument, sheet, pass, depth + 1);
                    if let (Value::Error(error), false) = (&value, keeps_errors) {
                        break 'collect Err(*error);
                    }
                    refuses_argument |= matches!(value, Value::Bool(_))
                        && refuses_logical_value(func, values.arg_count());
                    let pushed = if matches!(argument, Ast::Cell(..) | Ast::AbsCell(..))
                        && treats_cell_as_reference(func)
                    {
                        values.push_range(value)
                    } else if matches!(value, Value::Blank) && counts_empty_value(func, argument) {
                        values.push_scalar(Value::number(0.0))
                    } else {
                        values.push_scalar(value)
                    };
                    if let Err(error) = pushed {
                        break 'collect Err(error);
                    }
                    Extent::CELL
                };
                let left_out = if matches!(argument, Ast::Missing) {
                    match empty_is_left_out(func, values.arg_count()) {
                        Ok(left_out) => left_out,
                        Err(error) => break 'collect Err(error),
                    }
                } else {
                    false
                };
                if let Err(error) =
                    values.finish_arg_with_missing(shape.rows, shape.columns, left_out)
                {
                    break 'collect Err(error);
                }
            }
            Ok(())
        };

        let result = match collected {
            Ok(()) if refuses_argument => Value::Error(FormulaError::Value),
            Ok(()) => apply_func_inline(func, &values),
            Err(error) => Value::Error(error),
        };
        values.finish_call();
        result
    }

    /// An analysis function's call when its family evaluates it: `#GETTING_DATA`
    /// while the family is not resident, an array call through the family's
    /// array hooks, a call its family evaluates from the arguments' trees,
    /// and the sums of squares streamed from their ranges. `None` leaves the
    /// call to the argument collection of [`Self::eval_scalar_call_family`].
    /// Out of line, so a built-in call pays one comparison for the analysis
    /// functions.
    #[inline(never)]
    fn eval_analysis_call_family(
        &self,
        id: u16,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        if !analysis::resident(id) {
            return Some(Value::Error(FormulaError::Loading));
        }
        let family = analysis::family(id);
        if let Some(hooks) = &family.array {
            if (hooks.produces_array)(id, arguments, pass.shapes(self.name_scope(sheet))) {
                let matrix = (hooks.evaluate)(self, id, arguments, at, pass)
                    .and_then(|matrix| matrix.validate_copies(1).map(|()| matrix));
                return Some(matrix.map_or_else(Value::Error, EvalMatrix::into_first));
            }
        }
        if let Some(evaluate) = family.evaluate_ast {
            return Some(evaluate(self, id, arguments, at, pass));
        }
        match id {
            analysis::SUMSQ_ID => {
                analysis::math::streamed_sum_squares(self, arguments, sheet, pass, depth + 1)
            }
            analysis::SUMX2MY2_ID | analysis::SUMX2PY2_ID | analysis::SUMXMY2_ID => {
                analysis::math::streamed_paired_squares(
                    self,
                    analysis::math::Function::of(id),
                    arguments,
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
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        if func == Func::Ifs {
            return self.eval_ifs(arguments, at, pass);
        }
        if func == Func::Switch {
            return self.eval_switch(arguments, at, pass);
        }
        Value::Error(FormulaError::Value)
    }

    /// `IFS`: the value after the first true condition.
    fn eval_ifs(&self, arguments: &[Ast], at: EvalAt, pass: &mut EvalPass<'_>) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if arguments.len() < 2 || !arguments.len().is_multiple_of(2) {
            return Value::Error(FormulaError::Value);
        }
        for pair in arguments.as_chunks::<2>().0 {
            let condition = self.eval_ast(&pair[0], sheet, pass, depth + 1);
            match bool_from_value(&condition) {
                Ok(true) => return self.eval_ast(&pair[1], sheet, pass, depth + 1),
                Ok(false) => {}
                Err(error) => return Value::Error(error),
            }
        }
        Value::Error(FormulaError::Na)
    }

    /// `SWITCH`: the value after the first case equal to the expression, or
    /// the default.
    fn eval_switch(&self, arguments: &[Ast], at: EvalAt, pass: &mut EvalPass<'_>) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if arguments.len() < 3 {
            return Value::Error(FormulaError::Value);
        }
        let expression = self.eval_ast(&arguments[0], sheet, pass, depth + 1);
        if let Value::Error(error) = expression {
            return Value::Error(error);
        }
        let pairs_end = if arguments.len().is_multiple_of(2) {
            arguments.len() - 1
        } else {
            arguments.len()
        };
        for pair in arguments[1..pairs_end].as_chunks::<2>().0 {
            let case = self.eval_ast(&pair[0], sheet, pass, depth + 1);
            match compare_operands(&expression, &case) {
                Ok(Ordering::Equal) => return self.eval_ast(&pair[1], sheet, pass, depth + 1),
                Ok(_) => {}
                Err(error) => return Value::Error(error),
            }
        }
        if pairs_end < arguments.len() {
            self.eval_ast(&arguments[pairs_end], sheet, pass, depth + 1)
        } else {
            Value::Error(FormulaError::Na)
        }
    }

    /// `TODAY`, `NOW`, `RAND` and `RANDBETWEEN`.
    #[cold]
    #[inline(never)]
    fn eval_volatile_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        if matches!(func, Func::Today | Func::Now) {
            if !arguments.is_empty() {
                return Value::Error(FormulaError::Value);
            }
            return Value::number(if func == Func::Today {
                self.time.serial().floor()
            } else {
                self.time.serial()
            });
        }

        if matches!(func, Func::Rand | Func::RandBetween) {
            return self.eval_random_func(func == Func::RandBetween, arguments, at.deeper(), pass);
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
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        let mut fold = ReductionFold::new(func)?;
        let names = self.name_scope(sheet);
        let is_read_whole = |argument: &Ast| {
            range_from_ast(argument, names).is_some()
                || (!has_areas(argument, names)
                    && produces_array_with(argument, || pass.shapes(names)))
        };
        if !arguments.iter().all(is_read_whole) {
            return None;
        }

        for argument in arguments {
            let folded = match range_from_ast(argument, names) {
                Some(range) => self
                    .fold_range(range, &mut fold, pass, depth)
                    .map(|_is_literal| ()),
                None => self.fold_array_family(argument, &mut fold, at, pass)?,
            };
            if let Err(error) = folded {
                return Some(Value::Error(error));
            }
        }
        Some(fold.finish())
    }

    /// Pushes the cells of `range` in a `size` that its sheet doesn't store
    /// whole.
    #[cold]
    #[inline(never)]
    fn eval_longer_range_values(
        &self,
        (range, size): (CellRange, Extent),
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        values: &mut FuncAccumulator,
    ) -> FormulaResult<Extent> {
        let matrix = RangeView::clipped(self, range, at.depth)?.materialize(size, pass)?;
        values.reserve(size.cells())?;
        let keeps_errors = values.keeps_errors();
        matrix.try_each(&mut |value| match value {
            Value::Error(error) if !keeps_errors => Err(error),
            Value::Error(_) | Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                values.push_range(value)
            }
        })?;

        Ok(size)
    }

    /// Pushes the cells of `range` as one argument.
    fn eval_range_values(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
        values: &mut FuncAccumulator,
    ) -> FormulaResult<Extent> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let sheet = range.sheet;
        let Some(data) = self.sheets.get(sheet.index()) else {
            return Err(FormulaError::Ref);
        };
        let clipped = ClippedRange::of(self, range)?;
        let ClippedRange {
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge,
        } = clipped;
        let total = clipped.cell_count();
        if total as u64 > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }

        let extent = Extent { rows, columns };
        let size = values.read_size().of_range(self, range, extent)?;
        if size != extent {
            let at = EvalAt::new(sheet, depth);
            return self.eval_longer_range_values((range, size), at, pass, values);
        }
        if is_past_edge {
            values.reserve(total)?;
            for _ in 0..total {
                values.push_range(Value::Blank)?;
            }
            return Ok(extent);
        }

        preview_limits::range(
            data,
            (row_start, col_start),
            (rows, columns),
            preview_limits::RangeRead::Cells,
        )?;

        values.reserve(total)?;
        let literals = LiteralSources::new(data, depth);
        let mut push_cell = |row: usize, column: usize| -> FormulaResult<()> {
            if !data.cells.is_loaded(row, column) {
                return Err(not_loaded::unread_cell());
            }
            let i = data.cells.index(row, column);
            let value = match literals.and_then(|sources| sources.value_at(&self.strings, i)) {
                Some(value) => value,
                None if data.cells.kind_at(i) == KIND_EMPTY => Value::Blank,
                None => self.eval_at(EvalAt::new(sheet, depth + 1), row, column, pass),
            };
            if let (Value::Error(error), false) = (&value, values.keeps_errors()) {
                return Err(*error);
            }
            values.push_range(value)
        };
        for row in row_start..row_start + rows {
            for column in col_start..col_start + columns {
                push_cell(row, column)?;
            }
        }

        Ok(extent)
    }
}
