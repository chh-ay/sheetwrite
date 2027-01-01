//! A window's conditional formats: which rules read it, the cells each rule
//! marks, and the range statistics and value counts the rules compare with.

use std::cmp::Ordering;

use sheetwrite_base::{compare_texts, Axis, CellPos, Col, Row};
use sheetwrite_document::{AverageCondition, BlockCell, RangeEnd, TopCondition};

use super::rules::{FormatRule, PointValue, ScalePoint, SharedStats, Test};
use super::*;
use crate::calc::CmpOp;
use crate::convert::usize_from_u32;
use crate::eval::{
    boolean_text, compare_operands, ordering_passes, text_from_value, CountedValues, FoundValues,
    SearchedText,
};

/// A window's conditional-format result: the rules that reach it, each
/// cell's matches among them, and the resolved thresholds of its scales.
#[derive(Default)]
pub(super) struct CondWindow {
    /// Indices of the rules whose range meets the window, in rule order.
    pub(super) active: Vec<u32>,
    /// [`CondWindow::words`] words per cell, row-major: bit `i` of word `w`
    /// set means rule `active[w * 32 + i]` holds at the cell.
    pub(super) masks: Vec<u32>,
    /// The thresholds of each active colour scale, data bar and icon set,
    /// in `active` order.
    pub(super) values: Vec<f64>,
}

impl CondWindow {
    /// Mask words per cell.
    pub(super) const fn words(&self) -> usize {
        self.active.len().div_ceil(MASK_BITS)
    }

    /// Length in words of the packed section: the count of active rules,
    /// the active rules, then the masks. Empty when no rule reaches the
    /// window, so rule-free windows pay nothing.
    pub(super) const fn section_len(&self) -> usize {
        if self.active.is_empty() {
            0
        } else {
            1 + self.active.len() + self.masks.len()
        }
    }
}

/// The rows a window shows: the data row of each window row, and the
/// lowest and highest of them.
pub(super) struct WindowRows<F> {
    pub(super) at: F,
    pub(super) first: u32,
    pub(super) last: u32,
}

/// Per-cell conditional-format matches for one window over the rules whose
/// range meets it, as [`CondWindow`] lays them out. Value predicates read
/// the window's output arrays: the displayed values, formula results and
/// error sentinels included. Formula rules evaluate at each covered cell;
/// top, average, duplicate and scale rules read their range once for the
/// window. A matched stop-if-true rule ends the cell.
pub(super) fn cond_matches_for_window<F: Fn(usize) -> u32>(
    store: &CellStore,
    sheet_index: SheetHandle,
    rows: &WindowRows<F>,
    columns: &[u32],
    cells: &WindowCells,
) -> CondWindow {
    let n_rows = cells.n_rows;
    if n_rows == 0 {
        return CondWindow::default();
    }
    let Some(rules) = store.rules_of(sheet_index) else {
        return CondWindow::default();
    };

    let (Some(&first_col), Some(&last_col)) = (columns.iter().min(), columns.iter().max()) else {
        return CondWindow::default();
    };
    let in_window = rules.iter().enumerate().filter(|(_, rule)| {
        let (first, last) = (rule.bounds.first(), rule.bounds.last());
        first.row.index() <= rows.last
            && last.row.index() >= rows.first
            && first.col.index() <= last_col
            && last.col.index() >= first_col
    });
    let (active, reaching): (Vec<u32>, Vec<_>) =
        in_window.map(|(index, rule)| (index as u32, rule)).unzip();
    if active.is_empty() {
        return CondWindow::default();
    }

    let shown_rows = (0..n_rows).filter_map(|ri| Some((ri, Row::new((rows.at)(ri))?)));
    let shown_columns = (0..)
        .zip(columns)
        .filter_map(|(ci, &column)| Some((ci, Col::new(column)?)));
    let window = ShownWindow {
        store,
        sheet: sheet_index,
        cells,
        rows: at_most(n_rows, shown_rows),
        columns: at_most(columns.len(), shown_columns),
    };
    let words = active.len().div_ceil(MASK_BITS);
    let cell_count = n_rows * columns.len();
    let mut marks = Marks {
        masks: vec![0; cell_count * words],
        words,
        column_count: columns.len(),
        stopped: Vec::new(),
    };
    let mut results = FormulaResults::default();
    let mut values = Vec::new();
    for (local, rule) in reaching.into_iter().enumerate() {
        if rule.stops_others && marks.stopped.is_empty() {
            marks.stopped = vec![false; cell_count];
        }

        let stats = rule.range_stats(store, sheet_index, &mut results);
        if let Some(RangeStats::Thresholds(thresholds)) = stats.as_deref() {
            values.extend_from_slice(thresholds);
        }
        let reaching_rule = ReachingRule {
            local,
            rule,
            stats,
            columns: window.columns_under(rule),
        };
        window.mark(&reaching_rule, &mut results, &mut marks);
    }

    CondWindow {
        active,
        masks: marks.masks,
        values,
    }
}

/// A list that is allocated once, though a filter hides how long it gets.
fn at_most<T>(count: usize, items: impl Iterator<Item = T>) -> Vec<T> {
    let mut list = Vec::with_capacity(count);
    list.extend(items);
    list
}

/// A rule that reaches the window.
struct ReachingRule<'a> {
    /// Its place among them.
    local: usize,
    rule: &'a FormatRule,
    /// What it read from its range.
    stats: Option<SharedStats>,
    /// Those that it covers, each with its place in the window.
    columns: Vec<(usize, Col)>,
}

/// Where the rules hold.
struct Marks {
    /// As [`CondWindow::masks`].
    masks: Vec<u32>,
    words: usize,
    column_count: usize,
    /// The cells whose later rules no longer count. Empty as long as no rule stops others.
    stopped: Vec<bool>,
}

impl Marks {
    fn is_stopped(&self, slot: usize) -> bool {
        self.stopped.get(slot) == Some(&true)
    }

    fn set(&mut self, slot: usize, reaching: &ReachingRule<'_>) {
        let word = reaching.local.div_euclid(MASK_BITS);
        self.masks[slot * self.words + word] |= 1 << (reaching.local % MASK_BITS);
        if reaching.rule.stops_others {
            self.stopped[slot] = true;
        }
    }
}

struct ShownWindow<'a> {
    store: &'a CellStore,
    sheet: SheetHandle,
    cells: &'a WindowCells,
    /// Each with its place in the window.
    rows: Vec<(usize, Row)>,
    columns: Vec<(usize, Col)>,
}

impl ShownWindow<'_> {
    fn columns_under(&self, rule: &FormatRule) -> Vec<(usize, Col)> {
        let own = rule.bounds.lines(Axis::Column);
        let all = self.columns.iter().copied();
        at_most(
            self.columns.len(),
            all.filter(|(_, column)| own.contains(column.index())),
        )
    }

    /// Rule by rule, so that the inner loop has little left to do but the test.
    fn mark(&self, reaching: &ReachingRule<'_>, results: &mut FormulaResults, marks: &mut Marks) {
        let own_rows = reaching.rule.bounds.lines(Axis::Row);
        for &(row_index, row) in &self.rows {
            if own_rows.contains(row.index()) {
                self.mark_row((row_index, row), reaching, results, marks);
            }
        }
    }

    /// It runs for every cell and rule of the window.
    #[inline]
    fn mark_row(
        &self,
        (row_index, row): (usize, Row),
        reaching: &ReachingRule<'_>,
        results: &mut FormulaResults,
        marks: &mut Marks,
    ) {
        let ReachingRule {
            rule,
            stats,
            columns,
            ..
        } = reaching;
        let has_gaps = rule.areas.len() > 1;
        let mut known_in_row = None;

        for &(column_index, column) in columns {
            let target = CellPos { row, col: column };
            let slot = row_index * marks.column_count + column_index;
            if marks.is_stopped(slot) || (has_gaps && !rule.covers(target)) {
                continue;
            }

            let shown = ShownCell {
                store: self.store,
                sheet: self.sheet,
                cells: self.cells,
                slot,
                kind: self.cells.kind(slot),
                target,
            };
            let holds =
                known_in_row.unwrap_or_else(|| shown.passes(rule, stats.as_deref(), results));
            if rule.is_same_across_row {
                known_in_row = Some(holds);
            }
            if holds {
                marks.set(slot, reaching);
            }
        }
    }
}

/// A cell of the window that rules are tested on.
struct ShownCell<'a> {
    store: &'a CellStore,
    sheet: SheetHandle,
    cells: &'a WindowCells,
    slot: usize,
    kind: u8,
    target: CellPos,
}

impl ShownCell<'_> {
    #[inline]
    fn passes(
        &self,
        rule: &FormatRule,
        stats: Option<&RangeStats>,
        results: &mut FormulaResults,
    ) -> bool {
        let is_number = self.kind == KIND_NUMBER;
        let range = || stats.expect("`RangeStats::read` reads the range of this rule");
        let counts = |is_met: fn(Occurrences) -> bool| {
            let value = self.counted_value();
            value.is_some_and(|own| is_met(range().occurrences_of(&own)))
        };

        match &rule.test {
            Test::CellValue(constants) => constants.pass(|op, value| self.compares(op, value)),
            Test::Contains(searched) => self.contains(searched),
            Test::Top(_) | Test::Average(_) => {
                is_number && range().number_holds(self.cells.number(self.slot))
            }
            Test::Duplicate => counts(|found| found.count > 1),
            Test::Unique => counts(|found| found.count == 1 && found.is_final),
            Test::Scale(_) => is_number,
            Test::Formula(formula) => {
                let covered = CoveredCell::new(indexes(self.target), indexes(rule.first_cell));
                formula.holds(self.store, self.sheet, covered, results)
            }
        }
    }

    /// In its value, not in what the cell shows: a date is its number.
    fn contains(&self, searched: &SearchedText) -> bool {
        let is_in = |text: &str| searched.find_in(text, 0).is_some();
        let number = self.cells.number(self.slot);
        match self.kind {
            KIND_STRING => self.text().is_some_and(is_in),
            KIND_NUMBER => {
                text_from_value(&Value::Number(number)).is_ok_and(|written| is_in(&written))
            }
            KIND_BOOL => is_in(boolean_text(number != 0.0)),
            KIND_ERROR => false,
            _ => is_in(""),
        }
    }

    /// `None` for a blank cell, which is neither a duplicate nor unique.
    fn counted_value(&self) -> Option<Value> {
        let number = self.cells.number(self.slot);
        match self.kind {
            KIND_STRING | KIND_ERROR => {
                let text = self.text().map(|text| Value::Text(text.into()));
                text.or_else(|| self.error().map(Value::Error))
            }
            KIND_NUMBER => Some(Value::Number(number)),
            KIND_BOOL => Some(Value::Bool(number != 0.0)),
            _ => None,
        }
    }

    /// The window has only the text of an error, so it's read from the sheet.
    fn error(&self) -> Option<FormulaError> {
        let (row, column) = indexes(self.target);
        let own = self.store.shown_value(
            self.sheet.raw(),
            usize_from_u32(row),
            usize_from_u32(column),
        );
        if let BlockCell::Error(error) = own {
            Some(error)
        } else {
            None
        }
    }

    /// `None` for an error too, though its cell has the kind of a text.
    #[inline]
    fn text(&self) -> Option<&str> {
        if self.kind == KIND_STRING {
            self.store.strings.get(self.cells.pool_string_id(self.slot))
        } else {
            None
        }
    }

    /// As the operators of a formula compare; `None` for an error. A text is compared where it
    /// is stored, because this runs for every cell of the window.
    #[inline]
    fn compares(&self, op: CmpOp, constant: &Value) -> Option<bool> {
        let number = || self.cells.number(self.slot);
        let own = match (self.kind, constant) {
            (KIND_ERROR, _) => return None,
            (KIND_STRING, Value::Text(other)) => {
                return self
                    .text()
                    .map(|text| ordering_passes(op, compare_texts(text, other)));
            }
            // Numbers come before texts, and texts before logical values.
            (KIND_STRING, Value::Blank | Value::Number(_)) => {
                return self.text().map(|_| ordering_passes(op, Ordering::Greater));
            }
            (KIND_STRING, Value::Bool(_) | Value::Error(_)) => {
                return self.text().map(|_| ordering_passes(op, Ordering::Less));
            }
            (KIND_NUMBER, Value::Text(_)) => return Some(ordering_passes(op, Ordering::Less)),
            (KIND_NUMBER, _) => Value::Number(number()),
            (KIND_BOOL, _) => Value::Bool(number() != 0.0),
            _ => Value::Blank,
        };

        let ordering = compare_operands(&own, constant).ok()?;
        Some(ordering_passes(op, ordering))
    }
}

const fn indexes(cell: CellPos) -> (u32, u32) {
    (cell.row.index(), cell.col.index())
}

/// What a rule that reads its whole range read from it.
pub(super) enum RangeStats {
    /// A Top/Bottom or Average rule: numbers past `bound` hold (below it
    /// with `low`), and the bound itself with `or_equal`.
    Bound {
        bound: f64,
        low: bool,
        or_equal: bool,
    },
    /// What a Duplicate or Unique rule counts among.
    Counts {
        values: CountedValues,
        is_loaded: bool,
    },
    /// A scale: each threshold's value, NaN when the range has no number.
    Thresholds(Vec<f64>),
}

/// How often a value is in the range of a rule.
#[derive(Clone, Copy)]
struct Occurrences {
    count: u32,
    /// Cells that aren't loaded can have it, too.
    is_final: bool,
}

impl RangeStats {
    /// What `rule` reads from its range; none for a rule that tests only
    /// its own cell.
    pub(super) fn read(
        store: &CellStore,
        sheet: SheetHandle,
        rule: &FormatRule,
        results: &mut FormulaResults,
    ) -> Option<Self> {
        Some(match &rule.test {
            Test::Top(top) => Self::Bound {
                bound: top_bound(&mut range_numbers(store, sheet, rule), *top),
                low: top.takes_least,
                or_equal: true,
            },
            Test::Average(average) => Self::Bound {
                bound: average_bound(&range_numbers(store, sheet, rule), average),
                low: average.is_below,
                or_equal: average.includes_average,
            },
            Test::Duplicate | Test::Unique => counted_values(store, sheet, rule),
            Test::Scale(points) => {
                Self::Thresholds(scale_thresholds(store, sheet, rule, points, results))
            }
            Test::CellValue(_) | Test::Contains(_) | Test::Formula(_) => return None,
        })
    }

    /// Whether `number` passes a Top/Bottom or Average bound.
    fn number_holds(&self, number: f64) -> bool {
        match self {
            Self::Bound {
                bound,
                low,
                or_equal,
            } => {
                let past = if *low {
                    number < *bound
                } else {
                    number > *bound
                };
                past || (*or_equal && number == *bound)
            }
            Self::Counts { .. } | Self::Thresholds(_) => false,
        }
    }

    /// What a Duplicate or Unique rule finds of `value` in its range.
    fn occurrences_of(&self, value: &Value) -> Occurrences {
        let (count, is_final) = match self {
            Self::Counts { values, is_loaded } => (values.count_equal_to(value), *is_loaded),
            Self::Bound { .. } | Self::Thresholds(_) => (0, true),
        };
        Occurrences { count, is_final }
    }
}

fn counted_values(store: &CellStore, sheet: SheetHandle, rule: &FormatRule) -> RangeStats {
    let mut found = FoundValues::default();
    let mut is_loaded = true;
    let mut visited_count = 0_u64;
    visit_rule_values(store, sheet, rule, &mut |value| {
        visited_count += 1;
        match value {
            Shown::Number(number) => found.numbers.push(number),
            Shown::Logical(logical) => found.logicals.push(logical),
            Shown::Text(text) => found.add_text(text),
            Shown::NotLoaded | Shown::Error(FormulaError::Loading | FormulaError::Busy) => {
                is_loaded = false;
            }
            Shown::Error(error) => found.add_error(error),
        }
    });

    // The cells that the sheet doesn't store are blank, too.
    let cell_count: u64 = rule
        .areas
        .iter()
        .map(|area| {
            let length = |axis| {
                let own = area.lines(axis);
                u64::from(own.last() - own.first() + 1)
            };
            length(Axis::Row) * length(Axis::Column)
        })
        .sum();
    found.has_blank = visited_count < cell_count;
    RangeStats::Counts {
        values: CountedValues::new(found),
        is_loaded,
    }
}

/// The value a range cell shows, as range statistics read it.
pub(super) enum Shown<'a> {
    Number(f64),
    Text(&'a str),
    Logical(bool),
    Error(FormulaError),
    NotLoaded,
}

/// Calls `visit` for each cell of `rule`'s range that the sheet stores and
/// that isn't blank. The visitor is dynamic, so the range walk is compiled
/// once for every rule.
pub(super) fn visit_rule_values<'a>(
    store: &'a CellStore,
    sheet: SheetHandle,
    rule: &FormatRule,
    visit: &mut dyn FnMut(Shown<'a>),
) {
    let Some(data) = store.sheets.get(sheet.index()) else {
        return;
    };
    for area in &rule.areas {
        let lines = |axis, count: usize| {
            let own = area.lines(axis);
            usize_from_u32(own.first())..(usize_from_u32(own.last()) + 1).min(count)
        };
        let rows = lines(Axis::Row, data.cells.row_count());
        let columns = lines(Axis::Column, data.cells.n_cols());
        visit_area_values(store, data, (rows, columns), visit);
    }
}

/// The numbers of `rule`'s range.
fn range_numbers(store: &CellStore, sheet: SheetHandle, rule: &FormatRule) -> Vec<f64> {
    let mut numbers = Vec::new();
    visit_rule_values(store, sheet, rule, &mut |value| {
        if let Shown::Number(number) = value {
            numbers.push(number);
        }
    });
    numbers
}

/// The last number that belongs to the top, counting at least one; NaN when there are no
/// numbers.
fn top_bound(numbers: &mut [f64], top: TopCondition) -> f64 {
    let count = numbers.len();
    if count == 0 {
        return f64::NAN;
    }

    let asked = top.count().get();
    let wanted = if top.is_percent() {
        (count as f64 * f64::from(asked) / 100.0).floor() as usize
    } else {
        usize::from(asked)
    };
    let nth = wanted.clamp(1, count) - 1;
    let index = if top.takes_least {
        nth
    } else {
        count - 1 - nth
    };
    let (_, bound, _) = numbers.select_nth_unstable_by(index, f64::total_cmp);
    *bound
}

/// The mean of `numbers`, or so many sample standard deviations away from it; NaN when there
/// is no number, or when a standard deviation is asked of one number, where Excel's STDEV
/// gives `#DIV/0!`.
fn average_bound(numbers: &[f64], average: &AverageCondition) -> f64 {
    let count = numbers.len() as f64;
    let mean = numbers.iter().sum::<f64>() / count;
    let Some(deviations) = average.deviations else {
        return mean;
    };

    let squares = numbers
        .iter()
        .map(|number| (number - mean) * (number - mean))
        .sum::<f64>();
    let distance = (squares / (count - 1.0)).sqrt() * f64::from(deviations.get());
    if average.is_below {
        mean - distance
    } else {
        mean + distance
    }
}

/// Each threshold of a scale resolved over its range's numbers, all NaN when the range has
/// none.
fn scale_thresholds(
    store: &CellStore,
    sheet: SheetHandle,
    rule: &FormatRule,
    points: &[ScalePoint],
    results: &mut FormulaResults,
) -> Vec<f64> {
    let mut numbers = range_numbers(store, sheet, rule);
    if numbers.is_empty() {
        return vec![f64::NAN; points.len()];
    }

    let low = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let high = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut value_of = |value: &PointValue| match value {
        PointValue::Number(number) => *number,
        PointValue::Formula(formula) => {
            results.clear();
            let place = ConditionalPlace {
                sheet,
                target: (rule.first_cell.row.index(), rule.first_cell.col.index()),
                shift: (0, 0),
            };
            match store.eval_conditional_ast(formula, place, results) {
                Value::Number(number) => number,
                Value::Bool(_) | Value::Text(_) | Value::Blank | Value::Error(_) => f64::NAN,
            }
        }
    };

    points
        .iter()
        .map(|point| match point {
            ScalePoint::End(RangeEnd::Least) => low,
            ScalePoint::End(RangeEnd::Greatest) => high,
            ScalePoint::End(RangeEnd::LeastOrZero) => low.min(0.0),
            ScalePoint::End(RangeEnd::GreatestOrZero) => high.max(0.0),
            ScalePoint::Value(value) => value_of(value),
            ScalePoint::Percent(percent) => low + (high - low) * value_of(percent) / 100.0,
            ScalePoint::Percentile(percent) => {
                let share = (value_of(percent) / 100.0).clamp(0.0, 1.0);
                percentile(&mut numbers, share).unwrap_or(f64::NAN)
            }
        })
        .collect()
}
