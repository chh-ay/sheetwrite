//! The edges between formulas that the dependency index doesn't hold: to the
//! spills that fill a cell, and to the cells that OFFSET or INDIRECT chose.
//!
//! They are found one by one while a walk needs them. As a list they would
//! be one entry for each pair of a range and a spill in it.

use super::*;
use crate::calculate::formula_slots::FormulaMap;
use crate::calculate::rectangles::Rectangles;
use crate::calculate::reference::RuntimeReads;
use crate::convert::{u32_from_usize, usize_from_u32};

/// What formulas read through OFFSET or INDIRECT when they ran last.
pub(in crate::calculate) type ChosenReads = FormulaMap<RuntimeReads>;

#[derive(Clone, Copy)]
pub(in crate::calculate) struct SpillEdges<'a> {
    /// The cells each spill fills, or may fill.
    pub(in crate::calculate) reach: &'a Rectangles<FormulaId>,
    pub(in crate::calculate) chosen: &'a ChosenReads,
    pub(in crate::calculate) counts: Counts,
}

/// Which edges a walk follows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::calculate) enum Counts {
    /// All of them: they only decide an order.
    Possible,
    /// Those that prove a read. Merged reads cover cells nobody read.
    Proven,
    /// Like [`Self::Proven`], but not from a spill to itself. A spill runs
    /// without its own cells, so such an edge alone closes no loop.
    ProvenOfOthers,
}

/// How far a walk is in the [`SpillEdges`] of a node: which of the areas the
/// node reads, and where in that area's edges.
#[derive(Clone, Copy, Default)]
pub(super) struct SpillEdgePlace {
    area: u32,
    next: u32,
}

impl SpillEdges<'_> {
    /// The next formula that the node of `edges` reads through a spill's
    /// cells or a chosen range.
    #[inline(never)]
    pub(super) fn next(
        self,
        place: &mut SpillEdgePlace,
        edges: &EdgeCursor<'_>,
        slots: &FormulaStore,
        formulas: &WalkFormulas,
    ) -> Option<DependencyNode> {
        let chosen = self.chosen_by(edges.node, formulas);
        // First the spills over each cell, range and chosen range, then the
        // formulas in each chosen range.
        let written = edges.cells.len() + usize::from(edges.range.is_some());
        let filled = written + chosen.len();
        let node_of = |spill| formulas.node(slots.location(spill)?);
        loop {
            let area = usize_from_u32(place.area);
            let from = usize_from_u32(place.next);
            let found = if area < filled {
                let read = match area.checked_sub(written) {
                    Some(at) => chosen[at],
                    None => match edges.cells.get(area) {
                        Some(&cell) => CellRange::of_cell(cell),
                        None => edges.range?,
                    },
                };
                let meeting = self.reach.next_meeting(read, from);
                meeting.map(|(at, spill)| (at, node_of(spill)))
            } else {
                let read = *chosen.get(area - filled)?;
                formulas.next_in(read, from).map(|node| (node, Some(node)))
            };

            let Some((at, node)) = found else {
                *place = SpillEdgePlace {
                    area: place.area + 1,
                    next: 0,
                };
                continue;
            };
            place.next = u32_from_usize(at) + 1;
            let dependency = node.map(DependencyNode::Formula);
            let is_own = self.counts == Counts::ProvenOfOthers && dependency == Some(edges.node);
            if dependency.is_some() && !is_own {
                return dependency;
            }
        }
    }

    fn chosen_by(&self, node: DependencyNode, formulas: &WalkFormulas) -> &[CellRange] {
        // The ranges a formula reads are nodes of their own.
        let DependencyNode::Formula(position) = node else {
            return &[];
        };
        self.chosen
            .get(formulas[position].1)
            .filter(|reads| self.counts == Counts::Possible || !reads.merged)
            .map_or(&[], |reads| &reads.ranges)
    }
}
