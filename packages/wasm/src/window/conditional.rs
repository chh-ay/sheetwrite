//! A window's conditional formats: which rules read it, the cells each rule
//! marks, and the range statistics and value counts the rules compare with.

use super::*;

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
    sheet_index: usize,
    rows: &WindowRows<F>,
    cols: &[u32],
    cells: &WindowCells,
) -> CondWindow {
    let n_rows = cells.n_rows;
    let rules = store.conditional_rules.for_sheet(sheet_index);
    if rules.is_empty() || n_rows == 0 || cols.is_empty() {
        return CondWindow::default();
    }

    let first_col = cols.iter().copied().min().unwrap_or_default();
    let last_col = cols.iter().copied().max().unwrap_or_default();
    let mut evaluation = WindowRules {
        store,
        sheet: sheet_index,
        cells,
        rules: Vec::new(),
        results: FormulaResults::default(),
        row_holds: Vec::new(),
    };
    let mut active = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        if rule.r0 <= rows.last
            && rule.r1 >= rows.first
            && rule.c0 <= last_col
            && rule.c1 >= first_col
        {
            active.push(index as u32);
            evaluation.add(rule);
        }
    }
    if active.is_empty() {
        return CondWindow::default();
    }

    let words = active.len().div_ceil(MASK_BITS);
    let n_cols = cols.len();
    let mut masks = vec![0u32; n_rows * n_cols * words];
    for (ri, row_masks) in masks.chunks_exact_mut(n_cols * words).enumerate() {
        let data_row = (rows.at)(ri);
        evaluation.row_holds.fill(None);
        for (cj, (&col, cell_masks)) in cols
            .iter()
            .zip(row_masks.chunks_exact_mut(words))
            .enumerate()
        {
            evaluation.mark_cell(ri * n_cols + cj, (data_row, col), cell_masks);
        }
    }
    CondWindow {
        active,
        masks,
        values: evaluation.into_values(),
    }
}

/// The rules that reach one window, each with what it read from its range.
struct WindowRules<'a> {
    store: &'a CellStore,
    sheet: usize,
    cells: &'a WindowCells,
    rules: Vec<WindowRule<'a>>,
    results: FormulaResults,
    /// The current row's result of each rule that holds alike across it.
    row_holds: Vec<Option<bool>>,
}

impl<'a> WindowRules<'a> {
    fn add(&mut self, rule: &'a CondRule) {
        let stats = rule.range_stats(self.store, self.sheet, &mut self.results);
        self.rules.push((rule, stats));
        self.row_holds.push(None);
    }

    /// Sets in `masks` the bit of each rule that holds at window `slot`,
    /// which shows data cell `target`. One loop over the rules, with the
    /// fields borrowed once: it runs for every cell and rule of the window.
    fn mark_cell(&mut self, slot: usize, target: (u32, u32), masks: &mut [u32]) {
        let Self {
            store,
            sheet,
            cells,
            rules,
            results,
            row_holds,
        } = self;
        let (row, col) = target;
        let kind = cells.kind(slot);
        for (local, ((rule, stats), known)) in rules.iter().zip(row_holds.iter_mut()).enumerate() {
            if !rule.covers(target) {
                continue;
            }
            let (pred, anchor) = rule.pred_and_anchor();
            let hit = match pred {
                CondPred::Formula(formula) => {
                    let cell = CoveredCell {
                        target,
                        shift: (
                            i64::from(row) - i64::from(anchor.0),
                            i64::from(col) - i64::from(anchor.1),
                        ),
                    };
                    if rule.same_across_row {
                        *known.get_or_insert_with(|| formula.holds(store, *sheet, cell, results))
                    } else {
                        formula.holds(store, *sheet, cell, results)
                    }
                }
                CondPred::Top { .. } | CondPred::Average { .. } => {
                    kind == KIND_NUMBER
                        && stats
                            .as_deref()
                            .is_some_and(|read| read.number_holds(cells.number(slot)))
                }
                CondPred::Duplicate { unique } => {
                    let count = stats
                        .as_deref()
                        .map_or(0, |read| read.count_at(cells, slot, &store.strings));
                    if *unique {
                        count == 1
                    } else {
                        count > 1
                    }
                }
                CondPred::Scale(_) => kind == KIND_NUMBER,
                predicate @ (CondPred::GtNum(_)
                | CondPred::LtNum(_)
                | CondPred::EqNum(_)
                | CondPred::EqStr(_)
                | CondPred::EqEmpty
                | CondPred::Contains { .. }
                | CondPred::Areas(_)) => cond_pred_matches(
                    predicate,
                    kind,
                    cells.number(slot),
                    cell_text(
                        cells.pool_string_id(slot),
                        cells.local_string_id(slot),
                        &store.strings,
                        &cells.strings,
                    ),
                ),
            };
            if !hit {
                continue;
            }
            if let Some(word) = masks.get_mut(local / MASK_BITS) {
                *word |= 1 << (local % MASK_BITS);
            }
            if rule.stop_if_true {
                break;
            }
        }
    }

    /// The resolved thresholds of the scale rules, in rule order.
    fn into_values(self) -> Vec<f64> {
        let mut values = Vec::new();
        for (_, stats) in self.rules {
            if let Some(RangeStats::Thresholds(thresholds)) = stats.as_deref() {
                values.extend_from_slice(thresholds);
            }
        }
        values
    }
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
        sheet: usize,
        rule: &CondRule,
        results: &mut FormulaResults,
    ) -> Option<Self> {
        Some(match rule.pred_and_anchor().0 {
            CondPred::Top {
                rank,
                percent,
                bottom,
            } => Self::Bound {
                bound: top_bound(
                    &mut range_numbers(store, sheet, rule),
                    *rank,
                    *percent,
                    *bottom,
                ),
                low: *bottom,
                or_equal: true,
            },
            CondPred::Average {
                below,
                or_equal,
                std_devs,
            } => Self::Bound {
                bound: average_bound(&range_numbers(store, sheet, rule), *below, *std_devs),
                low: *below,
                or_equal: *or_equal,
            },
            CondPred::Duplicate { .. } => Self::Counts(ValueCounts::read(store, sheet, rule)),
            CondPred::Scale(points) => {
                Self::Thresholds(scale_thresholds(store, (sheet, rule), points, results))
            }
            CondPred::GtNum(_)
            | CondPred::LtNum(_)
            | CondPred::EqNum(_)
            | CondPred::EqStr(_)
            | CondPred::EqEmpty
            | CondPred::Contains { .. }
            | CondPred::Formula(_)
            | CondPred::Areas(_) => return None,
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
    fn read(store: &CellStore, sheet: usize, rule: &CondRule) -> Self {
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

/// A number's key for counting: its bits, with -0 counted as 0.
fn number_key(number: f64) -> u64 {
    if number == 0.0 {
        0
    } else {
        number.to_bits()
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
    sheet: usize,
    rule: &CondRule,
    visit: &mut dyn FnMut(Shown<'a>),
) {
    let Some(data) = store.sheets.get(sheet) else {
        return;
    };
    let single = [[rule.r0, rule.c0, rule.r1, rule.c1]];
    let areas: &[[u32; 4]] = if let CondPred::Areas(area_rule) = &rule.pred {
        &area_rule.areas
    } else {
        &single
    };
    for &[r0, c0, r1, c1] in areas {
        let rows = r0 as usize..(r1 as usize + 1).min(data.cells.row_count());
        let col_end = (c1 as usize + 1).min(data.cells.n_cols());
        visit_area_values(store, data, (rows, c0 as usize..col_end), visit);
    }
}
