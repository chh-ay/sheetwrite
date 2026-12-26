//! The per-node state of the dependency walks.

use super::*;

/// A walk's state per node: per formula by its position in the walk, and per
/// range group in the order the walk reaches it (parallel to
/// `ranges.members`). The order walk and the component walk share it.
pub(super) struct NodeStates<'a, T> {
    formulas: Vec<T>,
    ranges: &'a mut GroupMarks,
    range_states: Vec<T>,
}

impl<'a, T: Copy> NodeStates<'a, T> {
    pub(super) fn new(initial: T, formulas: usize, ranges: &'a mut GroupMarks) -> Self {
        Self {
            formulas: vec![initial; formulas],
            ranges,
            range_states: Vec::new(),
        }
    }

    /// States that start per formula, from `formulas` in walk order.
    pub(super) const fn from_formulas(formulas: Vec<T>, ranges: &'a mut GroupMarks) -> Self {
        Self {
            formulas,
            ranges,
            range_states: Vec::new(),
        }
    }

    pub(super) fn get(&self, node: DependencyNode) -> Option<T> {
        match node {
            DependencyNode::Formula(position) => self.formulas.get(position).copied(),
            DependencyNode::Range(group) => self
                .ranges
                .position(group)
                .and_then(|slot| self.range_states.get(slot).copied()),
        }
    }

    pub(super) fn set(&mut self, node: DependencyNode, state: T) {
        match node {
            DependencyNode::Formula(position) => {
                if let Some(stored) = self.formulas.get_mut(position) {
                    *stored = state;
                }
            }
            DependencyNode::Range(group) => match self.ranges.position(group) {
                Some(slot) => self.range_states[slot] = state,
                None => {
                    if self.ranges.insert(group).is_some() {
                        self.range_states.push(state);
                    }
                }
            },
        }
    }
}
