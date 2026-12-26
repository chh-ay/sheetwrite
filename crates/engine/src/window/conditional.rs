//! A window's conditional formats: which rules read it, the cells each rule
//! marks, and the range statistics and value counts the rules compare with.

use std::cmp::Ordering;

use rustc_hash::FxHashMap;
use sheetwrite_base::{compare_texts, equal_texts, Axis, CellPos, Col, Row};
use sheetwrite_document::{AverageCondition, RangeEnd, TextCondition, TopCondition};

use super::rules::{FormatRule, PointValue, ScalePoint, SharedStats, Test};
use super::*;
use crate::calc::CmpOp;
use crate::convert::usize_from_u32;
use crate::eval::{compare_operands, ordering_passes};
use crate::sorting::number_key;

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
    if n_rows == 0 || columns.is_empty() {
        return CondWindow::default();
    }
    let Some(rules) = store.rules_of(sheet_index) else {
        return CondWindow::default();
    };

    let first_col = columns.iter().copied().min().unwrap_or_default();
    let last_col = columns.iter().copied().max().unwrap_or_default();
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
        let count = || {
            stats.map_or(0, |read| {
                read.count_at(self.cells, self.slot, &self.store.strings)
            })
        };

        match &rule.test {
            Test::CellValue(constants) => constants.pass(|op, value| self.compares(op, value)),
            Test::Contains(condition) => self.text().is_some_and(|text| contains(text, condition)),
            Test::Top(_) | Test::Average(_) => {
                is_number
                    && stats.is_some_and(|read| read.number_holds(self.cells.number(self.slot)))
            }
            Test::Duplicate => count() > 1,
            Test::Unique => count() == 1,
            Test::Scale(_) => is_number,
            Test::Formula(formula) => {
                let covered = CoveredCell::new(indexes(self.target), indexes(rule.first_cell));
                formula.holds(self.store, self.sheet, covered, results)
            }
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
                return self.text().map(|text| text_passes(op, text, other));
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

/// Whether two texts are equal is found without their order.
fn text_passes(op: CmpOp, text: &str, other: &str) -> bool {
    match op {
        CmpOp::Eq => equal_texts(text, other),
        CmpOp::Ne => !equal_texts(text, other),
        CmpOp::Lt | CmpOp::Gt | CmpOp::Le | CmpOp::Ge => {
            ordering_passes(op, compare_texts(text, other))
        }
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
    /// A Duplicate rule: how often each value occurs.
    Counts(ValueCounts),
    /// A scale: each threshold's value, NaN when the range has no number.
    Thresholds(Vec<f64>),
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
            Test::Duplicate | Test::Unique => Self::Counts(ValueCounts::read(store, sheet, rule)),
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
            Self::Counts(_) | Self::Thresholds(_) => false,
        }
    }

    /// How often the value at window `slot` occurs in a Duplicate rule's range.
    fn count_at(&self, cells: &WindowCells, slot: usize, strings: &StringStorage) -> u32 {
        match self {
            Self::Counts(counts) => counts.of(cells, slot, strings),
            Self::Bound { .. } | Self::Thresholds(_) => 0,
        }
    }
}

/// How often each value occurs in a range: numbers by value, text without
/// regard to case, as Excel's Duplicate Values compares them. The map types
/// are ones the engine already has, so they add no code.
#[derive(Default)]
pub(super) struct ValueCounts {
    numbers: FxHashMap<u64, u32>,
    texts: FxHashMap<String, usize>,
    /// FALSE, then TRUE.
    logicals: [u32; 2],
}

impl ValueCounts {
    fn read(store: &CellStore, sheet: SheetHandle, rule: &FormatRule) -> Self {
        let mut counts = Self::default();
        visit_rule_values(store, sheet, rule, &mut |value| match value {
            Shown::Number(number) => *counts.numbers.entry(number_key(number)).or_default() += 1,
            Shown::Text(text) => *counts.texts.entry(text.to_lowercase()).or_default() += 1,
            Shown::Logical(logical) => {
                if let Some(count) = counts.logicals.get_mut(usize::from(logical)) {
                    *count += 1;
                }
            }
        });
        counts
    }

    /// How often the value at window `slot` occurs.
    fn of(&self, cells: &WindowCells, slot: usize, strings: &StringStorage) -> u32 {
        match cells.kind(slot) {
            KIND_NUMBER => self.numbers.get(&number_key(cells.number(slot))).copied(),
            KIND_BOOL => self
                .logicals
                .get(usize::from(cells.number(slot) != 0.0))
                .copied(),
            KIND_STRING => strings
                .get(cells.pool_string_id(slot))
                .and_then(|text| self.texts.get(&text.to_lowercase()))
                .map(|&count| u32::try_from(count).unwrap_or(u32::MAX)),
            _ => None,
        }
        .unwrap_or_default()
    }
}

/// The value a range cell shows, as range statistics read it.
pub(super) enum Shown<'a> {
    Number(f64),
    Text(&'a str),
    Logical(bool),
}

/// Calls `visit` with the value of each loaded cell of `rule`'s range,
/// clipped to the sheet, that holds a number, text or a logical value;
/// blanks and errors are left out, as Excel's rules leave them out. The
/// visitor is dynamic, so the range walk is compiled once for every rule.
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

fn contains(shown: &str, condition: &TextCondition) -> bool {
    let needle = TextNeedle {
        text: &condition.text,
        case_insensitive: !condition.matches_case,
        whole_cell: false,
    };
    !condition.text.is_empty() && needle.matches(shown)
}
