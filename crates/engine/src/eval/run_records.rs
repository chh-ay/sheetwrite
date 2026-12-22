//! What a pass that orders spills remembers of each run: the ranges OFFSET and
//! INDIRECT resolved to, which no index lists, and the host calls, so that a
//! second run repeats none.

use rustc_hash::FxHashMap;

use super::{ranges_intersect, sheet_envelopes};
use crate::formula_slots::FormulaId;
use crate::sheet_handle::SheetHandle;
use crate::types::{CellRange, FormulaEntry};

use super::custom::CustomArgument;
use crate::types::Value;

/// More merge into one bounding range per sheet: a LAMBDA can resolve a
/// reference for each of a million elements.
const EXACT_RANGES: usize = 4096;

/// About a screen of rows, and few enough columns that neighbouring tables fall
/// in different blocks.
const BLOCK_ROWS: u32 = 64;
const BLOCK_COLUMNS: u32 = 8;

/// A range over more blocks is found by a scan instead.
const INDEXED_BLOCKS: u32 = 64;

#[derive(Default)]
struct RuntimeReads {
    ranges: Vec<CellRange>,
    /// Bounding ranges can cover cells the formula never read.
    is_merged: bool,
}

impl RuntimeReads {
    fn add(&mut self, range: CellRange) {
        if self.ranges.last() == Some(&range) {
            return;
        }
        if self.ranges.len() < EXACT_RANGES {
            self.ranges.push(range);
            return;
        }
        self.ranges = sheet_envelopes(self.ranges.drain(..).chain(std::iter::once(range)));
        self.is_merged = true;
    }

    fn meets(&self, cells: CellRange) -> bool {
        self.ranges
            .iter()
            .any(|&range| ranges_intersect(range, cells))
    }
}

type Block = (SheetHandle, u32, u32);

/// Passes the blocks of `range` to `visit`, unless there are more than
/// [`INDEXED_BLOCKS`]. Returns whether it did.
fn for_each_block(range: CellRange, visit: &mut dyn FnMut(Block)) -> bool {
    let rows = range.row_start.div_euclid(BLOCK_ROWS)..=range.row_end.div_euclid(BLOCK_ROWS);
    let columns =
        range.col_start.div_euclid(BLOCK_COLUMNS)..=range.col_end.div_euclid(BLOCK_COLUMNS);
    let row_count = rows.end() - rows.start() + 1;
    let column_count = columns.end() - columns.start() + 1;
    if row_count.saturating_mul(column_count) > INDEXED_BLOCKS {
        return false;
    }
    for row in rows {
        for column in columns.clone() {
            visit((range.sheet, row, column));
        }
    }
    true
}

struct HostCall {
    name: String,
    arguments: Vec<CustomArgument>,
    result: Value,
}

struct Run {
    formula: FormulaId,
    reads: RuntimeReads,
    host_calls: usize,
}

/// What the last run of a formula did.
#[derive(Default)]
struct RunRecord {
    reads: RuntimeReads,
    host_calls: Vec<HostCall>,
}

#[derive(Default)]
pub(crate) struct RunRecords {
    /// The evaluation path, innermost last.
    running: Vec<Run>,
    finished: FxHashMap<FormulaId, RunRecord>,
    /// Entries of earlier runs stay, so a lookup checks the formula's ranges.
    blocks: FxHashMap<Block, Vec<FormulaId>>,
    /// Formulas with a runtime range over too many blocks.
    wide_readers: Vec<FormulaId>,
}

impl RunRecords {
    /// A name can call the host.
    pub(super) const fn keeps(entry: &FormulaEntry) -> bool {
        entry.has_spill_refs() || entry.uses_names()
    }

    pub(super) fn begin(&mut self, formula: FormulaId) {
        self.running.push(Run {
            formula,
            reads: RuntimeReads::default(),
            host_calls: 0,
        });
    }

    pub(super) fn end(&mut self) {
        let Some(Run { formula, reads, .. }) = self.running.pop() else {
            debug_assert!(false, "a run ends only after it began");
            return;
        };
        for &range in &reads.ranges {
            let is_indexed = for_each_block(range, &mut |block| {
                add_reader(self.blocks.entry(block).or_default(), formula);
            });
            if !is_indexed {
                add_reader(&mut self.wide_readers, formula);
            }
        }
        self.finished.entry(formula).or_default().reads = reads;
    }

    pub(super) fn read(&mut self, range: CellRange) {
        if let Some(run) = self.running.last_mut() {
            run.reads.add(range);
        }
    }

    pub(super) fn reads_of(&self, formula: FormulaId) -> &[CellRange] {
        self.finished
            .get(&formula)
            .map(|record| record.reads.ranges.as_slice())
            .unwrap_or_default()
    }

    /// Passes each formula that read a cell of `cells` to `visit`, perhaps more
    /// than once, and whether it certainly did.
    pub(super) fn for_each_reader(&self, cells: CellRange, visit: &mut dyn FnMut(FormulaId, bool)) {
        if self.blocks.is_empty() && self.wide_readers.is_empty() {
            return;
        }
        let mut visit_readers = |readers: &[FormulaId]| {
            for &formula in readers {
                let record = self.finished.get(&formula);
                if let Some(reads) = record.map(|record| &record.reads) {
                    if reads.meets(cells) {
                        visit(formula, !reads.is_merged);
                    }
                }
            }
        };
        visit_readers(&self.wide_readers);
        let is_indexed = for_each_block(cells, &mut |block| {
            visit_readers(self.blocks.get(&block).map_or(&[], Vec::as_slice));
        });
        if !is_indexed {
            for readers in self.blocks.values() {
                visit_readers(readers);
            }
        }
    }

    /// The result of the same call at the same place in the formula's last run.
    pub(super) fn repeated_host_call(
        &mut self,
        name: &str,
        arguments: &[CustomArgument],
    ) -> Option<Value> {
        let run = self.running.last_mut()?;
        let call = self
            .finished
            .get(&run.formula)?
            .host_calls
            .get(run.host_calls)?;
        let is_same = call.name == name
            && call.arguments.len() == arguments.len()
            && call
                .arguments
                .iter()
                .zip(arguments)
                .all(|(earlier, now)| earlier.is_same(now));
        is_same.then(|| {
            run.host_calls += 1;
            call.result.clone()
        })
    }

    /// Drops the calls the last run made from here on: they followed another call.
    pub(super) fn keep_host_call(
        &mut self,
        name: &str,
        arguments: Vec<CustomArgument>,
        result: &Value,
    ) {
        let Some(run) = self.running.last_mut() else {
            return;
        };
        let calls = &mut self.finished.entry(run.formula).or_default().host_calls;
        calls.truncate(run.host_calls);
        calls.push(HostCall {
            name: name.to_owned(),
            arguments,
            result: result.clone(),
        });
        run.host_calls += 1;
    }
}

fn add_reader(readers: &mut Vec<FormulaId>, formula: FormulaId) {
    if readers.last() != Some(&formula) {
        readers.push(formula);
    }
}
