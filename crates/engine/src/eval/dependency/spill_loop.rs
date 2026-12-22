//! Circular references that run through a spill's cells. No dependency index
//! lists them, because which cells a spill covers is a result.

use super::*;
use crate::eval::{ranges_intersect, spilled_cells, RunRecords};
use crate::types::CellKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct FormulaCell {
    pub(in crate::eval) id: FormulaId,
    pub(in crate::eval) cell: AbsCellKey,
}

/// `start` and the formulas among `reached` that it reads, directly, through
/// each other or through spilled cells, in row-major order.
pub(in crate::eval) fn loop_members(
    inputs: WalkInputs<'_>,
    runs: &RunRecords,
    start: FormulaCell,
    reached: &[FormulaId],
) -> Vec<FormulaCell> {
    let mut remaining = FormulaBits::default();
    for &id in reached {
        remaining.insert(id);
    }
    remaining.remove(start.id);
    let mut walk = LoopWalk {
        inputs,
        remaining,
        spills: reached
            .iter()
            .filter_map(|&id| installed_range(inputs, id).map(|range| (id, range)))
            .collect(),
        members: vec![start],
    };

    let mut next = 0;
    while let Some(&FormulaCell { id, .. }) = walk.members.get(next) {
        next += 1;
        let Some(entry) = inputs.slots.get(id) else {
            continue;
        };
        for &cell in &entry.reads.cells {
            walk.add_in(CellRange::cell(cell));
        }
        for &range in entry.reads.ranges.iter().chain(runs.reads_of(id)) {
            walk.add_in(range);
        }
    }

    let mut cells: Vec<AbsCellKey> = walk.members.iter().map(|member| member.cell).collect();
    sort_cells_row_major(&mut cells);
    let formula_at = |cell: AbsCellKey| {
        let id = inputs.sheets[cell.sheet.index()]
            .formulas
            .id(cell.local())?;
        Some(FormulaCell { id, cell })
    };
    cells.into_iter().filter_map(formula_at).collect()
}

fn installed_range(inputs: WalkInputs<'_>, id: FormulaId) -> Option<CellRange> {
    let anchor = inputs.slots.location(id)?;
    let sheet = inputs.sheets.get(anchor.sheet.index())?;
    let range = sheet.spill.installed(anchor.local())?;
    Some(spilled_cells(anchor.sheet, range))
}

struct LoopWalk<'a> {
    inputs: WalkInputs<'a>,
    remaining: FormulaBits,
    spills: Vec<(FormulaId, CellRange)>,
    members: Vec<FormulaCell>,
}

impl LoopWalk<'_> {
    fn add_in(&mut self, range: CellRange) {
        if let Some(sheet) = self.inputs.sheets.get(range.sheet.index()) {
            let mut from: CellKey = (0, 0);
            while let Some(((row, column), id)) = sheet
                .formulas
                .find_in(range, from, &|id| self.remaining.contains(id))
            {
                self.add(id);
                from = (row + 1, column);
            }
        }
        let mut position = 0;
        while let Some(&(id, covered)) = self.spills.get(position) {
            if ranges_intersect(covered, range) {
                self.spills.swap_remove(position);
                self.add(id);
            } else {
                position += 1;
            }
        }
    }

    fn add(&mut self, id: FormulaId) {
        if !self.remaining.remove(id) {
            return;
        }
        if let Some(cell) = self.inputs.slots.location(id) {
            self.members.push(FormulaCell { id, cell });
        }
    }
}
