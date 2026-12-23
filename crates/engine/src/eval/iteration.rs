//! Iterative calculation, Excel's treatment of circular references when the
//! workbook turns it on.
//!
//! The order walk already marks every formula on or behind a circular
//! reference as circular, so workbooks without one never reach this module.
//! With iteration on, those formulas are split once into strongly connected
//! components and evaluated in dependency order: a circular component is swept
//! in row-major order, each member reading the latest value of the others,
//! until no member moves by more than the maximum change or the iteration
//! limit is spent. A component that does not converge keeps its last values,
//! as in Excel. Formulas behind a component run once, after it settles.
//!
//! Runtime references can close a cycle without a static edge. The evaluation
//! path identifies its members when the back edge is read. The head settles
//! that component before returning, so its downstream readers see final values.

use std::cell::RefCell;

use rustc_hash::FxHashSet;

use crate::convert::usize_from_u32;
use crate::sheet::formula_error_with_entry;
use crate::sorting::sort_cells_row_major;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellRange, EvalResult, FormulaError, Value};

use super::dependency::{circular_components, ChosenReads, Counts, SpillEdges};
use super::rectangles::Rectangles;
use super::reference::RuntimeReads;
use super::value::cached_formula_value;
use super::{EvalAt, EvalPass};
use crate::formula_slots::{FormulaBits, FormulaId, FormulaResults, FormulaWork};

/// Excel accepts 1 to 32,767 iterations.
const MAX_ITERATIONS: u32 = 32_767;

/// The limits of iterative calculation; the store keeps one only while
/// iteration is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct IterationLimits {
    max_iterations: u32,
    max_change: f64,
}

impl IterationLimits {
    pub(crate) fn new(max_iterations: u32, max_change: f64) -> Option<Self> {
        let valid = (1..=MAX_ITERATIONS).contains(&max_iterations)
            && max_change.is_finite()
            && max_change >= 0.0;
        valid.then_some(Self {
            max_iterations,
            max_change,
        })
    }

    pub(crate) const fn max_iterations(self) -> u32 {
        self.max_iterations
    }

    pub(crate) const fn max_change(self) -> f64 {
        self.max_change
    }

    /// Whether a value moved by more than the maximum change. Only numbers
    /// have a distance; any other change keeps the sweep going.
    pub(super) fn moved(self, previous_value: &Value, next_value: &Value) -> bool {
        match (previous_value, next_value) {
            (Value::Number(previous), Value::Number(next)) => {
                let change = (previous - next).abs();
                change > self.max_change || change.is_nan()
            }
            _ => previous_value != next_value,
        }
    }
}

/// Runtime cycle discovery in an iterating pass: the formulas on the
/// evaluation path, the formulas a back edge marked as one pending
/// component, and the component being swept. Only an iterating pass has
/// this state.
#[derive(Default)]
struct BackEdges {
    path: Vec<AbsCellKey>,
    pending: FxHashSet<AbsCellKey>,
    active: Option<ActiveComponent>,
    /// The formula that [`CellStore::resweep_member`] runs, which has left the
    /// path.
    swept: Option<AbsCellKey>,
}

struct ActiveComponent {
    members: FxHashSet<AbsCellKey>,
    joined: Vec<AbsCellKey>,
}

thread_local! {
    /// `None` outside an iterating pass, so a back edge reports a circular
    /// reference.
    /// Only a back edge reads it: passes without a cycle never touch it.
    static BACK_EDGES: RefCell<Option<BackEdges>> = const { RefCell::new(None) };
}

/// Makes back edges read previous values for the lifetime of one pass.
pub(super) struct IterationPassGuard;

impl IterationPassGuard {
    pub(super) fn begin(iterating: bool) -> Option<Self> {
        iterating.then(|| {
            BACK_EDGES.with(|state| *state.borrow_mut() = Some(BackEdges::default()));
            Self
        })
    }
}

impl Drop for IterationPassGuard {
    fn drop(&mut self) {
        BACK_EDGES.with(|state| *state.borrow_mut() = None);
    }
}

/// Registers a formula before evaluating its body, including spill anchors.
pub(super) fn enter_runtime_formula(key: AbsCellKey) {
    BACK_EDGES.with(|state| {
        if let Some(edges) = state.borrow_mut().as_mut() {
            edges.path.push(key);
        }
    });
}

/// Takes back the last [`enter_runtime_formula`], and the loops found through
/// that formula.
pub(super) fn leave_runtime_formula() {
    BACK_EDGES.with(|slot| {
        let mut state = slot.borrow_mut();
        let Some(edges) = state.as_mut() else {
            return;
        };
        let Some(key) = edges.path.pop() else {
            return;
        };
        edges.pending.remove(&key);
        if let Some(active) = &mut edges.active {
            if active.members.remove(&key) {
                active.joined.retain(|&joined| joined != key);
            }
        }
    });
}

/// The lowest formula on the path that waits for the same loop as `key`, when
/// `key` has a result but its loop isn't settled. Its reader is in that loop.
pub(super) fn open_loop_of(key: AbsCellKey) -> Option<AbsCellKey> {
    BACK_EDGES.with(|slot| {
        let state = slot.borrow();
        let edges = state.as_ref()?;
        if !edges.pending.contains(&key) {
            return None;
        }
        let waits = |member: &&AbsCellKey| edges.pending.contains(*member);
        edges.path.iter().find(waits).copied()
    })
}

/// Joins the formulas on the path from `head` up into one pending loop. Whether
/// the pass iterates.
pub(super) fn join_loop_from(head: AbsCellKey) -> bool {
    BACK_EDGES.with(|slot| {
        let mut state = slot.borrow_mut();
        let Some(edges) = state.as_mut() else {
            return false;
        };
        if let Some(start) = edges.path.iter().position(|&member| member == head) {
            edges.pending.extend(edges.path[start..].iter().copied());
        }
        true
    })
}

/// Takes `key` out of the pending loops. Whether it was in one.
pub(super) fn leave_pending_loop(key: AbsCellKey) -> bool {
    BACK_EDGES.with(|slot| {
        let mut state = slot.borrow_mut();
        state
            .as_mut()
            .is_some_and(|edges| edges.pending.remove(&key))
    })
}

/// Sets the formula that is swept once more, and returns the one before.
fn replace_swept(key: Option<AbsCellKey>) -> Option<AbsCellKey> {
    BACK_EDGES.with(|slot| {
        let mut state = slot.borrow_mut();
        let edges = state.as_mut()?;
        std::mem::replace(&mut edges.swept, key)
    })
}

/// A formula pulled through a runtime read joins the active component only if
/// its evaluation reads a member back. Ordinary upstream formulas stay cached.
/// A pulled loop is swept once more by itself, and there a formula also reads
/// the members that had not joined when it first ran.
/// Only iterating passes call it, so it stays out of the read path.
#[inline(never)]
pub(super) fn record_iteration_read(key: AbsCellKey) {
    BACK_EDGES.with(|slot| {
        let mut state = slot.borrow_mut();
        let Some(edges) = state.as_mut() else {
            return;
        };
        let Some(active) = &mut edges.active else {
            return;
        };
        if !active.members.contains(&key) {
            return;
        }

        for &reader in edges.path.iter().chain(&edges.swept) {
            if active.members.insert(reader) {
                active.joined.push(reader);
            }
        }
    });
}

/// Moves the formulas that joined the active component during a sweep into
/// `members`. Whether any did.
fn take_joined_members(members: &mut Vec<AbsCellKey>) -> bool {
    BACK_EDGES.with(|slot| {
        let mut state = slot.borrow_mut();
        let Some(active) = state.as_mut().and_then(|edges| edges.active.as_mut()) else {
            return false;
        };
        let joined = !active.joined.is_empty();
        members.append(&mut active.joined);
        joined
    })
}

impl CellStore {
    /// The value a runtime reference reads from a formula still on the
    /// evaluation path: its previous value while the pass iterates.
    pub(super) fn back_edge_value(&self, key: AbsCellKey) -> EvalResult {
        if join_loop_from(key) {
            self.starting_value(key)
        } else {
            Value::Error(FormulaError::Circular)
        }
    }

    /// What a formula showed before this pass, where iteration starts: 0
    /// for a circular reference a pass without iteration left, as in Excel,
    /// and for one that waited: from `#GETTING_DATA`, its loop would wait in
    /// every sweep, also once everything is loaded.
    pub(super) fn starting_value(&self, key: AbsCellKey) -> EvalResult {
        let local = key.local();
        let Some(sheet) = self.sheets.get(key.sheet.index()) else {
            return Value::Number(0.0);
        };
        let (row, column) = (usize_from_u32(local.0), usize_from_u32(local.1));
        if !sheet.cells.contains_cell(row, column) {
            return Value::Number(0.0);
        }

        let error =
            formula_error_with_entry(sheet, local, sheet.formulas.get(local, &self.formula_slots));
        if error == Some(FormulaError::Loading) {
            return Value::Number(0.0);
        }

        let index = sheet.cells.index(row, column);
        cached_formula_value(sheet, &self.strings, index, error)
    }

    /// The circular references among the formulas that show one, as one
    /// run per loop: its cell count, then each cell's sheet, row and column,
    /// in row-major order. A formula that only reads a loop is in none of them.
    pub(crate) fn circular_loops(&mut self) -> Vec<u32> {
        let mut runs = Vec::new();
        let mut push = |mut cells: Vec<AbsCellKey>| {
            sort_cells_row_major(&mut cells);
            runs.push(u32::try_from(cells.len()).unwrap_or(u32::MAX));
            for cell in cells {
                runs.extend([cell.sheet.raw(), cell.row, cell.column]);
            }
        };

        // One that iterates is no circular reference; its formulas hold a value.
        let shows_0 = |formulas: &&Vec<FormulaId>| {
            let mut ids = formulas.iter();
            !self.circular.is_iterating() || ids.any(|&id| self.circular.formulas().contains(id))
        };
        let through_spills: Vec<_> = self.circular.spill_loops().iter().filter(shows_0).collect();
        for formulas in &through_spills {
            let cells = formulas
                .iter()
                .filter_map(|&id| self.formula_slots.location(id));
            push(cells.collect());
        }
        let is_listed: FxHashSet<FormulaId> =
            through_spills.iter().copied().flatten().copied().collect();
        if self.circular.formulas().is_empty() {
            return runs;
        }

        // Removed formulas leave the set before their ids are freed.
        let mut cyclic: Vec<AbsCellKey> = self
            .circular
            .formulas()
            .ids()
            .filter(|id| !is_listed.contains(id))
            .filter_map(|id| self.formula_slots.location(id))
            .collect();
        sort_cells_row_major(&mut cyclic);
        let chosen = self.chosen_circular_reads();
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let edges = SpillEdges {
            reach: &Rectangles::new(Vec::new()),
            chosen: &chosen,
            counts: Counts::Proven,
        };

        let slots = &self.formula_slots;
        let components = circular_components(&self.sheets, slots, index, &cyclic, Some(edges));
        for (members, circular) in components.iter() {
            if !circular {
                continue;
            }
            push(members.to_vec());
        }
        runs
    }

    /// The circular formulas that each circular formula with OFFSET or
    /// INDIRECT reads. It runs them once more, with every circular formula as
    /// one without a result yet, so the run collects those it meets.
    fn chosen_circular_reads(&self) -> ChosenReads {
        let mut circular = FormulaWork::default();
        for id in self.circular.formulas().ids() {
            circular.insert(id);
        }
        let run = |id: FormulaId| {
            let entry = self.formula_slots.get(id)?;
            if !entry.reads_at_runtime() {
                return None;
            }
            let mut results = FormulaResults::default();
            let mut pass = EvalPass {
                affected: &circular,
                results: &mut results,
            };
            self.eval_formula_body(id, &mut pass);
            let read = results.unfinished.take_missing();
            let cells = read.keys(&self.formula_slots);
            let reads = RuntimeReads {
                ranges: cells.map(CellRange::of_cell).collect(),
                merged: false,
            };
            Some((id, reads))
        };
        circular.ids().filter_map(run).collect()
    }

    /// Whether the formula's result is one value. A spilling formula keeps
    /// the circular result the order walk gave it: the spill loop installed its range
    /// before the scalar formulas settle. A runtime reference that resolved
    /// to one cell owns no range and iterates like any scalar formula.
    fn is_scalar_formula(&self, key: AbsCellKey) -> bool {
        let local = key.local();
        self.sheets.get(key.sheet.index()).is_some_and(|sheet| {
            sheet
                .formulas
                .get(local, &self.formula_slots)
                .is_some_and(|entry| {
                    !entry.produces_array()
                        || (entry.has_spill_refs() && sheet.spill.installed(local).is_none())
                })
        })
    }

    /// Settles the formulas that the order walk marked circular. A circular
    /// component of scalar formulas iterates; one with a spilling formula
    /// stays circular and shows 0. The formulas that only read a component run once,
    /// when `evaluate_readers` is set. Before spill installation the caller
    /// leaves them unevaluated: they may read spill cells that do not exist
    /// yet. Their circular results are still pulled, not written,
    /// so the cells hold the values each component starts from.
    #[inline(never)]
    pub(super) fn settle_circular_references(
        &mut self,
        affected: &FormulaWork,
        results: &mut FormulaResults,
        limits: IterationLimits,
        evaluate_readers: bool,
    ) {
        // Only the walk's circular results wait in the pulled list here.
        let mut cyclic_ids = FormulaBits::default();
        while let Some((id, _)) = results.pop_pulled() {
            cyclic_ids.insert(id);
        }
        // In the order `affected` selected them.
        let cyclic: Vec<AbsCellKey> = affected
            .ids()
            .filter(|&id| cyclic_ids.contains(id))
            .filter_map(|id| self.formula_slots.location(id))
            .collect();

        // A pass applies the index before it seeds cycle errors.
        let Some(index) = self.graph.index() else {
            return;
        };
        let components =
            circular_components(&self.sheets, &self.formula_slots, index, &cyclic, None);
        for (members, circular) in components.iter() {
            if circular && members.iter().all(|&key| self.is_scalar_formula(key)) {
                self.iterate_component(members, affected, results, limits);
            } else if circular || evaluate_readers {
                self.settle_component(members, circular, affected, results);
            } else {
                // An acyclic component keeps its values unless the pass
                // evaluates readers here.
            }
        }
    }

    /// Settles the `members` of a component that does not iterate: the
    /// members of a circular one show 0, and the scalar readers of
    /// one are evaluated.
    fn settle_component(
        &mut self,
        members: &[AbsCellKey],
        circular: bool,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        for &key in members {
            let Some(id) = self.formula_id(key) else {
                continue;
            };
            if circular {
                self.settle_result(id, Value::Error(FormulaError::Circular), results);
            } else if self.is_scalar_formula(key) {
                self.evaluate_one(id, affected, results);
            } else {
                // A reader that spills keeps its value.
            }
        }
    }

    /// Sweeps one circular component until it converges or the iteration
    /// limit is spent. Each member's new value is written before the next
    /// member reads it, so a sweep costs one evaluation per member.
    #[inline(never)]
    fn iterate_component(
        &mut self,
        component: &[AbsCellKey],
        affected: &FormulaWork,
        results: &mut FormulaResults,
        limits: IterationLimits,
    ) {
        let mut members = component.to_vec();
        BACK_EDGES.with(|state| {
            if let Some(edges) = state.borrow_mut().as_mut() {
                edges.active = Some(ActiveComponent {
                    members: members.iter().copied().collect(),
                    joined: Vec::new(),
                });
            }
        });
        for &key in &members {
            if let Some(id) = self.formula_id(key) {
                let start = self.starting_value(key);
                self.settle_result(id, start, results);
            }
        }

        for _ in 0..limits.max_iterations {
            let mut converged = true;
            for &key in &members {
                converged &= self.sweep_member(key, affected, results, limits);
            }
            converged &= !take_joined_members(&mut members);
            if converged {
                break;
            }
        }
        BACK_EDGES.with(|state| {
            if let Some(edges) = state.borrow_mut().as_mut() {
                edges.active = None;
            }
        });
    }

    /// Evaluates `key` once in a sweep of [`Self::iterate_component`] and
    /// settles its new value. Whether the value moved less than `limits`
    /// allow.
    pub(super) fn sweep_member(
        &mut self,
        key: AbsCellKey,
        affected: &FormulaWork,
        results: &mut FormulaResults,
        limits: IterationLimits,
    ) -> bool {
        let Some(id) = self.formula_id(key) else {
            return true;
        };
        let next = self.run_formula(id, affected, results);
        let (row, column) = key.local();
        let current = {
            let mut pass = EvalPass { affected, results };
            let at = EvalAt::new(key.sheet, 0);
            self.eval_at(at, usize_from_u32(row), usize_from_u32(column), &mut pass)
        };
        let converged = !limits.moved(&current, &next);
        self.flush_pulled(results);
        self.settle_result(id, next, results);
        converged
    }

    /// Evaluates `member` once more for [`Self::finish_runtime_formula`] and
    /// keeps its new pulled value. Whether the value moved less than `limits`
    /// allow; `None` when `member` refuted a guess, so its loop is void.
    fn resweep_member(
        &mut self,
        member: AbsCellKey,
        affected: &FormulaWork,
        results: &mut FormulaResults,
        limits: IterationLimits,
    ) -> Option<bool> {
        let id = self.formula_id(member)?;
        let enclosing = replace_swept(Some(member));
        let next = self.run_formula(id, affected, results);
        replace_swept(enclosing);
        if !results.unfinished.is_run_complete() {
            return None;
        }
        let Some(current) = results.pulled_mut(id) else {
            return Some(true);
        };
        let converged = !limits.moved(current, &next);
        *current = next;
        Some(converged)
    }

    /// Ends the evaluation of `key`. When `key` heads a component that a
    /// back edge found, the component iterates now, before any downstream
    /// reader returns, and the result is the head's settled value.
    /// Discovery already evaluated each member once. Otherwise `None`, also
    /// when a member refuted a guess: the loop then has no results.
    pub(super) fn finish_runtime_formula(
        &mut self,
        key: AbsCellKey,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> Option<EvalResult> {
        let pending = BACK_EDGES.with(|slot| {
            let mut state = slot.borrow_mut();
            let edges = state.as_mut()?;
            let finished = edges.path.pop();
            debug_assert_eq!(
                finished,
                Some(key),
                "the finished key is the last one on the path"
            );
            if !edges.pending.contains(&key)
                || edges
                    .path
                    .iter()
                    .any(|member| edges.pending.contains(member))
            {
                return None;
            }
            Some(std::mem::take(&mut edges.pending))
        })?;
        let mut members: Vec<_> = pending.into_iter().collect();
        sort_cells_row_major(&mut members);
        let limits = self.circular.limits()?;
        let swept = self.resweep_members(&members, affected, results, limits);
        if swept.is_none() {
            let ids = members.iter().filter_map(|&member| self.formula_id(member));
            ids.for_each(|id| results.unsettle(id));
            return None;
        }

        results.pulled(self.formula_id(key)?).cloned()
    }

    /// Sweeps the pulled `members` of a loop until they converge or the limit
    /// is spent. `None` when one refuted a guess.
    fn resweep_members(
        &mut self,
        members: &[AbsCellKey],
        affected: &FormulaWork,
        results: &mut FormulaResults,
        limits: IterationLimits,
    ) -> Option<()> {
        for _ in 1..limits.max_iterations {
            let mut converged = true;
            for &member in members {
                converged &= self.resweep_member(member, affected, results, limits)?;
            }
            if converged {
                break;
            }
        }
        Some(())
    }
}
