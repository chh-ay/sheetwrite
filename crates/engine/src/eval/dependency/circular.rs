//! Circular references: the strongly connected components of the formulas
//! the order walk reported as circular, in the order iteration calculates them.

use rustc_hash::FxHashMap;

use super::*;

/// The cells that formulas read through OFFSET or INDIRECT, which their
/// written references don't tell.
pub(in crate::eval) type ChosenReads = FxHashMap<AbsCellKey, Vec<AbsCellKey>>;

/// Strongly connected components of the formulas in `cyclic`, the formulas the
/// order walk reported as circular: the members of circular references and the
/// formulas reading them. Components come in evaluation order, each after
/// every component it reads.
pub(in crate::eval) struct CircularComponents {
    /// Every formula of `cyclic`, grouped by component.
    formulas: Vec<AbsCellKey>,
    /// Per component: where its formulas end in `formulas`, and whether it is
    /// circular (more than one node, or a formula that reads itself).
    ends: Vec<(usize, bool)>,
}

impl CircularComponents {
    /// Each component's formulas and whether they form a circular reference.
    pub(in crate::eval) fn iter(&self) -> impl Iterator<Item = (&[AbsCellKey], bool)> {
        let mut start = 0;
        self.ends.iter().map(move |&(end, circular)| {
            let members = &self.formulas[start..end];
            start = end;
            (members, circular)
        })
    }
}

#[derive(Clone, Copy)]
enum ComponentState {
    Unvisited,
    /// On the component stack, with its discovery index.
    Open(u32),
    Closed,
}

struct ComponentFrame<'a> {
    edges: EdgeCursor<'a>,
    chosen: std::slice::Iter<'a, AbsCellKey>,
    index: u32,
    low_link: u32,
    reads_itself: bool,
}

/// Tarjan's algorithm over the walk graph, restricted to `cyclic` and the
/// ranges they read, with an explicit stack for the same reason as the depth
/// walk. One pass: O(formulas + ranges + edges) time and one entry per node.
struct ComponentWalk<'a> {
    slots: &'a FormulaStore,
    index: &'a DepIndex,
    states: NodeStates<'a, ComponentState>,
    formulas: WalkFormulas,
    chosen: &'a ChosenReads,
    /// Entered nodes not yet assigned to a component.
    open: Vec<DependencyNode>,
    stack: Vec<ComponentFrame<'a>>,
    discovered: u32,
}

impl ComponentWalk<'_> {
    fn enter(&mut self, node: DependencyNode) {
        let index = self.discovered;
        self.discovered += 1;
        self.states.set(node, ComponentState::Open(index));
        self.open.push(node);
        let chosen = match node {
            DependencyNode::Formula(position) => self.chosen.get(&self.formulas[position].0),
            DependencyNode::Range(_) => None,
        };
        self.stack.push(ComponentFrame {
            edges: EdgeCursor::new(self.slots, self.index, &self.formulas, node),
            chosen: chosen.map_or(&[][..], Vec::as_slice).iter(),
            index,
            low_link: index,
            reads_itself: false,
        });
    }

    /// Walks from `root` until its frame finishes, appending every component
    /// it completes to `output`.
    fn walk(&mut self, root: DependencyNode, output: &mut CircularComponents) {
        self.enter(root);
        while let Some(frame) = self.stack.last_mut() {
            let written = frame
                .edges
                .next_dependency(self.slots, self.index, &self.formulas);
            let next = written.or_else(|| {
                let chosen = frame.chosen.find_map(|&cell| self.formulas.node(cell));
                chosen.map(DependencyNode::Formula)
            });
            let Some(dependency) = next else {
                self.finish_frame(output);
                continue;
            };
            if dependency == frame.edges.node {
                frame.reads_itself = true;
                continue;
            }
            self.visit(dependency);
        }
    }

    /// Takes `dependency` of the top frame: an open one lowers the frame's
    /// low link, and an unvisited one is walked next.
    fn visit(&mut self, dependency: DependencyNode) {
        match self.states.get(dependency) {
            Some(ComponentState::Open(index)) => {
                if let Some(frame) = self.stack.last_mut() {
                    frame.low_link = frame.low_link.min(index);
                }
            }
            Some(ComponentState::Closed) => {}
            Some(ComponentState::Unvisited) | None => self.enter(dependency),
        }
    }

    /// Pops the top frame, whose dependencies are all walked, into its parent,
    /// and closes its component when it is the component's root.
    fn finish_frame(&mut self, output: &mut CircularComponents) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        if let Some(parent) = self.stack.last_mut() {
            parent.low_link = parent.low_link.min(frame.low_link);
        }
        if frame.low_link == frame.index {
            self.close_component(&frame, output);
        }
    }

    /// Moves the open nodes down to `frame`'s node, which roots them, into
    /// one component.
    fn close_component(&mut self, frame: &ComponentFrame<'_>, output: &mut CircularComponents) {
        let start = output.formulas.len();
        let mut size = 0usize;
        while let Some(node) = self.open.pop() {
            self.states.set(node, ComponentState::Closed);
            size += 1;
            if let DependencyNode::Formula(position) = node {
                output.formulas.push(self.formulas[position].0);
            }
            if node == frame.edges.node {
                break;
            }
        }

        // A range read by no circular formula forms a component of its own.
        if output.formulas.len() == start {
            return;
        }

        // Row-major member order is the order Excel calculates a sheet in.
        sort_cells_row_major(&mut output.formulas[start..]);
        output
            .ends
            .push((output.formulas.len(), size > 1 || frame.reads_itself));
    }
}

#[inline(never)]
pub(in crate::eval) fn circular_components(
    sheets: &[SheetData],
    slots: &FormulaStore,
    index: &DepIndex,
    cyclic: &[AbsCellKey],
    chosen: &ChosenReads,
) -> CircularComponents {
    let formulas = WalkFormulas::new(
        cyclic
            .iter()
            .filter_map(|&key| {
                Some((
                    key,
                    sheets.get(key.sheet.index())?.formulas.id(key.local())?,
                ))
            })
            .collect(),
    );
    let mut output = CircularComponents {
        formulas: Vec::with_capacity(formulas.len()),
        ends: Vec::new(),
    };
    with_group_marks(index, |ranges| {
        let mut walk = ComponentWalk {
            slots,
            index,
            states: NodeStates::new(ComponentState::Unvisited, formulas.len(), ranges),
            formulas,
            chosen,
            open: Vec::new(),
            stack: Vec::new(),
            discovered: 0,
        };
        for position in 0..walk.formulas.len() {
            let root = DependencyNode::Formula(position);
            if matches!(walk.states.get(root), Some(ComponentState::Unvisited)) {
                walk.walk(root, &mut output);
            }
        }
    });
    output
}
