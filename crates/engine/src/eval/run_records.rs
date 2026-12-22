//! What a pass that orders spills remembers of each run: the ranges OFFSET and
//! INDIRECT resolved to, which no index lists, and the host calls, so that a
//! second run repeats none.

use rustc_hash::FxHashMap;

use super::{ranges_intersect, sheet_envelopes};
use crate::formula_slots::FormulaId;
use crate::sheet_handle::SheetHandle;
use crate::types::{CellRange, FormulaEntry};

#[cfg(feature = "host-functions")]
use super::custom::CustomArgument;
#[cfg(feature = "host-functions")]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RuntimeRead {
    Exact,
    Possible,
}

type Block = (SheetHandle, u32, u32);

/// `None` for a range over more than [`INDEXED_BLOCKS`].
fn blocks_of(range: CellRange) -> Option<impl Iterator<Item = Block>> {
    let rows = range.row_start.div_euclid(BLOCK_ROWS)..=range.row_end.div_euclid(BLOCK_ROWS);
    let columns =
        range.col_start.div_euclid(BLOCK_COLUMNS)..=range.col_end.div_euclid(BLOCK_COLUMNS);
    let row_count = rows.end() - rows.start() + 1;
    let column_count = columns.end() - columns.start() + 1;
    (row_count.saturating_mul(column_count) <= INDEXED_BLOCKS).then(|| {
        rows.flat_map(move |row| {
            columns
                .clone()
                .map(move |column| (range.sheet, row, column))
        })
    })
}

#[cfg(feature = "host-functions")]
struct HostCall {
    name: String,
    arguments: Vec<CustomArgument>,
    result: Value,
}

struct Run {
    formula: FormulaId,
    reads: RuntimeReads,
    #[cfg(feature = "host-functions")]
    host_calls: usize,
}

#[derive(Default)]
pub(crate) struct RunRecords {
    /// The evaluation path, innermost last.
    running: Vec<Run>,
    reads: FxHashMap<FormulaId, RuntimeReads>,
    /// Entries of earlier runs stay, so a lookup checks the formula's ranges.
    blocks: FxHashMap<Block, Vec<FormulaId>>,
    /// Formulas with a runtime range over too many blocks.
    wide_readers: Vec<FormulaId>,
    #[cfg(feature = "host-functions")]
    host_calls: FxHashMap<FormulaId, Vec<HostCall>>,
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
            #[cfg(feature = "host-functions")]
            host_calls: 0,
        });
    }

    pub(super) fn end(&mut self) {
        let Some(Run { formula, reads, .. }) = self.running.pop() else {
            debug_assert!(false, "a run ends only after it began");
            return;
        };
        if reads.ranges.is_empty() {
            self.reads.remove(&formula);
            return;
        }
        for &range in &reads.ranges {
            let Some(blocks) = blocks_of(range) else {
                add_reader(&mut self.wide_readers, formula);
                continue;
            };
            for block in blocks {
                add_reader(self.blocks.entry(block).or_default(), formula);
            }
        }
        self.reads.insert(formula, reads);
    }

    pub(super) fn read(&mut self, range: CellRange) {
        if let Some(run) = self.running.last_mut() {
            run.reads.add(range);
        }
    }

    pub(super) fn reads_of(&self, formula: FormulaId) -> &[CellRange] {
        self.reads
            .get(&formula)
            .map(|reads| reads.ranges.as_slice())
            .unwrap_or_default()
    }

    /// A formula can come more than once.
    pub(super) fn for_each_reader(
        &self,
        cells: CellRange,
        mut visit: impl FnMut(FormulaId, RuntimeRead),
    ) {
        let mut visit_if_read = |&formula: &FormulaId| {
            if let Some(reads) = self.reads.get(&formula).filter(|reads| reads.meets(cells)) {
                let certainty = if reads.is_merged {
                    RuntimeRead::Possible
                } else {
                    RuntimeRead::Exact
                };
                visit(formula, certainty);
            }
        };
        if self.reads.is_empty() {
            return;
        }
        let Some(blocks) = blocks_of(cells) else {
            self.reads.keys().for_each(visit_if_read);
            return;
        };
        for block in blocks {
            self.blocks
                .get(&block)
                .into_iter()
                .flatten()
                .for_each(&mut visit_if_read);
        }
        self.wide_readers.iter().for_each(visit_if_read);
    }

    /// The result of the same call at the same place in the formula's last run.
    #[cfg(feature = "host-functions")]
    pub(super) fn repeated_host_call(
        &mut self,
        name: &str,
        arguments: &[CustomArgument],
    ) -> Option<Value> {
        let run = self.running.last_mut()?;
        let call = self.host_calls.get(&run.formula)?.get(run.host_calls)?;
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
    #[cfg(feature = "host-functions")]
    pub(super) fn keep_host_call(
        &mut self,
        name: &str,
        arguments: Vec<CustomArgument>,
        result: &Value,
    ) {
        let Some(run) = self.running.last_mut() else {
            return;
        };
        let calls = self.host_calls.entry(run.formula).or_default();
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
