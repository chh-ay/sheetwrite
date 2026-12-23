//! The arguments of the statistics that read numbers: MEDIAN, MODE.SNGL,
//! LARGE, SMALL, RANK.EQ, PERCENTILE.INC, QUARTILE.INC, STDEV.S, STDEV.P,
//! VAR.S, VAR.P, GEOMEAN, CORREL, COVARIANCE.S and COVARIANCE.P.
//!
//! A range argument is read in place through its [`RangeView`]: only its
//! numbers are kept, not a value per cell. Every other argument reads as the
//! function accumulator reads it, so the results and the error that wins are
//! the same: an error cell or argument stops the evaluation at once, and an
//! error that only reading a number reveals (text that isn't a number, a
//! number that isn't finite) is reported when the statistic reads that
//! argument. Only CORREL and the covariances keep errors in their place,
//! because Excel compares the sizes of their lists first.

use std::rc::Rc;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, Value, FORMULA_RECURSION_LIMIT, MAX_FUNCTION_ARGS,
    RANGE_CELL_LIMIT,
};

use super::areas::has_areas;
use super::argument::{ArgumentList, ArgumentSlot};
use super::array::ast_produces_array;
use super::functions::{treats_cell_as_reference, FuncAccumulator};
use super::matrix::argument_range;
use super::paired_sums::PairedCell;
use super::preview_limits::RangeRead;
use super::range_view::{NumberSink, RangeView};
use super::read_size::ReadSize;
use super::shape::Extent;
use super::shortened::Reduction;
use super::statistics::{self, NumberStatistic, PairedKind};
use super::value::aggregate_number;
use super::{EvalAt, EvalPass};

/// The cells of the arguments, in argument order.
enum Cells {
    Numbers(Vec<f64>),
    /// Every cell, for a statistic that pairs cells by position.
    Paired(Vec<PairedCell>),
}

/// The numbers of a range, and whether one of them isn't finite.
struct NumberList<'a> {
    numbers: &'a mut Vec<f64>,
    non_finite: bool,
}

impl NumberSink for NumberList<'_> {
    #[inline]
    fn number(&mut self, number: f64) {
        if number.is_finite() {
            self.numbers.push(number);
        } else {
            self.non_finite = true;
        }
    }

    #[inline]
    fn skipped(&mut self) {}
}

/// Every cell of a range, for a paired statistic.
struct PairedList<'a>(&'a mut Vec<PairedCell>);

impl NumberSink for PairedList<'_> {
    #[inline]
    fn number(&mut self, number: f64) {
        self.0.push(PairedCell::Number(number));
    }

    #[inline]
    fn skipped(&mut self) {
        self.0.push(PairedCell::Skipped);
    }

    /// An error that only says that a value isn't known yet ends the call.
    fn error(&mut self, error: FormulaError) -> Result<(), FormulaError> {
        if matches!(
            error,
            FormulaError::Loading | FormulaError::Busy | FormulaError::Circular
        ) {
            return Err(error);
        }

        self.0.push(PairedCell::Error(error));
        Ok(())
    }
}

/// One argument: where its cells end, how many cells it has, its first
/// value and the first error that reading its numbers gives.
struct Arg {
    end: usize,
    cells: usize,
    first: Value,
    deferred: Option<FormulaError>,
}

/// The numbers of one literal-only range in [`f64::total_cmp`] order, and
/// whether one of its numbers isn't finite.
pub(crate) struct SortedNumbers {
    numbers: Box<[f64]>,
    non_finite: bool,
}

/// What reading a shared range for an order statistic gave: its sorted
/// numbers, or the error the read stopped at.
pub(crate) type OrderedRange = Result<Rc<SortedNumbers>, FormulaError>;

/// The sorted numbers of literal-only ranges that more than one LARGE, SMALL
/// or RANK.EQ formula reads in one pass, by range group: each formula then
/// selects or counts in the sorted list instead of reading every cell. A
/// range with formula or spill cells is not kept, as for shared sums.
///
/// `slots` maps a group to its entry and is valid only where `entries`
/// holds that group, so the pass drops only `entries`.
#[derive(Default)]
pub(crate) struct OrderedRanges {
    slots: Vec<u32>,
    entries: Vec<(u32, OrderedRange)>,
}

impl OrderedRanges {
    /// The range of `group`, when this pass has read it.
    pub(crate) fn get(&self, group: usize) -> Option<OrderedRange> {
        let slot = *self.slots.get(group)? as usize;
        self.entries
            .get(slot)
            .filter(|(stored, _)| *stored as usize == group)
            .map(|(_, range)| range.clone())
    }

    /// Keeps `range` for `group` for the rest of the pass; `groups` is the
    /// index's group count.
    pub(crate) fn insert(&mut self, group: usize, groups: usize, range: OrderedRange) {
        if self.slots.len() != groups {
            self.slots.resize(groups, 0);
        }
        let Some(slot) = self.slots.get_mut(group) else {
            return;
        };
        *slot = self.entries.len() as u32;
        self.entries.push((group as u32, range));
    }
}

/// The arguments of a statistic, read once.
pub(super) struct StatisticArgs {
    cells: Cells,
    args: Vec<Arg>,
    /// Cells across all arguments, against the accumulator's cell limit.
    total_cells: usize,
    current: Option<Arg>,
    /// The sorted numbers of the argument a shared range stood for; its
    /// numbers are not in `cells`.
    ordered: Option<Rc<SortedNumbers>>,
    /// MODE.SNGL skips text and logical values written as arguments, as every
    /// statistic does in a range (verified in Excel 16.0.20625).
    skips_written_values: bool,
}

impl StatisticArgs {
    const fn new(statistic: NumberStatistic) -> Self {
        Self {
            cells: if statistic.is_paired() {
                Cells::Paired(Vec::new())
            } else {
                Cells::Numbers(Vec::new())
            },
            args: Vec::new(),
            total_cells: 0,
            current: None,
            ordered: None,
            skips_written_values: matches!(statistic, NumberStatistic::Mode),
        }
    }

    /// The arguments as the function accumulator holds them, for the callers
    /// that evaluate their arguments themselves.
    pub(super) fn from_accumulator(values: &FuncAccumulator, statistic: NumberStatistic) -> Self {
        let mut arguments = Self::new(statistic);
        for index in 0..values.arg_count() {
            let entries = values.arg(index).unwrap_or_default();
            arguments.start_arg();
            if let Some(argument) = &mut arguments.current {
                argument.cells = entries.len();
            }
            for entry in entries {
                arguments.push_value(&entry.value, entry.from_range);
            }
            arguments.finish_arg(
                entries
                    .first()
                    .map_or(Value::Blank, |entry| entry.value.clone()),
            );
        }
        arguments
    }

    fn start_arg(&mut self) {
        self.current = Some(Arg {
            end: 0,
            cells: 0,
            first: Value::Blank,
            deferred: None,
        });
    }

    /// Counts `cells` more cells against the accumulator's limit per call.
    const fn count_cells(&mut self, cells: usize) -> Result<(), FormulaError> {
        let total = self.total_cells.saturating_add(cells);
        if total > RANGE_CELL_LIMIT as usize {
            return Err(FormulaError::Num);
        }
        self.total_cells = total;
        if let Some(argument) = &mut self.current {
            argument.cells += cells;
        }
        Ok(())
    }

    fn reserve(&mut self, cells: usize) -> Result<(), FormulaError> {
        let reserved = match &mut self.cells {
            Cells::Numbers(numbers) => numbers.try_reserve(cells),
            Cells::Paired(paired) => paired.try_reserve(cells),
        };
        reserved.map_err(FormulaError::from)
    }

    fn defer(&mut self, error: FormulaError) {
        if let Some(argument) = &mut self.current {
            argument.deferred.get_or_insert(error);
        }
    }

    /// A value that is not an error, read from a range when `from_range`.
    fn push_value(&mut self, value: &Value, from_range: bool) {
        let skips_text = from_range || self.skips_written_values;
        match &mut self.cells {
            Cells::Numbers(numbers) => match aggregate_number(value, skips_text) {
                Ok(Some(number)) => numbers.push(number),
                Ok(None) => {}
                Err(error) => self.defer(error),
            },
            Cells::Paired(cells) => cells.push(PairedCell::of(value)),
        }
    }

    /// Keeps `error` in its place in a paired list; any other statistic ends
    /// with it.
    fn push_error(&mut self, error: FormulaError) -> Result<(), FormulaError> {
        match &mut self.cells {
            Cells::Numbers(_) => Err(error),
            Cells::Paired(cells) => PairedList(cells).error(error),
        }
    }

    fn finish_arg(&mut self, first: Value) {
        let Some(mut argument) = self.current.take() else {
            return;
        };
        argument.end = match &self.cells {
            Cells::Numbers(numbers) => numbers.len(),
            Cells::Paired(cells) => cells.len(),
        };
        argument.first = first;
        self.args.push(argument);
    }

    pub(super) const fn arg_count(&self) -> usize {
        self.args.len()
    }

    pub(super) fn arg_value(&self, index: usize) -> Option<&Value> {
        self.args.get(index).map(|argument| &argument.first)
    }

    /// The value of argument `index` when it holds only one.
    pub(super) fn lone_value(&self, index: usize) -> Option<&Value> {
        self.args
            .get(index)
            .filter(|argument| argument.cells == 1)
            .map(|argument| &argument.first)
    }

    /// Whether an argument is empty, or one empty cell given alone rather than
    /// inside a larger range.
    pub(super) fn has_lone_empty_value(&self) -> bool {
        self.args
            .iter()
            .any(|argument| argument.cells == 1 && matches!(argument.first, Value::Blank))
    }

    fn start(&self, index: usize) -> usize {
        index
            .checked_sub(1)
            .and_then(|previous| self.args.get(previous))
            .map_or(0, |previous| previous.end)
    }

    /// The numbers of the arguments in `args`, after their cell count is
    /// checked against `max_cells` and the first error that reading their
    /// numbers gives. A statistic may reorder them: it reads them once.
    fn numbers_of(
        &mut self,
        arguments: std::ops::Range<usize>,
        max_cells: usize,
    ) -> Result<&mut [f64], FormulaError> {
        let selected = self.args.get(arguments.clone()).unwrap_or_default();
        if selected
            .iter()
            .map(|argument| argument.cells)
            .sum::<usize>()
            > max_cells
        {
            return Err(FormulaError::Num);
        }
        if let Some(error) = selected.iter().find_map(|argument| argument.deferred) {
            return Err(error);
        }
        let start = self.start(arguments.start);
        let end = selected.last().map_or(start, |argument| argument.end);
        let Cells::Numbers(numbers) = &mut self.cells else {
            return Err(FormulaError::Value);
        };
        Ok(numbers.get_mut(start..end).unwrap_or_default())
    }

    /// The numbers of argument `index`, or none when it is absent.
    pub(super) fn numbers(
        &mut self,
        index: usize,
        max_cells: usize,
    ) -> Result<&mut [f64], FormulaError> {
        self.numbers_of(index..index + 1, max_cells)
    }

    pub(super) fn all_numbers(&mut self, max_cells: usize) -> Result<&mut [f64], FormulaError> {
        let count = self.args.len();
        self.numbers_of(0..count, max_cells)
    }

    /// The sorted numbers of the argument a shared literal range stood for.
    /// Only LARGE, SMALL and RANK.EQ read their range this way, and only that
    /// argument's numbers are missing from [`Self::numbers`].
    pub(super) fn ordered(&self) -> Option<&[f64]> {
        self.ordered.as_deref().map(|sorted| &*sorted.numbers)
    }

    pub(super) fn paired(&self, index: usize) -> &[PairedCell] {
        let Cells::Paired(cells) = &self.cells else {
            return &[];
        };
        let start = self.start(index);
        let end = self.args.get(index).map_or(start, |argument| argument.end);
        cells.get(start..end).unwrap_or_default()
    }
}

struct Reader<'a> {
    store: &'a CellStore,
    func: Func,
    sheet: SheetHandle,
    values: StatisticArgs,
    read_size: ReadSize,
    /// The argument whose range may be read as a shared sorted list:
    /// LARGE and SMALL's array, RANK.EQ's reference.
    ordered_arg: Option<usize>,
}

/// One argument that a call passes on, read into `reader`.
struct PassedList<'list, 'store> {
    reader: &'list mut Reader<'store>,
    first: Option<Value>,
}

impl ArgumentList for PassedList<'_, '_> {
    fn push_value(&mut self, value: Value, from_cell: bool) -> Result<(), FormulaError> {
        if let Value::Error(error) = value {
            return Err(error);
        }

        self.reader.values.count_cells(1)?;
        self.reader.values.push_value(&value, from_cell);
        self.first.get_or_insert(value);
        Ok(())
    }

    fn push_area(
        &mut self,
        area: CellRange,
        depth: usize,
        _store: &CellStore,
        pass: &mut EvalPass<'_>,
    ) -> Result<Extent, FormulaError> {
        let value = self.reader.range(area, pass, depth)?;
        self.first.get_or_insert(value);
        // The reader keeps no shapes.
        Ok(Extent::CELL)
    }
}

impl Reader<'_> {
    /// Reads `area` as the function accumulator does, keeping only what the
    /// statistic reads. Returns the area's first value.
    fn range(
        &mut self,
        area: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let view = RangeView::clipped(self.store, area, depth)?;
        let (rows, columns) = view.shape();
        let stored = Extent { rows, columns };
        let size = self.read_size.of_range(self.store, area, stored)?;
        if size != stored {
            let matrix = view.materialize(size, pass)?;
            self.push_matrix_values(&matrix.values)?;
            return Ok(matrix.into_first());
        }

        let cells = (rows as u64).saturating_mul(columns as u64);
        if cells > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }
        self.values.count_cells(cells as usize)?;

        self.values.reserve(cells as usize)?;
        match &mut self.values.cells {
            Cells::Numbers(numbers) => {
                let mut sink = NumberList {
                    numbers,
                    non_finite: false,
                };
                view.scan_numbers(pass, &mut sink)?;
                let non_finite = sink.non_finite;
                if non_finite {
                    self.values.defer(FormulaError::Num);
                }
            }
            Cells::Paired(paired) => view.scan_numbers(pass, &mut PairedList(paired))?,
        }
        Ok(view.cell(0, 0, pass))
    }

    /// Reads `area` as [`Self::range`] does, from the sorted numbers this
    /// pass keeps for it when more than one formula reads it and every cell
    /// is a literal. Any other range is read cell by cell.
    fn ordered_range(
        &mut self,
        area: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let shared = self
            .store
            .graph
            .index()
            .and_then(|index| index.shared_range_group(area));
        let (Some((group, groups)), true) = (shared, depth <= FORMULA_RECURSION_LIMIT) else {
            return self.range(area, pass, depth);
        };
        let view = RangeView::clipped(self.store, area, depth)?;
        let (rows, columns) = view.shape();
        let cells = (rows as u64).saturating_mul(columns as u64);
        if cells > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }

        let shared = match pass.results.ordered_range(group) {
            Some(sorted) => {
                view.charge_preview(RangeRead::Typed)?;
                sorted
            }
            None if view.literal_columns().is_some() => {
                let sorted = sorted_numbers(&view, cells as usize, pass);
                pass.results
                    .share_ordered_range(group, groups, sorted.clone());
                sorted
            }
            None => return self.range(area, pass, depth),
        };
        self.values.count_cells(cells as usize)?;
        let sorted = shared?;
        if sorted.non_finite {
            self.values.defer(FormulaError::Num);
        }
        self.values.ordered = Some(sorted);
        Ok(view.cell(0, 0, pass))
    }

    /// The areas of a union or a 3-D reference, area by area. Returns the
    /// first value of the first area.
    fn areas(
        &mut self,
        reference: &Ast,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let mut first = None;
        for area in self
            .store
            .area_ranges(self.func, reference, self.sheet, depth)
        {
            let (range, range_depth) = area?;
            let value = self.range(range, pass, range_depth)?;
            first.get_or_insert(value);
        }

        if let Some(value) = first {
            return Ok(value);
        }
        // Every sheet of the span is smaller than the range: one blank keeps
        // the argument.
        self.values.count_cells(1)?;
        self.values.push_value(&Value::Blank, true);
        Ok(Value::Blank)
    }

    /// An argument that is not a written range: an array, or one value.
    /// Returns its first value.
    fn value(
        &mut self,
        argument: &Ast,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if ast_produces_array(argument, pass.shapes(self.store.name_scope(self.sheet))) {
            let at = EvalAt::new(self.sheet, depth + 1);
            // A paired list keeps every element in its place.
            let short = matches!(self.values.cells, Cells::Numbers(_))
                .then(|| {
                    self.store
                        .shortened_array(Reduction::Numbers, argument, at, pass)
                })
                .flatten();
            let array = match short {
                Some(found) => Some(Ok(found.matrix)),
                None => self
                    .store
                    .eval_dynamic_array(argument, self.sheet, pass, depth + 1),
            };
            if let Some(result) = array {
                let matrix = match result {
                    Ok(matrix) => matrix,
                    Err(error) => return self.lone_error(error),
                };
                matrix.validate_copies(2)?;
                self.push_matrix_values(&matrix.values)?;
                return Ok(matrix.values.first().map_or(Value::Blank, Clone::clone));
            }
        }

        let at = EvalAt::new(self.sheet, depth + 1);
        let slot = ArgumentSlot {
            func: self.func,
            index: self.values.args.len(),
            argument,
        };
        let store = self.store;
        let mut list = PassedList {
            reader: self,
            first: None,
        };
        if let Some(pushed) = store.push_passed_argument(slot, at, pass, &mut list) {
            return pushed.map(|_| list.first.unwrap_or(Value::Blank));
        }

        let value = self.store.eval_ast(argument, self.sheet, pass, depth + 1);
        if let Value::Error(error) = value {
            return self.lone_error(error);
        }
        let from_range = treats_cell_as_reference(self.func)
            && matches!(argument, Ast::Cell(..) | Ast::AbsCell(..));
        self.values.count_cells(1)?;
        self.values.push_value(&value, from_range);
        Ok(value)
    }

    /// An argument that is one error, for a statistic that keeps errors.
    fn lone_error(&mut self, error: FormulaError) -> Result<Value, FormulaError> {
        self.values.push_error(error)?;
        self.values.count_cells(1)?;
        Ok(Value::Error(error))
    }

    /// Pushes the `values` of an array argument; the first error stops,
    /// unless the statistic keeps errors.
    fn push_matrix_values(&mut self, values: &[Value]) -> Result<(), FormulaError> {
        for value in values {
            if let Value::Error(error) = value {
                self.values.push_error(*error)?;
                self.values.count_cells(1)?;
            } else {
                self.values.count_cells(1)?;
                self.values.push_value(value, true);
            }
        }
        Ok(())
    }

    /// The range argument `area` at position `index`: the ordered argument
    /// keeps its order, any other reads as a range.
    fn range_arg(
        &mut self,
        index: usize,
        area: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if self.ordered_arg == Some(index) {
            self.ordered_range(area, pass, depth)
        } else {
            self.range(area, pass, depth)
        }
    }

    /// Reads every argument in order, as the function accumulator does.
    fn read(
        mut self,
        arguments: &[Ast],
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<StatisticArgs, FormulaError> {
        for (index, argument) in arguments.iter().enumerate() {
            self.values.start_arg();
            let first =
                if let Some(area) = argument_range(argument, self.store.name_scope(self.sheet)) {
                    self.range_arg(index, area, pass, depth + 1)?
                } else if has_areas(argument, self.store.name_scope(self.sheet)) {
                    self.areas(argument, pass, depth + 1)?
                } else {
                    self.value(argument, pass, depth)?
                };

            if self.values.args.len() >= MAX_FUNCTION_ARGS {
                return Err(FormulaError::Value);
            }
            self.values.finish_arg(first);
        }
        Ok(self.values)
    }
}

/// The numbers of `view`, a range of `cells` literal cells, sorted for
/// [`OrderedRanges`].
fn sorted_numbers(view: &RangeView<'_>, cells: usize, pass: &mut EvalPass<'_>) -> OrderedRange {
    let mut numbers = Vec::new();
    if numbers.try_reserve_exact(cells).is_err() {
        return Err(FormulaError::Num);
    }
    let mut sink = NumberList {
        numbers: &mut numbers,
        non_finite: false,
    };
    view.scan_numbers(pass, &mut sink)?;
    let non_finite = sink.non_finite;
    crate::sorting::sort_f64(&mut numbers);
    Ok(Rc::new(SortedNumbers {
        numbers: numbers.into_boxed_slice(),
        non_finite,
    }))
}

pub(super) struct StatisticCall<'a> {
    pub(super) statistic: NumberStatistic,
    pub(super) func: Func,
    pub(super) args: &'a [Ast],
    pub(super) sheet: SheetHandle,
    pub(super) depth: usize,
}

impl CellStore {
    /// CORREL or COVARIANCE of two written ranges of dense literal cells of
    /// the same size, read in place without keeping the cells. `None` leaves
    /// the call to the general reader, before any cell is evaluated.
    fn literal_paired(
        &self,
        kind: PairedKind,
        call: &StatisticCall<'_>,
    ) -> Option<Result<f64, FormulaError>> {
        let [left_arg, right_arg] = call.args else {
            return None;
        };
        let depth = call.depth + 1;
        if depth > FORMULA_RECURSION_LIMIT {
            return None;
        }
        let names = self.name_scope(call.sheet);
        let left_range = argument_range(left_arg, names)?;
        let right_range = argument_range(right_arg, names)?;
        if Extent::written(left_range) != Extent::written(right_range) {
            return None;
        }

        let left = RangeView::clipped(self, left_range, depth).ok()?;
        let right = RangeView::clipped(self, right_range, depth).ok()?;
        if left.shape() != right.shape() {
            return None;
        }
        let (left_rows, left_cols) = left.shape();
        let cells = left_rows.checked_mul(left_cols)?;
        if cells.checked_mul(2)? > RANGE_CELL_LIMIT as usize {
            return None;
        }

        let read = left.literal_pair_sums(&right)?;
        Some(read.and_then(|sums| kind.result(&sums)))
    }

    /// A statistic that reads numbers, with its range arguments read in
    /// place. See `eval_func_family` for why families live in out-of-line
    /// `*_family` handlers.
    #[inline(never)]
    pub(super) fn eval_statistics_family(
        &self,
        call: &StatisticCall<'_>,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        if let NumberStatistic::Paired(kind) = call.statistic {
            if let Some(result) = self.literal_paired(kind, call) {
                return result.map_or_else(Value::Error, Value::number);
            }
        }

        let reader = Reader {
            store: self,
            func: call.func,
            sheet: call.sheet,
            values: StatisticArgs::new(call.statistic),
            read_size: ReadSize::of_call(self, call.func, call.args, call.sheet),
            ordered_arg: call.statistic.ordered_arg(),
        };
        match reader.read(call.args, pass, call.depth) {
            Ok(mut values) => statistics::apply_numbers(call.statistic, &mut values),
            Err(error) => Value::Error(error),
        }
    }
}
