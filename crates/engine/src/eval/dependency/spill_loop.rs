//! The formulas of a circular reference that runs through a spill's cells.
//! No dependency index lists such a loop, because which cells a spill covers
//! is a result.

use super::*;
use crate::eval::RunRecords;
use crate::types::CellKey;

/// A formula of a loop and its cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct LoopMember {
    pub(in crate::eval) id: FormulaId,
    pub(in crate::eval) cell: AbsCellKey,
}

/// `start` and the formulas among `reached` that it reads, directly, through
/// each other or through the cells their spills cover. When `start` reaches
/// all of `reached`, these are the loops through `start`. In row-major order,
/// sheet by sheet.
pub(in crate::eval) fn loop_members(
    inputs: WalkInputs<'_>,
    runs: &RunRecords,
    start: LoopMember,
    reached: &[FormulaId],
) -> Vec<LoopMember> {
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
    while let Some(&LoopMember { id, .. }) = walk.members.get(next) {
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

    let mut members = walk.members;
    members.sort_unstable_by_key(|member| {
        let AbsCellKey { sheet, row, column } = member.cell;
        (sheet, row, column)
    });
    members
}

fn installed_range(inputs: WalkInputs<'_>, id: FormulaId) -> Option<CellRange> {
    let anchor = inputs.slots.location(id)?;
    let sheet = inputs.sheets.get(anchor.sheet.index())?;
    let range = sheet.spill.installed(anchor.local())?;
    Some(range.on_sheet(anchor.sheet))
}

struct LoopWalk<'a> {
    inputs: WalkInputs<'a>,
    /// The reached formulas that are not members yet.
    remaining: FormulaBits,
    /// The cells that the reached spills cover.
    spills: Vec<(FormulaId, CellRange)>,
    members: Vec<LoopMember>,
}

impl LoopWalk<'_> {
    /// Adds the remaining formulas in `range` and those that spill into it.
    fn add_in(&mut self, range: CellRange) {
        if let Some(sheet) = self.inputs.sheets.get(range.sheet.index()) {
            let mut from: CellKey = (0, 0);
            while let Some(((row, column), id)) = sheet
                .formulas
                .find_in(range, from, |_, id| self.remaining.contains(id))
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
            self.members.push(LoopMember { id, cell });
        }
    }
}
