//! Bulk render-window assembly: one boundary crossing per visible window,
//! including the conditional-format rules evaluated against it.

use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

use crate::eval::statistics::percentile;
use crate::eval::ConditionalPlace;
use crate::formula_slots::{FormulaResults, FormulaStore};
use wasm_bindgen::prelude::*;

use crate::calc::{relative_reach, translate_relative_refs, Ast, Func, SHEET_COLS, SHEET_ROWS};
use crate::cells::{payload_num, payload_str_id, values_changed, values_revision};
use crate::memory::{MemoryOwnerStats, StoreMemoryStats, SHEET_INDEXES_METADATA};
use crate::query::matches_needle;
use crate::sheet::{formula_error_with_entry, SheetData};
use crate::store::CellStore;
use crate::types::{
    cell_key, FormulaError, StringStorage, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
    KIND_NUMBER, KIND_STRING, NO_STRING,
};

/// Global style id of a cell with no style of its own.
const NO_STYLE_ID: u32 = 0;

/// One conditional-format predicate, mirroring the host's rule kinds. String
/// needles for case-insensitive `Contains` are pre-lowercased at rule-set time;
/// formula ASTs are parsed once, written for the rule range's top-left cell,
/// and read at every other covered cell with that cell's distance from it.
/// The host sends Excel's cell-value, text, blank, error and date rules as
/// the formulas Excel defines them by. Top, average, duplicate and scale
/// rules read their whole range once per revision of the sheet's cells
/// ([`RangeStats`], [`CondRule::range_stats`]).
enum CondPred {
    GtNum(f64),
    LtNum(f64),
    EqNum(f64),
    EqStr(String),
    EqEmpty,
    Contains {
        needle: String,
        match_case: bool,
    },
    Formula(FormulaRule),
    /// Excel's Top/Bottom rule: numbers among the `rank` highest (lowest
    /// with `bottom`), or among `rank` percent of the range's numbers.
    Top {
        rank: f64,
        percent: bool,
        bottom: bool,
    },
    /// Excel's Above/Below Average rule, `std_devs` sample standard
    /// deviations away from the mean of the range's numbers.
    Average {
        below: bool,
        or_equal: bool,
        std_devs: f64,
    },
    /// Excel's Duplicate Values rule, or Unique Values with `unique`.
    Duplicate {
        unique: bool,
    },
    /// A colour scale, data bar or icon set. It holds at every number cell;
    /// the host draws it from the thresholds each window resolves.
    Scale(Vec<Threshold>),
    /// A rule over several areas ([`AreaRule`]).
    Areas(Box<AreaRule>),
}

/// A rule over several areas, as Excel's `sqref` lists them. Its predicate
/// is written for the first area's top-left cell and holds in every area;
/// a rule that reads its range reads all its areas together. The rule's own
/// rectangle is the areas' bounding box. Boxed, so a rule over one area,
/// the usual one, takes no more memory for it.
struct AreaRule {
    areas: Box<[[u32; 4]]>,
    pred: CondPred,
}

/// One point of a colour scale, data bar or icon set: where it sits among
/// the numbers of the rule's range.
struct Threshold {
    kind: u8,
    value: f64,
    /// The formula that gives `value`, read at the rule range's top-left cell.
    formula: Option<Ast>,
}

// Threshold kinds, as `CONDITIONAL_THRESHOLD_*` in
// packages/core/src/store/wire-tags.ts. Kind 4 (a number) and kind 7 (a
// formula) are `value` itself.
const THRESHOLD_MIN: u8 = 0;
const THRESHOLD_MAX: u8 = 1;
const THRESHOLD_AUTO_MIN: u8 = 2;
const THRESHOLD_AUTO_MAX: u8 = 3;
const THRESHOLD_PERCENT: u8 = 5;
const THRESHOLD_PERCENTILE: u8 = 6;

// Rule flag bits, as the `CONDITIONAL_*` flags in wire-tags.ts.
const FLAG_MATCH_CASE: u8 = 1;
const FLAG_STOP_IF_TRUE: u8 = 2;
const FLAG_PERCENT: u8 = 4;
/// Bottom for a Top rule, below for an Average rule.
const FLAG_LOW: u8 = 8;
const FLAG_OR_EQUAL: u8 = 16;
const FLAG_UNIQUE: u8 = 32;

/// Longest formula source a rule parses; a longer one never holds.
const MAX_CONDITIONAL_FORMULA_BYTES: usize = 8_192;

/// Matches of one window are reported as one bit per rule, in words of this
/// many bits.
const MASK_BITS: usize = 32;

/// A formula rule's parsed expression, written for the rule range's top-left
/// cell, and its [`relative_reach`]: how far its references can move before
/// one leaves the sheet.
struct FormulaRule {
    ast: Ast,
    reach: (u32, u32),
}

/// Whether `ast` has one value at every cell of a row: no reference moves
/// with the column, and nothing reads the column of the cell it is read for
/// or draws a random number for each cell. Defined names, table
/// references, and custom and LAMBDA calls count as varying, since their
/// content is not read here.
fn same_across_row(ast: &Ast) -> bool {
    match ast {
        Ast::Cell(.., flags) | Ast::AbsCell(.., flags) => flags.col_abs(),
        Ast::SheetCell(reference) => reference.flags.col_abs(),
        Ast::Range(.., flags) | Ast::AbsRange(.., flags) => {
            flags.start.col_abs() && flags.end.col_abs()
        }
        Ast::SheetRange(reference) => {
            reference.flags.start.col_abs() && reference.flags.end.col_abs()
        }
        Ast::SheetSpan(span) => span.flags.start.col_abs() && span.flags.end.col_abs(),
        Ast::Func(
            Func::Column | Func::Cell | Func::Indirect | Func::Rand | Func::RandBetween,
            ..,
        ) => false,
        Ast::Func(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::LetSlot { .. } => !ast.any_child(&mut |child| !same_across_row(child)),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::InvalidRef
        | Ast::LetName { .. }
        | Ast::Array(_) => true,
        Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::UnknownFunc(_) => false,
        #[cfg(feature = "analysis")]
        Ast::Lambda(_) | Ast::Parameter { .. } | Ast::RegexPattern(_) => false,
    }
}

/// A cell a rule covers, and its distance in rows and columns from the cell
/// the rule's formula is written for: negative in an area above or left of
/// a rule's first area.
#[derive(Clone, Copy)]
struct CoveredCell {
    target: (u32, u32),
    shift: (i64, i64),
}

impl FormulaRule {
    /// Whether the formula holds at `cell`. The expression is read in place
    /// with the cell's shift. Where the shift would move a reference out of
    /// the sheet or is negative, or the formula reads a defined name holding
    /// a relative reference, a translated copy keeps the result of placing
    /// the formula at the cell: `#REF!` for the moved reference, the name
    /// where it was.
    fn holds(
        &self,
        store: &CellStore,
        sheet: usize,
        cell: CoveredCell,
        results: &mut FormulaResults,
    ) -> bool {
        let CoveredCell { target, shift } = cell;
        results.clear();
        let in_place = match (u32::try_from(shift.0), u32::try_from(shift.1)) {
            (Ok(rows), Ok(cols))
                if rows.saturating_add(self.reach.0) <= SHEET_ROWS
                    && cols.saturating_add(self.reach.1) <= SHEET_COLS =>
            {
                Some((rows, cols))
            }
            (Ok(_) | Err(_), Ok(_) | Err(_)) => None,
        };
        let result = if let Some(offset) = in_place {
            let place = ConditionalPlace {
                sheet,
                target,
                shift: offset,
            };
            store.eval_conditional_ast(&self.ast, place, results)
        } else {
            let translated = translated_formula(&self.ast, shift);
            let place = ConditionalPlace {
                sheet,
                target,
                shift: (0, 0),
            };
            store.eval_conditional_ast(&translated, place, results)
        };
        match result {
            Value::Bool(holds) => holds,
            Value::Number(number) => number != 0.0,
            Value::Text(_) | Value::Blank | Value::Error(_) => false,
        }
    }
}

/// A copy of `ast` placed `shift` rows and columns further, for the rare
/// cell [`FormulaRule::holds`] cannot read in place.
#[cold]
#[inline(never)]
fn translated_formula(ast: &Ast, shift: (i64, i64)) -> Ast {
    let mut translated = ast.clone();
    translate_relative_refs(&mut translated, shift.0, shift.1);
    translated
}

/// One conditional-format rule: a normalized cell rectangle plus a predicate.
/// The window read reports per-cell matches as bitmasks over the rules that
/// reach the window, so the host merges styles only for matched cells;
/// predicates evaluate here, where the cell data lives.
struct CondRule {
    r0: u32,
    c0: u32,
    r1: u32,
    c1: u32,
    pred: CondPred,
    stop_if_true: bool,
    /// A formula rule that holds alike at every cell of a row
    /// ([`same_across_row`]), so a window reads it once per row. It sits in
    /// the rule's padding, so a rule takes no more memory for it.
    same_across_row: bool,
}

/// Range statistics shared by the windows read at one value revision.
type SharedStats = Rc<RangeStats>;
/// A rule that reaches a window, with what it read from its range.
type WindowRule<'a> = (&'a CondRule, Option<SharedStats>);
/// The value revision the cached statistics were read at, and each rule's,
/// by the rule's address.
type StatsCache = (u64, FxHashMap<usize, SharedStats>);

thread_local! {
    /// What rules read from their ranges at one value revision
    /// ([`crate::cells::values_revision`]). It holds entries only while rules
    /// that read their range are being drawn, and empties at the first read
    /// after any change, so a rule never meets a stale entry. A rule's
    /// address names it: a new rule takes an address only after rules
    /// change, which takes a new revision.
    static RANGE_STATS: RefCell<StatsCache> = RefCell::new((0, FxHashMap::default()));
}

impl CondRule {
    /// The rule's predicate, inside a rule over several areas, and the cell
    /// its formulas are written for: the top-left of its first area.
    fn pred_and_anchor(&self) -> Anchored<'_> {
        if let CondPred::Areas(rule) = &self.pred {
            let anchor = rule
                .areas
                .first()
                .map_or((self.r0, self.c0), |&[r0, c0, _, _]| (r0, c0));
            (&rule.pred, anchor)
        } else {
            (&self.pred, (self.r0, self.c0))
        }
    }

    /// Whether the rule covers `cell`, in one of its areas.
    fn covers(&self, (row, col): (u32, u32)) -> bool {
        if row < self.r0 || row > self.r1 || col < self.c0 || col > self.c1 {
            return false;
        }
        let CondPred::Areas(rule) = &self.pred else {
            return true;
        };
        rule.areas
            .iter()
            .any(|&[r0, c0, r1, c1]| row >= r0 && row <= r1 && col >= c0 && col <= c1)
    }

    /// What the rule reads from its whole range; none for a rule that reads
    /// only its own cell. Windows read while nothing changes (scrolling)
    /// share one read ([`RANGE_STATS`]). A scale with a formula threshold
    /// reads other cells too, so it reads again for each window.
    fn range_stats(
        &self,
        store: &CellStore,
        sheet: usize,
        results: &mut FormulaResults,
    ) -> Option<SharedStats> {
        let reads_only_its_range = if let CondPred::Scale(points) = self.pred_and_anchor().0 {
            points.iter().all(|point| point.formula.is_none())
        } else {
            true
        };
        if !reads_only_its_range {
            return RangeStats::read(store, sheet, self, results).map(Rc::new);
        }
        let key = std::ptr::from_ref(self) as usize;
        let revision = values_revision();
        RANGE_STATS.with_borrow_mut(|(read_at, cache)| {
            if *read_at != revision {
                *read_at = revision;
                cache.clear();
                cache.shrink_to_fit();
            }
            if let Some(stats) = cache.get(&key) {
                return Some(Rc::clone(stats));
            }
            let stats = Rc::new(RangeStats::read(store, sheet, self, results)?);
            cache.insert(key, Rc::clone(&stats));
            Some(stats)
        })
    }
}

/// Parsed conditional-format rules per sheet handle, synced from the host and
/// evaluated per window. Not transferred on memory release: the host re-sends
/// rules, and parsed ASTs would otherwise need their own codec.
#[derive(Default)]
pub(crate) struct ConditionalRules {
    by_sheet: FxHashMap<usize, Vec<CondRule>>,
}

impl ConditionalRules {
    fn for_sheet(&self, sheet: usize) -> &[CondRule] {
        self.by_sheet.get(&sheet).map_or(&[], Vec::as_slice)
    }

    /// Drops the rules of a removed sheet: its handle never renders again.
    pub(crate) fn remove_sheet(&mut self, sheet: usize) {
        self.by_sheet.remove(&sheet);
    }

    /// Whether a rule reads a formula, which may call SUBTOTAL or AGGREGATE.
    pub(crate) fn has_formula_rules(&self) -> bool {
        self.by_sheet
            .values()
            .flatten()
            .any(|rule| reads_formula(&rule.pred))
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let metadata = stats.owner_mut(SHEET_INDEXES_METADATA);
        metadata
            .add_hash_table::<usize, Vec<CondRule>>(self.by_sheet.len(), self.by_sheet.capacity());
        for rules in self.by_sheet.values() {
            metadata.add_vec::<CondRule>(rules.len(), rules.capacity());
            for rule in rules {
                add_pred_memory(metadata, &rule.pred);
            }
        }
    }
}

/// Whether `pred` reads a formula.
fn reads_formula(pred: &CondPred) -> bool {
    match pred {
        CondPred::Formula(_) => true,
        CondPred::Scale(points) => points.iter().any(|point| point.formula.is_some()),
        CondPred::Areas(rule) => reads_formula(&rule.pred),
        CondPred::GtNum(_)
        | CondPred::LtNum(_)
        | CondPred::EqNum(_)
        | CondPred::EqStr(_)
        | CondPred::EqEmpty
        | CondPred::Contains { .. }
        | CondPred::Top { .. }
        | CondPred::Average { .. }
        | CondPred::Duplicate { .. } => false,
    }
}

/// Counts what `pred` holds beyond the rule itself.
fn add_pred_memory(metadata: &mut MemoryOwnerStats, pred: &CondPred) {
    match pred {
        CondPred::EqStr(text) | CondPred::Contains { needle: text, .. } => {
            metadata.add_payload(text.len(), text.capacity());
        }
        CondPred::Scale(points) => metadata.add_vec::<Threshold>(points.len(), points.capacity()),
        CondPred::Areas(rule) => {
            let rule_bytes = std::mem::size_of::<AreaRule>();
            metadata.add_payload(rule_bytes, rule_bytes);
            metadata.add_vec::<[u32; 4]>(rule.areas.len(), rule.areas.len());
            add_pred_memory(metadata, &rule.pred);
        }
        CondPred::GtNum(_)
        | CondPred::LtNum(_)
        | CondPred::EqNum(_)
        | CondPred::EqEmpty
        | CondPred::Formula(_)
        | CondPred::Top { .. }
        | CondPred::Average { .. }
        | CondPred::Duplicate { .. } => {}
    }
}

/// The threshold input of `setConditionalRules`, read in rule order.
struct ThresholdInput<'a> {
    /// For each scale rule: its threshold count, then a kind and a value per threshold.
    nums: std::slice::Iter<'a, f64>,
    /// One formula source per threshold, empty where the value is a number.
    formulas: std::vec::IntoIter<String>,
}

impl ThresholdInput<'_> {
    /// The next scale rule's thresholds; formulas are parsed for `sheet`.
    fn next_scale(&mut self, store: &CellStore, sheet: usize) -> Vec<Threshold> {
        let count = self.nums.next().copied().unwrap_or_default() as usize;
        let mut points = Vec::with_capacity(count.min(self.nums.len() / 2));
        for _ in 0..count {
            let (Some(&kind), Some(&value)) = (self.nums.next(), self.nums.next()) else {
                break;
            };
            let source = self.formulas.next().unwrap_or_default();
            let formula = (!source.is_empty())
                .then(|| conditional_formula(store, &source, sheet).unwrap_or(Ast::InvalidRef));
            points.push(Threshold {
                kind: kind as u8,
                value,
                formula,
            });
        }
        points
    }
}

/// `source` parsed for `sheet` at A1; `None` when it is too long or does not parse.
fn conditional_formula(store: &CellStore, source: &str, sheet: usize) -> Option<Ast> {
    (source.len() <= MAX_CONDITIONAL_FORMULA_BYTES)
        .then(|| store.parse_formula_entry(source, sheet as u32, 0, 0).ast)
        .flatten()
}

/// The predicate of rule kind `kind` with its operands; `None` for an
/// unknown kind, which the rule set skips.
fn cond_pred(
    store: &CellStore,
    sheet: usize,
    (kind, flag): (u8, u8),
    (num, text): (f64, String),
    thresholds: &mut ThresholdInput<'_>,
) -> Option<CondPred> {
    let match_case = flag & FLAG_MATCH_CASE != 0;
    Some(match kind {
        0 => CondPred::GtNum(num),
        1 => CondPred::LtNum(num),
        2 => CondPred::EqNum(num),
        3 => CondPred::EqStr(text),
        4 => CondPred::EqEmpty,
        5 => CondPred::Contains {
            needle: if match_case {
                text
            } else {
                text.to_lowercase()
            },
            match_case,
        },
        6 => {
            let ast = conditional_formula(store, &text, sheet).unwrap_or(Ast::InvalidRef);
            let reach = relative_reach(&ast);
            CondPred::Formula(FormulaRule { ast, reach })
        }
        7 => CondPred::Top {
            rank: num,
            percent: flag & FLAG_PERCENT != 0,
            bottom: flag & FLAG_LOW != 0,
        },
        8 => CondPred::Average {
            below: flag & FLAG_LOW != 0,
            or_equal: flag & FLAG_OR_EQUAL != 0,
            std_devs: num,
        },
        9 => CondPred::Duplicate {
            unique: flag & FLAG_UNIQUE != 0,
        },
        10 => CondPred::Scale(thresholds.next_scale(store, sheet)),
        _ => return None,
    })
}

#[wasm_bindgen]
impl CellStore {
    /// Replace a sheet's conditional-format rules. Packed columnar encoding,
    /// one entry per rule: `kinds` 0 gt / 1 lt / 2 eqNum / 3 eqStr / 4 eqEmpty /
    /// 5 contains / 6 boolean formula / 7 top or bottom / 8 above or below
    /// average / 9 duplicate or unique / 10 colour scale, data bar or icon
    /// set; `bounds` = normalized `[r0, c0, r1, c1]` per rule; `nums` carries
    /// the numeric operand (the rank of a top rule, the standard deviations
    /// of an average rule); `strs` the text/formula operand; `flags` bit 0 =
    /// match-case for `contains`, bit 1 = stop-if-true, bit 2 = percent,
    /// bit 3 = bottom or below, bit 4 = or equal, bit 5 = unique.
    /// `thresholds` holds, for each kind-10 rule in order, its threshold
    /// count and then a kind and a value per threshold (see the
    /// `THRESHOLD_*` kinds); `threshold_formulas` has one source per
    /// threshold, empty where the value is a number. `areas` holds, for
    /// every rule in order, its area count and then `[r0, c0, r1, c1]` per
    /// area: 0 for a rule over its `bounds` alone; for a rule over several
    /// areas (Excel's `sqref`), `bounds` is their bounding box and the first
    /// area's top-left is the cell its formulas are written for.
    ///
    /// Formula strings are parsed once here, never once per visible cell.
    /// Rules of unknown kind are left out. A formula over
    /// `MAX_CONDITIONAL_FORMULA_BYTES`, or one with a syntax error, reads as
    /// `#REF!`, so its rule is never true.
    #[wasm_bindgen(js_name = setConditionalRules)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rules as flat typed arrays, without building an object per rule"
    )]
    pub fn set_conditional_rules(
        &mut self,
        sheet: usize,
        kinds: &[u8],
        bounds: &[u32],
        nums: &[f64],
        strs: Vec<String>,
        flags: &[u8],
        thresholds: &[f64],
        threshold_formulas: Vec<String>,
        areas: &[u32],
    ) {
        if self.sheets.get(sheet).is_none() {
            return;
        }

        let mut threshold_input = ThresholdInput {
            nums: thresholds.iter(),
            formulas: threshold_formulas.into_iter(),
        };
        let mut area_input = areas.iter().copied();
        let mut rules: Vec<CondRule> = Vec::with_capacity(kinds.len());
        for (i, ((&kind, text), &[r0, c0, r1, c1])) in kinds
            .iter()
            .zip(strs)
            .zip(bounds.as_chunks::<4>().0)
            .enumerate()
        {
            let num = nums.get(i).copied().unwrap_or_default();
            let flag = flags.get(i).copied().unwrap_or_default();
            let rule_areas = next_areas(&mut area_input);
            let Some(parsed) =
                cond_pred(self, sheet, (kind, flag), (num, text), &mut threshold_input)
            else {
                continue;
            };

            let row_invariant = if let CondPred::Formula(formula) = &parsed {
                same_across_row(&formula.ast)
            } else {
                false
            };
            let pred = if rule_areas.is_empty() {
                parsed
            } else {
                CondPred::Areas(Box::new(AreaRule {
                    areas: rule_areas,
                    pred: parsed,
                }))
            };
            rules.push(CondRule {
                r0,
                c0,
                r1,
                c1,
                pred,
                stop_if_true: flag & FLAG_STOP_IF_TRUE != 0,
                same_across_row: row_invariant,
            });
        }

        // Rules are read from their ranges again ([`RANGE_STATS`]).
        values_changed();
        self.conditional_rules.by_sheet.insert(sheet, rules);
    }
}

/// The next rule's areas from the `areas` input of `setConditionalRules`:
/// none for a rule over its bounds alone.
fn next_areas(input: &mut impl Iterator<Item = u32>) -> Box<[[u32; 4]]> {
    let count = input.next().unwrap_or_default() as usize;
    let mut areas = Vec::with_capacity(count.min(SHEET_COLS as usize));
    for _ in 0..count {
        let mut area = [0; 4];
        for value in &mut area {
            *value = input.next().unwrap_or_default();
        }
        let [r0, c0, r1, c1] = area;
        areas.push([r0.min(r1), c0.min(c1), r0.max(r1), c0.max(c1)]);
    }
    areas.into_boxed_slice()
}

#[wasm_bindgen]
impl CellStore {
    /// One bulk read of a rectangular window for the renderer. Returns
    /// contiguous packed cell data (row-major over `rows x cols`) with pool IDs
    /// and window-local formula-error strings, avoiding per-cell boundary reads.
    #[wasm_bindgen(js_name = getWindow)]
    pub fn get_window(
        &self,
        sheet: usize,
        row_start: usize,
        row_end: usize,
        cols: &[u32],
    ) -> WindowView {
        let Some(s) = self.sheets.get(sheet) else {
            return WindowView::empty(self.strings.epoch);
        };
        let clamped_row_start = row_start.min(s.cells.row_count());
        let clamped_row_end = row_end.min(s.cells.row_count());
        let n_rows = clamped_row_end.saturating_sub(clamped_row_start);
        let n_cols = cols.len();
        let Some(mut cells) = WindowCells::new(n_rows, n_cols) else {
            return WindowView::empty(self.strings.epoch);
        };
        let source = WindowSource {
            sheet: s,
            slots: &self.formula_slots,
        };

        for (col_index, &col_u) in cols.iter().enumerate() {
            let col = col_u as usize;
            if col >= s.cells.n_cols() {
                continue;
            }

            visit_column_cells(
                s,
                clamped_row_start..clamped_row_end,
                col,
                |row, resolved| {
                    let dst = (row - clamped_row_start) * n_cols + col_index;
                    cells.fill(source, WindowCell { row, col, dst }, resolved);
                },
            );
        }

        let row_start_u = clamped_row_start as u32;
        let rows = WindowRows {
            at: |ri: usize| row_start_u + ri as u32,
            first: row_start_u,
            last: (clamped_row_end as u32).saturating_sub(1),
        };
        let cond = cond_matches_for_window(self, sheet, &rows, cols, &cells);

        WindowView::new(self.strings.epoch, cells, cond)
    }

    /// Bulk read of an explicit row list (sorted/filtered views) — same output
    /// shape as `get_window`, rows taken from `rows` rather than a range.
    #[wasm_bindgen(js_name = getWindowRows)]
    pub fn get_window_rows(&self, sheet: usize, rows: &[u32], cols: &[u32]) -> WindowView {
        let Some(s) = self.sheets.get(sheet) else {
            return WindowView::empty(self.strings.epoch);
        };
        let n_cols = cols.len();
        let Some(mut cells) = WindowCells::new(rows.len(), n_cols) else {
            return WindowView::empty(self.strings.epoch);
        };
        let source = WindowSource {
            sheet: s,
            slots: &self.formula_slots,
        };

        for (col_index, &col_u) in cols.iter().enumerate() {
            let col = col_u as usize;
            if col >= s.cells.n_cols() {
                continue;
            }

            if let Some(column) = s.cells.dense_column(col) {
                for (row_index, &row) in rows.iter().enumerate() {
                    let sheet_row = row as usize;
                    if sheet_row < s.cells.row_count() {
                        let at = WindowCell {
                            row: sheet_row,
                            col,
                            dst: row_index * n_cols + col_index,
                        };
                        cells.fill(source, at, Some(column.cell(sheet_row)));
                    }
                }
                continue;
            }

            s.cells
                .visit_paged_rows(rows, col, |row_index, row, resolved| {
                    let dst = row_index * n_cols + col_index;
                    cells.fill(source, WindowCell { row, col, dst }, resolved);
                });
        }

        let window_rows = WindowRows {
            at: |ri: usize| rows.get(ri).copied().unwrap_or(u32::MAX),
            first: rows.iter().copied().min().unwrap_or_default(),
            last: rows.iter().copied().max().unwrap_or_default(),
        };
        let cond = cond_matches_for_window(self, sheet, &window_rows, cols, &cells);

        WindowView::new(self.strings.epoch, cells, cond)
    }
}

/// Calls `visit` with each row of `rows` in column `col` of `sheet` and the
/// cell stored there: its kind, payload and style, or `None` when the cell
/// is not loaded.
#[inline(always)]
fn visit_column_cells(
    sheet: &SheetData,
    rows: std::ops::Range<usize>,
    col: usize,
    mut visit: impl FnMut(usize, Option<(u8, u64, u32)>),
) {
    if let Some(column) = sheet.cells.dense_column(col) {
        for row in rows {
            visit(row, Some(column.cell(row)));
        }
        return;
    }

    let mut start = sheet.cells.idx(rows.start, col);
    let end = sheet.cells.idx(rows.end, col);
    while start < end {
        let run = sheet.cells.run(start, end);
        run.visit_paged(|src, resolved| visit(src - col * sheet.cells.row_count(), resolved));
        start = run.end;
    }
}

/// The sheet a window reads, with the formula store its entries live in.
#[derive(Clone, Copy)]
struct WindowSource<'a> {
    sheet: &'a SheetData,
    slots: &'a FormulaStore,
}

/// A sheet cell a window shows, with its slot `dst` in the window's
/// row-major cells.
#[derive(Clone, Copy)]
struct WindowCell {
    row: usize,
    col: usize,
    dst: usize,
}

/// Cells of one render window, row-major over `n_rows x n_cols`, written in
/// place into the packed layout the host decodes: the header, then the kinds,
/// the numbers (8-byte aligned), the pool string ids, the window-local string
/// ids and the window-local style ids. [`WindowCells::into_packed`] appends
/// the style dictionary and the conditional matches and writes the header.
struct WindowCells {
    n_rows: usize,
    n_cols: usize,
    cell_count: usize,
    packed: Vec<u8>,
    numbers_start: usize,
    string_ids_start: usize,
    string_index_start: usize,
    style_index_start: usize,
    /// Window-local formula-error sentinels, indexed by the local string ids.
    strings: Vec<String>,
    style_dict: Vec<u32>,
    error_slots: [i32; FormulaError::COUNT],
}

// A zeroed kind is an empty cell, and the all-ones bytes the pool and local
// string sections start as read back as `NO_STRING` and -1.
const _: () = assert!(
    KIND_EMPTY == 0 && NO_STRING == u32::MAX,
    "a new window's zero and all-ones bytes must read as empty cells without strings"
);

/// Room for the style dictionary after the cell sections: a window holds a
/// handful of styles, so appending it does not move the buffer.
const STYLE_DICT_RESERVE_BYTES: usize = 16 * std::mem::size_of::<u32>();

impl WindowCells {
    /// `None` when the window's byte length overflows `usize`.
    fn new(n_rows: usize, n_cols: usize) -> Option<Self> {
        let cell_count = n_rows.checked_mul(n_cols)?;
        let numbers_start = align_to_8(WINDOW_PACKED_HEADER_BYTES.checked_add(cell_count)?)?;
        let string_ids_start = numbers_start.checked_add(cell_count.checked_mul(8)?)?;
        let string_index_start = string_ids_start.checked_add(cell_count.checked_mul(4)?)?;
        let style_index_start = string_index_start.checked_add(cell_count.checked_mul(4)?)?;
        let cells_end = style_index_start.checked_add(cell_count.checked_mul(4)?)?;
        let mut packed = Vec::with_capacity(cells_end.checked_add(STYLE_DICT_RESERVE_BYTES)?);
        // Header and kinds (empty), padding and numbers (0.0).
        packed.resize(string_ids_start, 0);
        // No pool string, no local string.
        packed.resize(style_index_start, u8::MAX);
        // Slots stay 0 for cells the window skips (past the sheet's edge, or
        // not loaded), so local slot 0 must mean "no style".
        packed.resize(cells_end, 0);
        Some(Self {
            n_rows,
            n_cols,
            cell_count,
            packed,
            numbers_start,
            string_ids_start,
            string_index_start,
            style_index_start,
            strings: Vec::new(),
            style_dict: vec![NO_STYLE_ID],
            error_slots: [-1i32; FormulaError::COUNT],
        })
    }

    /// Write the cell `at` of `source` into its window slot. `None` marks an
    /// unloaded cell; its payload must not be read before this check.
    #[inline(always)]
    fn fill(&mut self, source: WindowSource<'_>, at: WindowCell, resolved: Option<(u8, u64, u32)>) {
        let WindowSource { sheet, slots } = source;
        let WindowCell { row, col, dst } = at;
        let Some((stored_kind, payload, style)) = resolved else {
            self.set_error(dst, FormulaError::Loading);
            return;
        };

        let style_index = local_style_index(style, &mut self.style_dict);
        self.write(self.style_index_start, dst, style_index.to_le_bytes());

        match stored_kind {
            KIND_NUMBER | KIND_BOOL => {
                self.set_kind(dst, stored_kind);
                self.write(self.numbers_start, dst, payload_num(payload).to_le_bytes());
            }
            KIND_STRING => {
                // A string cell without pool text stays empty.
                let pool_id = payload_str_id(payload);
                if pool_id != NO_STRING {
                    self.set_kind(dst, KIND_STRING);
                    self.write(self.string_ids_start, dst, pool_id.to_le_bytes());
                }
            }
            KIND_ERROR => self.set_error(dst, FormulaError::of_payload(payload)),
            KIND_FORMULA => {
                let key = cell_key(row, col);
                let entry = key.and_then(|cell| sheet.formulas.get(cell, slots));
                let error = key.and_then(|cell| formula_error_with_entry(sheet, cell, entry));
                if let Some(found) = error {
                    self.set_error(dst, found);
                } else {
                    self.set_kind(dst, KIND_NUMBER);
                    self.write(self.numbers_start, dst, payload_num(payload).to_le_bytes());
                }
            }
            _ => self.set_kind(dst, stored_kind),
        }
    }

    fn set_kind(&mut self, dst: usize, kind: u8) {
        if let Some(slot) = self.packed.get_mut(WINDOW_PACKED_HEADER_BYTES + dst) {
            *slot = kind;
        }
    }

    /// Show `error`'s sentinel text in cell `dst`.
    fn set_error(&mut self, dst: usize, error: FormulaError) {
        let local = local_error_index(error, &mut self.error_slots, &mut self.strings);
        self.set_kind(dst, KIND_STRING);
        self.write(self.string_index_start, dst, local.to_le_bytes());
    }

    /// Write cell `dst`'s `N`-byte value into the section at `section_start`.
    #[inline(always)]
    fn write<const N: usize>(&mut self, section_start: usize, dst: usize, bytes: [u8; N]) {
        let at = section_start + dst * N;
        if let Some(slot) = self.packed.get_mut(at..at + N) {
            slot.copy_from_slice(&bytes);
        }
    }

    /// Cell `dst`'s `N`-byte value in the section at `section_start`.
    fn read<const N: usize>(&self, section_start: usize, dst: usize) -> Option<[u8; N]> {
        let at = section_start + dst * N;
        self.packed.get(at..at + N)?.try_into().ok()
    }

    fn kind(&self, dst: usize) -> u8 {
        self.packed
            .get(WINDOW_PACKED_HEADER_BYTES + dst)
            .copied()
            .unwrap_or(KIND_EMPTY)
    }

    fn number(&self, dst: usize) -> f64 {
        self.read(self.numbers_start, dst)
            .map_or(0.0, f64::from_le_bytes)
    }

    fn pool_string_id(&self, dst: usize) -> u32 {
        self.read(self.string_ids_start, dst)
            .map_or(NO_STRING, u32::from_le_bytes)
    }

    fn local_string_id(&self, dst: usize) -> i32 {
        self.read(self.string_index_start, dst)
            .map_or(-1, i32::from_le_bytes)
    }

    /// The packed window with the conditional section of `cond` and the
    /// count of its local strings; `None` when `cond` has another number of
    /// masks than its cells need or a count overflows the header.
    fn into_packed(self, cond: &CondWindow, local_string_count: usize) -> Option<Vec<u8>> {
        let Self {
            n_rows,
            n_cols,
            cell_count,
            mut packed,
            style_dict,
            ..
        } = self;
        if cond.masks.len() != cell_count.checked_mul(cond.words())? {
            return None;
        }
        let active_count = if cond.active.is_empty() {
            None
        } else {
            Some(u32::try_from(cond.active.len()).ok()?)
        };
        let section_len = cond.section_len();
        packed.reserve_exact((style_dict.len() + section_len) * 4);
        let words = style_dict
            .iter()
            .copied()
            .chain(active_count)
            .chain(cond.active.iter().copied())
            .chain(cond.masks.iter().copied());
        for value in words {
            packed.extend_from_slice(&value.to_le_bytes());
        }
        let header = [
            WINDOW_PACKED_MAGIC,
            WINDOW_PACKED_VERSION,
            WINDOW_PACKED_HEADER_BYTES.try_into().ok()?,
            packed.len().try_into().ok()?,
            n_rows.try_into().ok()?,
            n_cols.try_into().ok()?,
            cell_count.try_into().ok()?,
            style_dict.len().try_into().ok()?,
            section_len.try_into().ok()?,
            local_string_count.try_into().ok()?,
        ];
        for (slot, word) in packed.as_chunks_mut::<4>().0.iter_mut().zip(header) {
            *slot = word.to_le_bytes();
        }
        Some(packed)
    }
}

/// Window-local style index: linear scan over the (tiny) per-window dict. A
/// visible window holds a handful of distinct styles, so a scan beats a
/// per-frame `HashMap` allocation and hashing on the 60Hz render path.
fn local_style_index(style_id: u32, style_dict: &mut Vec<u32>) -> u32 {
    if let Some(pos) = style_dict.iter().position(|&s| s == style_id) {
        return pos as u32;
    }
    style_dict.push(style_id);
    (style_dict.len() - 1) as u32
}

/// Window-local index of a formula-error sentinel; `slots` has one entry per
/// `FormulaError` variant and requires no allocation.
fn local_error_index(
    error: FormulaError,
    slots: &mut [i32; FormulaError::COUNT],
    strings: &mut Vec<String>,
) -> i32 {
    let slot = &mut slots[error.slot()];
    if *slot < 0 {
        *slot = strings.len() as i32;
        strings.push(error.sentinel().to_owned());
    }
    *slot
}

/// A window's conditional-format result: the rules that reach it, each
/// cell's matches among them, and the resolved thresholds of its scales.
#[derive(Default)]
struct CondWindow {
    /// Indices of the rules whose range meets the window, in rule order.
    active: Vec<u32>,
    /// [`CondWindow::words`] words per cell, row-major: bit `i` of word `w`
    /// set means rule `active[w * 32 + i]` holds at the cell.
    masks: Vec<u32>,
    /// The thresholds of each active colour scale, data bar and icon set,
    /// in `active` order.
    values: Vec<f64>,
}

impl CondWindow {
    /// Mask words per cell.
    const fn words(&self) -> usize {
        self.active.len().div_ceil(MASK_BITS)
    }

    /// Length in words of the packed section: the count of active rules,
    /// the active rules, then the masks. Empty when no rule reaches the
    /// window, so rule-free windows pay nothing.
    const fn section_len(&self) -> usize {
        if self.active.is_empty() {
            0
        } else {
            1 + self.active.len() + self.masks.len()
        }
    }
}

/// The rows a window shows: the data row of each window row, and the
/// lowest and highest of them.
struct WindowRows<F> {
    at: F,
    first: u32,
    last: u32,
}

/// Per-cell conditional-format matches for one window over the rules whose
/// range meets it, as [`CondWindow`] lays them out. Value predicates read
/// the window's output arrays: the displayed values, formula results and
/// error sentinels included. Formula rules evaluate at each covered cell;
/// top, average, duplicate and scale rules read their range once for the
/// window. A matched stop-if-true rule ends the cell.
fn cond_matches_for_window<F: Fn(usize) -> u32>(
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

    /// Sets in `masks` the bit of each rule that holds at window cell `dst`,
    /// which shows data cell `target`. One loop over the rules, with the
    /// fields borrowed once: it runs for every cell and rule of the window.
    fn mark_cell(&mut self, dst: usize, target: (u32, u32), masks: &mut [u32]) {
        let Self {
            store,
            sheet,
            cells,
            rules,
            results,
            row_holds,
        } = self;
        let (row, col) = target;
        let kind = cells.kind(dst);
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
                            .is_some_and(|read| read.number_holds(cells.number(dst)))
                }
                CondPred::Duplicate { unique } => {
                    let count = stats
                        .as_deref()
                        .map_or(0, |read| read.count_at(cells, dst, &store.strings));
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
                    cells.number(dst),
                    cell_text(
                        cells.pool_string_id(dst),
                        cells.local_string_id(dst),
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
enum RangeStats {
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
    fn read(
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

    /// How often the value of window cell `dst` occurs in a Duplicate rule's range.
    fn count_at(&self, cells: &WindowCells, dst: usize, strings: &StringStorage) -> u32 {
        match self {
            Self::Counts(counts) => counts.of(cells, dst, strings),
            Self::Bound { .. } | Self::Thresholds(_) => 0,
        }
    }
}

/// How often each value occurs in a range: numbers by value, text without
/// regard to case, as Excel's Duplicate Values compares them. The map types
/// are ones the engine already has, so they add no code.
#[derive(Default)]
struct ValueCounts {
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

    /// How often the value of window cell `dst` occurs.
    fn of(&self, cells: &WindowCells, dst: usize, strings: &StringStorage) -> u32 {
        match cells.kind(dst) {
            KIND_NUMBER => self.numbers.get(&number_key(cells.number(dst))).copied(),
            KIND_BOOL => self
                .logicals
                .get(usize::from(cells.number(dst) != 0.0))
                .copied(),
            KIND_STRING => strings
                .get(cells.pool_string_id(dst))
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
enum Shown<'a> {
    Number(f64),
    Text(&'a str),
    Logical(bool),
}

/// Calls `visit` with the value of each loaded cell of `rule`'s range,
/// clipped to the sheet, that holds a number, text or a logical value;
/// blanks and errors are left out, as Excel's rules leave them out. The
/// visitor is dynamic, so the range walk is compiled once for every rule.
fn visit_rule_values<'a>(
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

/// [`visit_rule_values`] over the rows and columns of one area.
fn visit_area_values<'a>(
    store: &'a CellStore,
    data: &'a SheetData,
    (rows, cols): AreaSpan,
    visit: &mut dyn FnMut(Shown<'a>),
) {
    for col in cols {
        visit_column_cells(data, rows.clone(), col, |row, resolved| {
            let Some((kind, payload, _)) = resolved else {
                return;
            };
            let shown = match kind {
                KIND_NUMBER => Shown::Number(payload_num(payload)),
                KIND_BOOL => Shown::Logical(payload_num(payload) != 0.0),
                KIND_STRING => match store.strings.get(payload_str_id(payload)) {
                    Some(text) => Shown::Text(text),
                    None => return,
                },
                KIND_FORMULA => {
                    let key = cell_key(row, col);
                    let entry = key.and_then(|cell| data.formulas.get(cell, &store.formula_slots));
                    if key
                        .and_then(|cell| formula_error_with_entry(data, cell, entry))
                        .is_some()
                    {
                        return;
                    }
                    Shown::Number(payload_num(payload))
                }
                _ => return,
            };
            visit(shown);
        });
    }
}

/// The rows and columns of one area, clipped to the sheet.
type AreaSpan = (std::ops::Range<usize>, std::ops::Range<usize>);

/// A rule's predicate and the cell its formulas are written for.
type Anchored<'a> = (&'a CondPred, (u32, u32));

/// The numbers of `rule`'s range.
fn range_numbers(store: &CellStore, sheet: usize, rule: &CondRule) -> Vec<f64> {
    let mut numbers = Vec::new();
    visit_rule_values(store, sheet, rule, &mut |value| {
        if let Shown::Number(number) = value {
            numbers.push(number);
        }
    });
    numbers
}

/// The `rank`th highest of `numbers` (lowest with `bottom`), or with
/// `percent` the one `rank` percent of the way down, counting at least one;
/// NaN when there are no numbers.
fn top_bound(numbers: &mut [f64], rank: f64, percent: bool, bottom: bool) -> f64 {
    let count = numbers.len();
    if count == 0 {
        return f64::NAN;
    }
    let wanted = if percent {
        (count as f64 * rank / 100.0).floor()
    } else {
        rank.floor()
    };
    let nth = (wanted.max(1.0) as usize).min(count) - 1;
    let index = if bottom { nth } else { count - 1 - nth };
    let (_, bound, _) = numbers.select_nth_unstable_by(index, f64::total_cmp);
    *bound
}

/// The mean of `numbers`, `std_devs` sample standard deviations above it
/// (below with `below`); NaN when there is no number, or when a standard
/// deviation is asked of one number, where Excel's STDEV gives `#DIV/0!`.
fn average_bound(numbers: &[f64], below: bool, std_devs: f64) -> f64 {
    let count = numbers.len() as f64;
    let mean = numbers.iter().sum::<f64>() / count;
    if std_devs == 0.0 {
        return mean;
    }
    let squares = numbers
        .iter()
        .map(|number| (number - mean) * (number - mean))
        .sum::<f64>();
    let deviation = (squares / (count - 1.0)).sqrt() * std_devs;
    if below {
        mean - deviation
    } else {
        mean + deviation
    }
}

/// Each threshold of a scale resolved over its range's numbers, all NaN
/// when the range has none. Formula values are read at the range's
/// top-left cell.
fn scale_thresholds(
    store: &CellStore,
    (sheet, rule): (usize, &CondRule),
    points: &[Threshold],
    results: &mut FormulaResults,
) -> Vec<f64> {
    let mut numbers = range_numbers(store, sheet, rule);
    if numbers.is_empty() {
        return vec![f64::NAN; points.len()];
    }
    let low = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let high = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    points
        .iter()
        .map(|point| {
            let value = point.formula.as_ref().map_or(point.value, |formula| {
                results.clear();
                let place = ConditionalPlace {
                    sheet,
                    target: rule.pred_and_anchor().1,
                    shift: (0, 0),
                };
                match store.eval_conditional_ast(formula, place, results) {
                    Value::Number(number) => number,
                    Value::Bool(_) | Value::Text(_) | Value::Blank | Value::Error(_) => f64::NAN,
                }
            });
            match point.kind {
                THRESHOLD_MIN => low,
                THRESHOLD_MAX => high,
                THRESHOLD_AUTO_MIN => low.min(0.0),
                THRESHOLD_AUTO_MAX => high.max(0.0),
                THRESHOLD_PERCENT => low + (high - low) * value / 100.0,
                THRESHOLD_PERCENTILE => {
                    percentile(&mut numbers, (value / 100.0).clamp(0.0, 1.0)).unwrap_or(f64::NAN)
                }
                _ => value,
            }
        })
        .collect()
}

fn cond_pred_matches(pred: &CondPred, kind: u8, num: f64, text: Option<&str>) -> bool {
    match pred {
        CondPred::GtNum(v) => kind == KIND_NUMBER && num > *v,
        CondPred::LtNum(v) => kind == KIND_NUMBER && num < *v,
        CondPred::EqNum(v) => kind == KIND_NUMBER && num == *v,
        CondPred::EqEmpty => kind == KIND_EMPTY,
        CondPred::EqStr(s) => kind == KIND_STRING && text == Some(s.as_str()),
        CondPred::Contains { needle, match_case } => {
            if kind != KIND_STRING || needle.is_empty() {
                return false;
            }
            text.is_some_and(|hay| matches_needle(hay, needle, !match_case, false))
        }
        CondPred::Formula(_)
        | CondPred::Top { .. }
        | CondPred::Average { .. }
        | CondPred::Duplicate { .. }
        | CondPred::Scale(_)
        | CondPred::Areas(_) => false,
    }
}

/// Displayed text of a window cell: pooled user/formula text, or the
/// window-local list (formula error sentinels).
fn cell_text<'a>(
    pool_id: u32,
    local_id: i32,
    pool: &'a StringStorage,
    local_strings: &'a [String],
) -> Option<&'a str> {
    if pool_id != NO_STRING {
        pool.get(pool_id)
    } else if local_id >= 0 {
        local_strings.get(local_id as usize).map(String::as_str)
    } else {
        None
    }
}

const WINDOW_PACKED_MAGIC: u32 = 0x3157_4e53;
/// Version 2 lists the rules that reach the window before the masks.
const WINDOW_PACKED_VERSION: u32 = 2;
const WINDOW_PACKED_HEADER_BYTES: usize = 10 * std::mem::size_of::<u32>();

/// A bulk window of resolved cells, row-major over `n_rows x n_cols`.
#[derive(Debug)]
#[wasm_bindgen]
pub struct WindowView {
    string_pool_epoch: u32,
    n_rows: u32,
    n_cols: u32,
    packed: Vec<u8>,
    strings: Vec<String>,
    conditional_values: Vec<f64>,
}

impl WindowView {
    fn new(string_pool_epoch: u32, mut cells: WindowCells, cond: CondWindow) -> Self {
        let n_rows = cells.n_rows.try_into().unwrap_or_default();
        let n_cols = cells.n_cols.try_into().unwrap_or_default();
        let strings = std::mem::take(&mut cells.strings);
        let packed = cells.into_packed(&cond, strings.len()).unwrap_or_default();
        Self {
            string_pool_epoch,
            n_rows,
            n_cols,
            packed,
            strings,
            conditional_values: cond.values,
        }
    }

    pub(crate) fn empty(epoch: u32) -> Self {
        let cells = WindowCells::new(0, 0).expect("an empty window has no cells");
        Self::new(epoch, cells, CondWindow::default())
    }
}

fn align_to_8(value: usize) -> Option<usize> {
    value.checked_add(7).map(|end| end & !7)
}

#[wasm_bindgen]
impl WindowView {
    /// The string pool epoch the window was read in. Its string ids are
    /// valid only within that epoch (see `CellStore::string_pool_epoch`).
    #[wasm_bindgen(js_name = stringPoolEpoch)]
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn string_pool_epoch(&self) -> u32 {
        self.string_pool_epoch
    }

    /// Rows in the window.
    ///
    /// @enginePublic Result dimensions let engine hosts interpret a window without core.
    #[wasm_bindgen(getter, js_name = nRows)]
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn n_rows(&self) -> u32 {
        self.n_rows
    }

    /// Columns in the window.
    ///
    /// @enginePublic Result dimensions let engine hosts interpret a window without core.
    #[wasm_bindgen(getter, js_name = nCols)]
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn n_cols(&self) -> u32 {
        self.n_cols
    }

    /// Consume the complete fixed-width window payload. The returned
    /// `Uint8Array` is copied by wasm-bindgen into JS-owned memory.
    #[wasm_bindgen(js_name = takePacked)]
    pub fn take_packed(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.packed)
    }

    /// Consume formula-error sentinel strings referenced by the packed data.
    #[wasm_bindgen(js_name = takeStrings)]
    pub fn take_strings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.strings)
    }

    /// Consume the thresholds the window resolved for its colour scales,
    /// data bars and icon sets: each one's threshold values in the order of
    /// the rules that reach the window, NaN where the range has no number.
    #[wasm_bindgen(js_name = takeConditionalValues)]
    pub fn take_conditional_values(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.conditional_values)
    }
}

#[cfg(test)]
mod tests {
    use super::{CondWindow, WindowCells};

    #[test]
    fn packed_window_rejects_mismatched_conditional_matches() {
        let cells = WindowCells::new(1, 1).unwrap();
        let cond = CondWindow {
            active: vec![0],
            masks: vec![0, 0],
            values: Vec::new(),
        };
        assert!(
            cells.into_packed(&cond, 0).is_none(),
            "two conditional matches for one cell must not pack"
        );
    }
}
