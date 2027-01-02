//! The loops that the workbook lists, found again outside a pass.
//!
//! Most formulas read all that they name, so their references tell what they read. One
//! that chooses, as IF does, runs once to show it.

use std::ops::Range;

use rustc_hash::FxHashSet;

use super::circles;
use crate::calc::{Ast, Func};
use crate::eval::branches::chooses_arguments;
use crate::eval::recompute::spill_cells;
use crate::eval::unfinished::LoopStart;
use crate::eval::EvalPass;
use crate::formula_slots::{FormulaId, FormulaMap, FormulaResults, FormulaWork};
use crate::sorting::{key96, sort_by_key96};
use crate::store::edits::rule_formulas::names_all;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellRange};

/// Sheet, line, and place in the line.
type SortedCell = [u32; 3];

/// Formulas sorted by their cells, as the leaves of a binary tree whose inner nodes read
/// both their halves. So an area leads to its formulas through a few nodes, however many
/// formulas read it.
struct AreaTree {
    /// Whether the lines are rows. An area is searched line by line.
    is_by_row: bool,
    /// Each formula with its node.
    leaves: Vec<(SortedCell, usize)>,
    /// The place of each node among the leaves.
    places: Vec<usize>,
    first_inner: usize,
}

impl AreaTree {
    /// Adds the inner nodes to `reads`, which has one node for each of `cells` so far.
    fn grow(cells: &[AbsCellKey], is_by_row: bool, reads: &mut Vec<Vec<usize>>) -> Self {
        let sorted = cells.iter().map(|cell| {
            let sheet = cell.sheet.raw();
            if is_by_row {
                [sheet, cell.row, cell.column]
            } else {
                [sheet, cell.column, cell.row]
            }
        });
        let mut leaves: Vec<(SortedCell, usize)> = sorted.zip(0..).collect();
        sort_by_key96(&mut leaves, |&([sheet, line, place], _)| {
            key96(sheet, line, place)
        });
        let mut places = vec![0; leaves.len()];
        for (place, &(_, node)) in leaves.iter().enumerate() {
            places[node] = place;
        }

        let tree = Self {
            is_by_row,
            leaves,
            places,
            first_inner: reads.len(),
        };
        reads.push(Vec::new());
        reads.extend(
            (1..tree.leaves.len()).map(|at| vec![tree.node(2 * at), tree.node(2 * at + 1)]),
        );
        tree
    }

    /// The node at `at`: node 1 is the root, `2 * at` and the next one are the halves of
    /// `at`, and the leaves come last.
    fn node(&self, at: usize) -> usize {
        let count = self.leaves.len();
        if at < count {
            self.first_inner + at
        } else {
            self.leaves[at - count].1
        }
    }

    /// Adds nodes to `found` that lead to exactly the leaves of `span`.
    fn add_span(&self, span: Range<usize>, found: &mut Vec<usize>) {
        let count = self.leaves.len();
        let (mut from, mut to) = (span.start + count, span.end + count);
        while from < to {
            if from % 2 == 1 {
                found.push(self.node(from));
                from += 1;
            }
            if to % 2 == 1 {
                to -= 1;
                found.push(self.node(to));
            }
            from /= 2;
            to /= 2;
        }
    }

    fn add_area(&self, area: CellRange, found: &mut Vec<usize>) {
        let rows = (area.row_start, area.row_end);
        let columns = (area.col_start, area.col_end);
        let (lines, places) = if self.is_by_row {
            (rows, columns)
        } else {
            (columns, rows)
        };
        let sheet = area.sheet.raw();
        let first_from = |cell: SortedCell| self.leaves.partition_point(|&(leaf, _)| leaf < cell);
        let mut line = lines.0;
        loop {
            let from = first_from([sheet, line, places.0]);
            let next = self.leaves.get(from).map(|&(leaf, _)| leaf);
            let Some([_, next_line, _]) =
                next.filter(|leaf| leaf[0] == sheet && leaf[1] <= lines.1)
            else {
                return;
            };
            if next_line == line {
                self.add_span(from..first_from([sheet, line, places.1 + 1]), found);
                line += 1;
            } else {
                line = next_line;
            }
        }
    }

    /// Adds nodes to `found` that lead to exactly `nodes`.
    fn add_nodes(&self, nodes: impl Iterator<Item = usize>, found: &mut Vec<usize>) {
        let mut places: Vec<usize> = nodes.map(|node| self.places[node]).collect();
        places.sort_unstable();
        for span in places.chunk_by(|before, after| before + 1 == *after) {
            self.add_span(span[0]..span[0] + span.len(), found);
        }
    }
}

/// Whether a formula reads all cells that it names, whatever they hold.
fn reads_all_it_names(ast: &Ast) -> bool {
    names_all(ast) && !chooses(ast)
}

/// Whether the values decide which references `ast` reads.
fn chooses(ast: &Ast) -> bool {
    if let Ast::Func(function, arguments, _) = ast {
        if matches!(function, Func::Match | Func::VLookup | Func::HLookup) {
            return true;
        }
        if chooses_arguments(*function) {
            // The first argument is read in any case.
            let mut others = arguments.iter().skip(1);
            return others.any(has_reference) || arguments.first().is_some_and(chooses);
        }
    }
    ast.any_child(&mut chooses)
}

fn has_reference(ast: &Ast) -> bool {
    matches!(
        ast,
        Ast::Cell(..) | Ast::AbsCell(..) | Ast::Range(..) | Ast::AbsRange(..)
    ) || ast.any_child(&mut has_reference)
}

impl CellStore {
    /// The loops that `formulas` form with each other, by the values that they have at
    /// `start`.
    pub(in crate::eval) fn loops_among(
        &mut self,
        formulas: &FormulaWork,
        start: LoopStart,
    ) -> Vec<Vec<FormulaId>> {
        let mut results = FormulaResults::default();
        results.spill_pass().spills = self.spills_of(formulas);
        let draws = self.random.replace_state(0);
        let ids: Vec<FormulaId> = formulas.ids().collect();
        let cells: Vec<AbsCellKey> = formulas.keys(&self.formula_slots).collect();
        debug_assert_eq!(ids.len(), cells.len(), "a formula of the loops is gone");
        let mut nodes = FormulaMap::default();
        for (node, &id) in ids.iter().enumerate() {
            nodes.get_or_insert(id, node);
        }

        let mut reads = vec![Vec::new(); ids.len()];
        let by_row = AreaTree::grow(&cells, true, &mut reads);
        let by_column = AreaTree::grow(&cells, false, &mut reads);
        let tree_for = |area: CellRange| {
            let is_tall = area.row_end - area.row_start > area.col_end - area.col_start;
            if is_tall {
                &by_column
            } else {
                &by_row
            }
        };
        // A spill that shows 0 fills none, so the list of a workbook has none of these.
        let filled: Vec<(usize, CellRange)> = (0..)
            .zip(&ids)
            .filter_map(|(node, &id)| Some((node, self.held_cells(id)?)))
            .collect();
        for (node, &id) in ids.iter().enumerate() {
            let mut found = Vec::new();
            let entry = self.formula_slots.get(id);
            let reads_all =
                entry.filter(|known| known.ast.as_ref().is_some_and(reads_all_it_names));
            let areas = reads_all.into_iter().flat_map(|known| {
                let named = known.reads.cells.iter().copied().map(CellRange::of_cell);
                named.chain(known.reads.ranges.iter().copied())
            });
            for area in areas {
                tree_for(area).add_area(area, &mut found);
                let fillers = filled.iter().filter(|(_, cells)| cells.meets(area));
                by_column.add_nodes(fillers.map(|&(filler, _)| filler), &mut found);
            }
            if reads_all.is_none() {
                let mut pass = EvalPass {
                    affected: formulas,
                    results: &mut results,
                };
                let run = self.search_run(id, start, Default::default(), &mut pass);
                let read = run.read.ids().filter_map(|read| nodes.get(read).copied());
                by_column.add_nodes(read, &mut found);
            }
            reads[node] = found;
        }

        let to_formulas = |circle: Vec<usize>| -> Vec<FormulaId> {
            let nodes = circle.into_iter();
            nodes.filter_map(|node| ids.get(node).copied()).collect()
        };
        let mut loops: Vec<Vec<FormulaId>> = circles(&reads).into_iter().map(to_formulas).collect();

        // A spill over cells that it reads was refused, so no run above meets them.
        let in_loop: FxHashSet<FormulaId> = loops.iter().flatten().copied().collect();
        for (&id, &cell) in ids
            .iter()
            .zip(&cells)
            .filter(|(id, _)| !in_loop.contains(id))
        {
            let refused = self.sheets[cell.sheet].spill.attempt(cell.local());
            let wanted = refused.map(|range| spill_cells(cell.sheet, range));
            if wanted.is_some_and(|area| self.reads_own_cells(id, area, formulas, &mut results)) {
                loops.push(vec![id]);
            }
        }
        self.random.replace_state(draws);
        loops
    }
}
