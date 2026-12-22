//! Bulk render-window assembly: one boundary crossing per visible window,
//! including the conditional-format rules evaluated against it.

use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

use crate::eval::statistics::percentile;
use crate::eval::ConditionalPlace;
use crate::formula_slots::{FormulaResults, FormulaStore};
use crate::sheet_handle::SheetHandle;
use wasm_bindgen::prelude::*;

use crate::calc::{relative_reach, translate_relative_refs, Ast, Func, SHEET_COLS, SHEET_ROWS};
use crate::cells::{
    payload_num, payload_str_id, values_changed, values_revision, DenseColumn, StyledCell,
};
use crate::memory::{MemoryOwnerStats, StoreMemoryStats, SHEET_INDEXES_METADATA};
use crate::query::find::TextNeedle;
use crate::sheet::{formula_error_kind, formula_error_with_entry, SheetData};
use crate::store::CellStore;
use crate::types::{
    cell_key, FormulaError, StringStorage, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
    KIND_NUMBER, KIND_STRING, NO_STRING,
};

mod conditional;

use conditional::{
    cond_matches_for_window, visit_rule_values, CondWindow, RangeStats, Shown, WindowRows,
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
    /// Excel's Top/Bottom rule: numbers among the `rank` highest, or lowest
    /// with `bottom`.
    Top {
        rank: TopRank,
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
        Ast::Func(Func::Column | Func::Cell | Func::Indirect, ..)
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::UnknownFunc(_)
        | Ast::Lambda(_)
        | Ast::Parameter { .. }
        | Ast::RegexPattern(_) => false,
        Ast::Func(func, ..) if func.draws_random() => false,
        Ast::Func(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. } => !ast.any_child(&mut |child| !same_across_row(child)),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::InvalidRef
        | Ast::LetName { .. }
        | Ast::Array(_) => true,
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
        sheet: SheetHandle,
        cell: CoveredCell,
        results: &mut FormulaResults,
    ) -> bool {
        let CoveredCell { target, shift } = cell;
        results.clear();
        let in_place = match (u32::try_from(shift.0), u32::try_from(shift.1)) {
            (Ok(rows), Ok(columns))
                if rows.saturating_add(self.reach.0) <= SHEET_ROWS
                    && columns.saturating_add(self.reach.1) <= SHEET_COLS =>
            {
                Some((rows, columns))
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
    fn covers(&self, (row, column): (u32, u32)) -> bool {
        if row < self.r0 || row > self.r1 || column < self.c0 || column > self.c1 {
            return false;
        }
        let CondPred::Areas(rule) = &self.pred else {
            return true;
        };
        rule.areas
            .iter()
            .any(|&[r0, c0, r1, c1]| row >= r0 && row <= r1 && column >= c0 && column <= c1)
    }

    /// What the rule reads from its whole range; none for a rule that reads
    /// only its own cell. Windows read while nothing changes (scrolling)
    /// share one read ([`RANGE_STATS`]). A scale with a formula threshold
    /// reads other cells too, so it reads again for each window.
    fn range_stats(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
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
    by_sheet: FxHashMap<SheetHandle, Vec<CondRule>>,
}

impl ConditionalRules {
    fn for_sheet(&self, sheet: SheetHandle) -> &[CondRule] {
        self.by_sheet.get(&sheet).map_or(&[], Vec::as_slice)
    }

    /// Drops the rules of a removed sheet: its handle never renders again.
    pub(crate) fn remove_sheet(&mut self, sheet: SheetHandle) {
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
            let rule_bytes = size_of::<AreaRule>();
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
    fn next_scale(&mut self, store: &CellStore, sheet: SheetHandle) -> Vec<Threshold> {
        let count = self.nums.next().copied().unwrap_or_default() as usize;
        let mut points = Vec::with_capacity(count.min(self.nums.len().div_euclid(2)));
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
fn conditional_formula(store: &CellStore, source: &str, sheet: SheetHandle) -> Option<Ast> {
    (source.len() <= MAX_CONDITIONAL_FORMULA_BYTES)
        .then(|| store.parse_formula_entry(source, sheet, 0, 0).ast)
        .flatten()
}

/// The predicate of rule kind `kind` with its operands; `None` for an
/// unknown kind, which the rule set skips.
fn cond_pred(
    store: &CellStore,
    sheet: SheetHandle,
    (kind, flag): (u8, u8),
    (number, text): (f64, String),
    thresholds: &mut ThresholdInput<'_>,
) -> Option<CondPred> {
    let match_case = flag & FLAG_MATCH_CASE != 0;
    Some(match kind {
        0 => CondPred::GtNum(number),
        1 => CondPred::LtNum(number),
        2 => CondPred::EqNum(number),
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
            rank: if flag & FLAG_PERCENT != 0 {
                TopRank::Percent(number)
            } else {
                TopRank::Items(number)
            },
            bottom: flag & FLAG_LOW != 0,
        },
        8 => CondPred::Average {
            below: flag & FLAG_LOW != 0,
            or_equal: flag & FLAG_OR_EQUAL != 0,
            std_devs: number,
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
        sheet: u32,
        kinds: &[u8],
        bounds: &[u32],
        nums: &[f64],
        strs: Vec<String>,
        flags: &[u8],
        thresholds: &[f64],
        threshold_formulas: Vec<String>,
        areas: &[u32],
    ) {
        let handle = SheetHandle::from_raw(sheet);
        if self.sheets.get(handle.index()).is_none() {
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
            let number = nums.get(i).copied().unwrap_or_default();
            let flag = flags.get(i).copied().unwrap_or_default();
            let rule_areas = next_areas(&mut area_input);
            let Some(parsed) = cond_pred(
                self,
                handle,
                (kind, flag),
                (number, text),
                &mut threshold_input,
            ) else {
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
        self.conditional_rules.by_sheet.insert(handle, rules);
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
    /// contiguous packed cell data (row-major over `rows x columns`) with pool IDs
    /// and window-local formula-error strings, avoiding per-cell boundary reads.
    #[wasm_bindgen(js_name = getWindow)]
    pub fn get_window(
        &self,
        sheet: u32,
        row_start: usize,
        row_end: usize,
        columns: &[u32],
    ) -> WindowView {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return WindowView::empty(self.strings.epoch);
        };
        let clamped_row_start = row_start.min(data.cells.row_count());
        let clamped_row_end = row_end.min(data.cells.row_count());
        let n_rows = clamped_row_end.saturating_sub(clamped_row_start);
        let n_cols = columns.len();
        let Some(mut cells) = WindowCells::new(n_rows, n_cols) else {
            return WindowView::empty(self.strings.epoch);
        };
        let source = WindowSource {
            sheet: data,
            slots: &self.formula_slots,
        };

        for (col_index, &col_u) in columns.iter().enumerate() {
            let column = col_u as usize;
            if column >= data.cells.n_cols() {
                continue;
            }

            visit_column_cells(
                data,
                clamped_row_start..clamped_row_end,
                column,
                |row, resolved| {
                    let slot = (row - clamped_row_start) * n_cols + col_index;
                    cells.fill(source, WindowCell { row, column, slot }, resolved);
                },
            );
        }

        let row_start_u = clamped_row_start as u32;
        let rows = WindowRows {
            at: |ri: usize| row_start_u + ri as u32,
            first: row_start_u,
            last: (clamped_row_end as u32).saturating_sub(1),
        };
        let cond = cond_matches_for_window(self, handle, &rows, columns, &cells);

        WindowView::new(self.strings.epoch, cells, cond)
    }

    /// Bulk read of an explicit row list (sorted/filtered views) — same output
    /// shape as `get_window`, rows taken from `rows` rather than a range.
    #[wasm_bindgen(js_name = getWindowRows)]
    pub fn get_window_rows(&self, sheet: u32, rows: &[u32], columns: &[u32]) -> WindowView {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return WindowView::empty(self.strings.epoch);
        };
        let n_cols = columns.len();
        let Some(mut cells) = WindowCells::new(rows.len(), n_cols) else {
            return WindowView::empty(self.strings.epoch);
        };
        let source = WindowSource {
            sheet: data,
            slots: &self.formula_slots,
        };

        for (col_index, &col_u) in columns.iter().enumerate() {
            let column = col_u as usize;
            if column >= data.cells.n_cols() {
                continue;
            }

            if let Some(dense) = data.cells.dense_column(column) {
                cells.fill_dense_rows(source, dense, rows, (column, col_index, n_cols));
                continue;
            }

            data.cells
                .visit_paged_rows(rows, column, |row_index, row, resolved| {
                    let slot = row_index * n_cols + col_index;
                    cells.fill(source, WindowCell { row, column, slot }, resolved);
                });
        }

        let window_rows = WindowRows {
            at: |ri: usize| rows.get(ri).copied().unwrap_or(u32::MAX),
            first: rows.iter().copied().min().unwrap_or_default(),
            last: rows.iter().copied().max().unwrap_or_default(),
        };
        let cond = cond_matches_for_window(self, handle, &window_rows, columns, &cells);

        WindowView::new(self.strings.epoch, cells, cond)
    }
}

/// Calls `visit` with each row of `rows` in column `column` of `sheet` and the
/// cell stored there: its kind, payload and style, or `None` when the cell
/// is not loaded.
#[inline(always)]
fn visit_column_cells(
    sheet: &SheetData,
    rows: std::ops::Range<usize>,
    column: usize,
    mut visit: impl FnMut(usize, Option<StyledCell>),
) {
    if let Some(dense) = sheet.cells.dense_column(column) {
        for row in rows {
            visit(row, Some(dense.cell(row)));
        }
        return;
    }

    let mut start = sheet.cells.index(rows.start, column);
    let end = sheet.cells.index(rows.end, column);
    while start < end {
        let run = sheet.cells.run(start, end);
        run.visit_paged(|cell_index, resolved| {
            visit(cell_index - column * sheet.cells.row_count(), resolved);
        });
        start = run.end;
    }
}

/// The sheet a window reads, with the formula store its entries live in.
#[derive(Clone, Copy)]
struct WindowSource<'a> {
    sheet: &'a SheetData,
    slots: &'a FormulaStore,
}

/// A sheet cell a window shows, with its `slot` in the window's
/// row-major cells.
#[derive(Clone, Copy)]
struct WindowCell {
    row: usize,
    column: usize,
    slot: usize,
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
    error_slots: [i32; FormulaError::SHOWN_COUNT],
}

// A zeroed kind is an empty cell, and the all-ones bytes the pool and local
// string sections start as read back as `NO_STRING` and -1.
const _: () = assert!(
    KIND_EMPTY == 0 && NO_STRING == u32::MAX,
    "a new window's zero and all-ones bytes must read as empty cells without strings"
);

/// Room for the style dictionary after the cell sections: a window holds a
/// handful of styles, so appending it does not move the buffer.
const STYLE_DICT_RESERVE_BYTES: usize = 16 * size_of::<u32>();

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
            error_slots: [-1i32; FormulaError::SHOWN_COUNT],
        })
    }

    /// A window of no cells: the header alone, whose length cannot overflow.
    fn empty() -> Self {
        const START: usize = (WINDOW_PACKED_HEADER_BYTES + 7) & !7;
        let mut packed = Vec::with_capacity(START + STYLE_DICT_RESERVE_BYTES);
        packed.resize(START, 0);
        Self {
            n_rows: 0,
            n_cols: 0,
            cell_count: 0,
            packed,
            numbers_start: START,
            string_ids_start: START,
            string_index_start: START,
            style_index_start: START,
            strings: Vec::new(),
            style_dict: vec![NO_STYLE_ID],
            error_slots: [-1i32; FormulaError::SHOWN_COUNT],
        }
    }

    /// [`Self::fill`] for the rows `rows` of `dense`, column `column` of the
    /// source, which the window shows in its column `col_index` of `n_cols`.
    /// A row past the sheet stays empty.
    #[inline]
    fn fill_dense_rows(
        &mut self,
        source: WindowSource<'_>,
        dense: DenseColumn<'_>,
        rows: &[u32],
        (column, col_index, n_cols): (usize, usize, usize),
    ) {
        let row_count = source.sheet.cells.row_count();
        let in_sheet = rows
            .iter()
            .enumerate()
            .filter(|&(_, &row)| (row as usize) < row_count);
        for (row_index, &row) in in_sheet {
            let sheet_row = row as usize;
            let at = WindowCell {
                row: sheet_row,
                column,
                slot: row_index * n_cols + col_index,
            };
            self.fill(source, at, Some(dense.cell(sheet_row)));
        }
    }

    /// Write the cell `at` of `source` into its window slot. `None` marks an
    /// unloaded cell; its payload must not be read before this check.
    #[inline(always)]
    fn fill(&mut self, source: WindowSource<'_>, at: WindowCell, resolved: Option<StyledCell>) {
        let WindowSource { sheet, slots } = source;
        let WindowCell { row, column, slot } = at;
        let Some(StyledCell {
            kind: stored_kind,
            payload,
            style,
        }) = resolved
        else {
            self.set_error(slot, (FormulaError::Loading, KIND_STRING));
            return;
        };

        let style_index = local_style_index(style, &mut self.style_dict);
        self.write(self.style_index_start, slot, style_index.to_le_bytes());

        match stored_kind {
            KIND_NUMBER | KIND_BOOL => {
                self.set_kind(slot, stored_kind);
                self.write(self.numbers_start, slot, payload_num(payload).to_le_bytes());
            }
            KIND_STRING => {
                // A string cell without pool text stays empty.
                let pool_id = payload_str_id(payload);
                if pool_id != NO_STRING {
                    self.set_kind(slot, KIND_STRING);
                    self.write(self.string_ids_start, slot, pool_id.to_le_bytes());
                }
            }
            KIND_ERROR => self.set_error(slot, sheet.stored_error(row, column, payload)),
            KIND_FORMULA => {
                let key = cell_key(row, column);
                let entry = key.and_then(|cell| sheet.formulas.get(cell, slots));
                let error = key.and_then(|cell| formula_error_with_entry(sheet, cell, entry));
                if let Some(found) = error {
                    self.set_error(slot, (found, formula_error_kind(found)));
                } else {
                    self.set_kind(slot, KIND_NUMBER);
                    self.write(self.numbers_start, slot, payload_num(payload).to_le_bytes());
                }
            }
            _ => self.set_kind(slot, stored_kind),
        }
    }

    fn set_kind(&mut self, slot: usize, kind: u8) {
        if let Some(kind_byte) = self.packed.get_mut(WINDOW_PACKED_HEADER_BYTES + slot) {
            *kind_byte = kind;
        }
    }

    /// Show an error's sentinel in the cell at `slot`, of its kind (`SheetData::stored_error`).
    fn set_error(&mut self, slot: usize, (error, kind): (FormulaError, u8)) {
        let local = local_error_index(error, &mut self.error_slots, &mut self.strings);
        self.set_kind(slot, kind);
        self.write(self.string_index_start, slot, local.to_le_bytes());
    }

    /// Write the `N`-byte value of the cell at `slot` into the section at `section_start`.
    #[inline(always)]
    fn write<const N: usize>(&mut self, section_start: usize, slot: usize, bytes: [u8; N]) {
        let at = section_start + slot * N;
        if let Some(value_bytes) = self.packed.get_mut(at..at + N) {
            value_bytes.copy_from_slice(&bytes);
        }
    }

    /// The `N`-byte value of the cell at `slot` in the section at `section_start`.
    fn read<const N: usize>(&self, section_start: usize, slot: usize) -> Option<[u8; N]> {
        let at = section_start + slot * N;
        self.packed.get(at..at + N)?.try_into().ok()
    }

    fn kind(&self, slot: usize) -> u8 {
        self.packed
            .get(WINDOW_PACKED_HEADER_BYTES + slot)
            .copied()
            .unwrap_or(KIND_EMPTY)
    }

    fn number(&self, slot: usize) -> f64 {
        self.read(self.numbers_start, slot)
            .map_or(0.0, f64::from_le_bytes)
    }

    fn pool_string_id(&self, slot: usize) -> u32 {
        self.read(self.string_ids_start, slot)
            .map_or(NO_STRING, u32::from_le_bytes)
    }

    fn local_string_id(&self, slot: usize) -> i32 {
        self.read(self.string_index_start, slot)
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
    if let Some(local_index) = style_dict.iter().position(|&known| known == style_id) {
        return local_index as u32;
    }
    style_dict.push(style_id);
    (style_dict.len() - 1) as u32
}

/// Window-local index of an error's sentinel, with one slot per `FormulaError`.
fn local_error_index(
    error: FormulaError,
    slots: &mut [i32; FormulaError::SHOWN_COUNT],
    strings: &mut Vec<String>,
) -> i32 {
    let slot = &mut slots[error.slot()];
    if *slot < 0 {
        *slot = strings.len() as i32;
        strings.push(error.shown_text().to_owned());
    }
    *slot
}

/// Whether the formula at (`row`, `column`) of `data` holds an error.
fn formula_has_error(store: &CellStore, data: &SheetData, row: usize, column: usize) -> bool {
    let Some(cell) = cell_key(row, column) else {
        return false;
    };
    let entry = data.formulas.get(cell, &store.formula_slots);
    formula_error_with_entry(data, cell, entry).is_some()
}

/// [`visit_rule_values`] over the rows and columns of one area.
fn visit_area_values<'a>(
    store: &'a CellStore,
    data: &'a SheetData,
    (rows, columns): AreaSpan,
    visit: &mut dyn FnMut(Shown<'a>),
) {
    for column in columns {
        visit_column_cells(data, rows.clone(), column, |row, resolved| {
            let Some(StyledCell { kind, payload, .. }) = resolved else {
                return;
            };
            let shown = match kind {
                KIND_FORMULA if formula_has_error(store, data, row, column) => return,
                KIND_NUMBER | KIND_FORMULA => Shown::Number(payload_num(payload)),
                KIND_BOOL => Shown::Logical(payload_num(payload) != 0.0),
                KIND_STRING => match store.strings.get(payload_str_id(payload)) {
                    Some(text) => Shown::Text(text),
                    None => return,
                },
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
fn range_numbers(store: &CellStore, sheet: SheetHandle, rule: &CondRule) -> Vec<f64> {
    let mut numbers = Vec::new();
    visit_rule_values(store, sheet, rule, &mut |value| {
        if let Shown::Number(number) = value {
            numbers.push(number);
        }
    });
    numbers
}

/// How many of a range's numbers a Top/Bottom rule keeps: a count of items,
/// or a percent of the range's numbers.
#[derive(Clone, Copy)]
enum TopRank {
    Items(f64),
    Percent(f64),
}

/// The `rank`th highest of `numbers` (lowest with `bottom`), counting at
/// least one; NaN when there are no numbers.
fn top_bound(numbers: &mut [f64], rank: TopRank, bottom: bool) -> f64 {
    let count = numbers.len();
    if count == 0 {
        return f64::NAN;
    }
    let wanted = match rank {
        TopRank::Items(items) => items.floor(),
        TopRank::Percent(percent) => (count as f64 * percent / 100.0).floor(),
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
    (sheet, rule): (SheetHandle, &CondRule),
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

fn cond_pred_matches(pred: &CondPred, kind: u8, number: f64, text: Option<&str>) -> bool {
    match pred {
        CondPred::GtNum(bound) => kind == KIND_NUMBER && number > *bound,
        CondPred::LtNum(bound) => kind == KIND_NUMBER && number < *bound,
        CondPred::EqNum(bound) => kind == KIND_NUMBER && number == *bound,
        CondPred::EqEmpty => kind == KIND_EMPTY,
        CondPred::EqStr(expected) => {
            matches!(kind, KIND_STRING | KIND_ERROR) && text == Some(expected.as_str())
        }
        CondPred::Contains { needle, match_case } => {
            if !matches!(kind, KIND_STRING | KIND_ERROR) || needle.is_empty() {
                return false;
            }
            let text_needle = TextNeedle {
                text: needle,
                case_insensitive: !match_case,
                whole_cell: false,
            };
            text.is_some_and(|hay| text_needle.matches(hay))
        }
        CondPred::Formula(_)
        | CondPred::Top { .. }
        | CondPred::Average { .. }
        | CondPred::Duplicate { .. }
        | CondPred::Scale(_)
        | CondPred::Areas(_) => false,
    }
}

/// Displayed text of a window cell: pooled text, or a window-local error sentinel.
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
const WINDOW_PACKED_HEADER_BYTES: usize = 10 * size_of::<u32>();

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
        Self::new(epoch, WindowCells::empty(), CondWindow::default())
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
    #[expect(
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
    #[expect(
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
    #[expect(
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
