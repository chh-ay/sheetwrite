//! A formula's direct reads as the depth and cycle walks follow them.

use super::*;

impl EdgeCursor<'_> {
    /// The next direct read of a formula that leads on in the walked graph.
    /// Only walked formulas can extend a path; other direct reads are values.
    pub(super) fn next_direct_read(
        &mut self,
        slots: &FormulaStore,
        index: &DepIndex,
        formulas: &WalkFormulas,
    ) -> Option<DependencyNode> {
        while let Some(&cell) = self.cells.get(self.next) {
            self.next += 1;
            let leads_on = !self.reads_own_position(slots, formulas, |own| own == cell);
            if let Some(node) = formulas.node(cell).filter(|_| leads_on) {
                return Some(DependencyNode::Formula(node));
            }
        }
        while let Some(&range) = self.ranges.get(self.next - self.cells.len()) {
            self.next += 1;
            let leads_on = !self.reads_own_position(slots, formulas, |own| range.contains(own));
            if let Some(group) = index.find_range_group(range).ok().filter(|_| leads_on) {
                return Some(DependencyNode::Range(group));
            }
        }
        None
    }

    /// Whether a read that `covers` the formula's own cell reads only
    /// positions or formulas there, which is no dependency of the formula on
    /// itself ([`super::super::info::reads_own_value`]). A formula without a
    /// tree counts as reading its value.
    fn reads_own_position(
        &self,
        slots: &FormulaStore,
        formulas: &WalkFormulas,
        covers: impl Fn(AbsCellKey) -> bool,
    ) -> bool {
        let DependencyNode::Formula(position) = self.node else {
            return false;
        };
        let (own, id) = formulas[position];
        covers(own)
            && slots
                .get(id)
                .and_then(|entry| entry.ast.as_ref())
                .is_some_and(|ast| {
                    !super::super::info::reads_own_value(ast, CellRange::of_cell(own))
                })
    }
}
