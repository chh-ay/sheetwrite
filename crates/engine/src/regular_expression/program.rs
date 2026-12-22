use super::look::Look;
use super::syntax::{Class, Node, NodeKind, Syntax};
use super::PatternRefused;

/// With more, looking for one costs as much as trying a start.
const FIRSTS_MAX: usize = 4;
/// From this many alternatives on, their first characters are compared before
/// one is followed.
const LISTED_ALTERNATIVES: usize = 3;

pub(super) type StateId = u32;

/// One state, and the state after it.
#[derive(Clone, Copy, Debug)]
pub(super) enum State {
    Character(char, StateId),
    Class(u32, StateId),
    Look(Look, StateId),
    /// Notes the place in the text: `2n` where group `n` starts, `2n + 1`
    /// where it ends. Group 0 is the whole match.
    Mark(u32, StateId),
    /// Two ways on, the preferred one first.
    Fork(StateId, StateId),
    /// One of the lists in [`Program::alternatives`].
    Choice(u32),
    Match,
}

#[derive(Debug)]
struct Alternative {
    /// The character it starts with, when it always starts with the same one.
    first: Option<Needed>,
    start: StateId,
}

/// A character that a match takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Needed {
    Character(char),
    Class(usize),
}

#[derive(Debug)]
pub(crate) struct Program {
    pub(super) states: Vec<State>,
    pub(super) start: StateId,
    /// The preferred one first.
    alternatives: Vec<Vec<Alternative>>,
    size: usize,
    classes: Vec<Class>,
    group_count: usize,
    shortest: usize,
    /// Every match starts with one of these. Empty where it may start with
    /// any character or none.
    firsts: Vec<Needed>,
    last_needed: Option<Needed>,
}

impl Program {
    /// 2 MiB, and enough for the largest count Excel takes, `a{65535}`.
    pub(super) const SIZE_MAX: usize = 1 << 17;

    pub(super) fn new(syntax: Syntax, size_max: usize) -> Result<Self, PatternRefused> {
        let Syntax {
            root,
            classes,
            group_count,
        } = syntax;
        let mut builder = Builder {
            states: Vec::new(),
            alternatives: Vec::new(),
            size: 0,
            size_max,
        };
        let end = builder.add(State::Match)?;
        let start = builder.group(0, &root, end)?;
        let last_needed = last_needed(&root);
        let firsts = first_needed(&builder, start);

        Ok(Self {
            states: builder.states,
            start,
            alternatives: builder.alternatives,
            size: builder.size,
            classes,
            group_count,
            shortest: usize::try_from(root.shortest).unwrap_or(usize::MAX),
            firsts,
            last_needed,
        })
    }

    /// Its states and alternatives.
    pub(crate) const fn size(&self) -> usize {
        self.size
    }

    /// Without the whole match.
    pub(crate) const fn group_count(&self) -> usize {
        self.group_count
    }

    pub(super) fn is_in_class(&self, class: u32, character: char) -> bool {
        usize::try_from(class)
            .ok()
            .and_then(|index| self.classes.get(index))
            .is_some_and(|found| found.contains(character))
    }

    fn takes(&self, needed: Needed, character: char) -> bool {
        match needed {
            Needed::Character(wanted) => character == wanted,
            Needed::Class(class) => self.classes[class].contains(character),
        }
    }

    /// The starts of the alternatives of `list` that `next` leaves open, the
    /// preferred one last.
    pub(super) fn open_alternatives(
        &self,
        list: u32,
        next: Option<char>,
    ) -> impl Iterator<Item = StateId> + '_ {
        self.alternatives[list as usize]
            .iter()
            .rev()
            .filter(move |alternative| {
                alternative
                    .first
                    .is_none_or(|first| next.is_some_and(|character| self.takes(first, character)))
            })
            .map(|alternative| alternative.start)
    }

    pub(super) fn alternative_count(&self, list: u32) -> usize {
        self.alternatives[list as usize].len()
    }

    /// Whether a match can start before `next`, `None` at the end of the
    /// text. Without it, `(a?){200}a{200}` would follow 400 ways from each `b`.
    pub(super) fn can_start(&self, next: Option<char>) -> bool {
        self.firsts.is_empty()
            || next.is_some_and(|character| {
                self.firsts
                    .iter()
                    .any(|&first| self.takes(first, character))
            })
    }

    /// The last place in `text` where a match can start, if there is one.
    /// Without it, `a{10000}b` would look for its `b` from each `a`.
    pub(super) fn last_start(&self, text: &str) -> Option<usize> {
        let by_length = text.len().checked_sub(self.shortest)?;
        let Some(needed) = self.last_needed else {
            return Some(by_length);
        };

        let (place, _) = text
            .char_indices()
            .rfind(|&(_, character)| self.takes(needed, character))?;

        Some(by_length.min(place))
    }
}

fn first_needed(builder: &Builder, start: StateId) -> Vec<Needed> {
    let mut firsts = Vec::new();
    let mut is_seen = vec![false; builder.states.len()];
    let mut waiting = vec![start];
    while let Some(state) = waiting.pop() {
        let index = state as usize;
        if std::mem::replace(&mut is_seen[index], true) {
            continue;
        }

        let first = match builder.states[index] {
            State::Character(character, _) => Needed::Character(character),
            State::Class(class, _) => Needed::Class(class as usize),
            State::Look(_, next) | State::Mark(_, next) => {
                waiting.push(next);
                continue;
            }
            State::Fork(preferred, other) => {
                waiting.extend([preferred, other]);
                continue;
            }
            State::Choice(list) => {
                let alternatives = &builder.alternatives[list as usize];
                waiting.extend(alternatives.iter().map(|alternative| alternative.start));
                continue;
            }
            State::Match => return Vec::new(),
        };

        if !firsts.contains(&first) {
            if firsts.len() == FIRSTS_MAX {
                return Vec::new();
            }

            firsts.push(first);
        }
    }

    firsts
}

/// The character that every match of `node` starts with.
fn first_of(node: &Node) -> Option<Needed> {
    match &node.kind {
        NodeKind::Character(character) => Some(Needed::Character(*character)),
        NodeKind::Class(index) => Some(Needed::Class(*index)),
        NodeKind::Group { inner, .. } => first_of(inner),
        NodeKind::Repeat { inner, least, .. } if *least > 0 => first_of(inner),
        NodeKind::Sequence(parts) => parts
            .iter()
            .find(|part| !matches!(part.kind, NodeKind::Look(_) | NodeKind::Empty))
            .and_then(first_of),
        NodeKind::Empty | NodeKind::Look(_) | NodeKind::Repeat { .. } | NodeKind::Choice(_) => None,
    }
}

fn last_needed(node: &Node) -> Option<Needed> {
    match &node.kind {
        NodeKind::Character(character) => Some(Needed::Character(*character)),
        NodeKind::Class(index) => Some(Needed::Class(*index)),
        NodeKind::Group { inner, .. } => last_needed(inner),
        NodeKind::Repeat { inner, least, .. } if *least > 0 => last_needed(inner),
        NodeKind::Sequence(parts) => parts.iter().rev().find_map(last_needed),
        NodeKind::Empty | NodeKind::Look(_) | NodeKind::Repeat { .. } | NodeKind::Choice(_) => None,
    }
}

/// Builds from the end of the pattern to its start, so every state knows the
/// one after it.
struct Builder {
    states: Vec<State>,
    alternatives: Vec<Vec<Alternative>>,
    size: usize,
    size_max: usize,
}

impl Builder {
    fn add(&mut self, state: State) -> Result<StateId, PatternRefused> {
        self.grow(1)?;
        let id = StateId::try_from(self.states.len()).or(Err(PatternRefused))?;
        self.states.push(state);
        Ok(id)
    }

    const fn grow(&mut self, by: usize) -> Result<(), PatternRefused> {
        if by > self.size_max - self.size {
            return Err(PatternRefused);
        }

        self.size += by;
        Ok(())
    }

    /// Adds the states of `node` and gives the first one; `next` comes after.
    fn node(&mut self, node: &Node, next: StateId) -> Result<StateId, PatternRefused> {
        match &node.kind {
            NodeKind::Empty => Ok(next),
            NodeKind::Character(character) => self.add(State::Character(*character, next)),
            NodeKind::Class(index) => {
                let class = u32::try_from(*index).or(Err(PatternRefused))?;
                self.add(State::Class(class, next))
            }
            NodeKind::Look(look) => self.add(State::Look(*look, next)),
            NodeKind::Group { index, inner } => self.group(*index, inner, next),
            NodeKind::Sequence(parts) => parts
                .iter()
                .rev()
                .try_fold(next, |after, part| self.node(part, after)),
            NodeKind::Choice(choices) => self.choice(choices, next),
            NodeKind::Repeat {
                inner,
                least,
                most: None,
                is_greedy,
            } => self.endless(inner, *least, *is_greedy, next),
            NodeKind::Repeat {
                inner,
                least,
                most: Some(most),
                is_greedy,
            } => {
                let mut start = next;
                for _ in *least..*most {
                    let copy = self.node(inner, start)?;
                    start = self.fork(copy, next, *is_greedy)?;
                }

                self.copies(inner, *least, start)
            }
        }
    }

    fn group(
        &mut self,
        index: usize,
        inner: &Node,
        next: StateId,
    ) -> Result<StateId, PatternRefused> {
        let mark = u32::try_from(2 * index).or(Err(PatternRefused))?;
        let end = self.add(State::Mark(mark + 1, next))?;
        let start = self.node(inner, end)?;
        self.add(State::Mark(mark, start))
    }

    fn choice(&mut self, choices: &[Node], next: StateId) -> Result<StateId, PatternRefused> {
        if choices.len() >= LISTED_ALTERNATIVES {
            return self.listed(choices, next);
        }

        let mut starts = Vec::with_capacity(choices.len());
        for choice in choices {
            starts.push(self.node(choice, next)?);
        }

        let last = starts.pop().unwrap_or(next);
        starts
            .into_iter()
            .rev()
            .try_fold(last, |rest, start| self.add(State::Fork(start, rest)))
    }

    fn listed(&mut self, choices: &[Node], next: StateId) -> Result<StateId, PatternRefused> {
        self.grow(choices.len())?;
        let mut list = Vec::with_capacity(choices.len());
        for choice in choices {
            list.push(Alternative {
                first: first_of(choice),
                start: self.node(choice, next)?,
            });
        }

        let index = u32::try_from(self.alternatives.len()).or(Err(PatternRefused))?;
        self.alternatives.push(list);
        self.add(State::Choice(index))
    }

    /// A part that adds no state, such as the inside of `(?:){65535}`, is
    /// added once: its copies would only take time.
    fn copies(
        &mut self,
        inner: &Node,
        count: u32,
        next: StateId,
    ) -> Result<StateId, PatternRefused> {
        let mut start = next;
        for _ in 0..count {
            let copy = self.node(inner, start)?;
            if copy == start {
                break;
            }

            start = copy;
        }

        Ok(start)
    }

    /// `inner{least,}`.
    fn endless(
        &mut self,
        inner: &Node,
        least: u32,
        is_greedy: bool,
        next: StateId,
    ) -> Result<StateId, PatternRefused> {
        // Filled in below, once the start of `inner` is known.
        let again = self.add(State::Match)?;
        let start = self.node(inner, again)?;
        let fork = Self::forked(start, next, is_greedy);
        self.states[again as usize] = fork;

        if least > 0 {
            self.copies(inner, least - 1, start)
        } else if inner.shortest == 0 {
            self.add(fork)
        } else {
            Ok(again)
        }
    }

    fn fork(
        &mut self,
        inner: StateId,
        next: StateId,
        is_greedy: bool,
    ) -> Result<StateId, PatternRefused> {
        self.add(Self::forked(inner, next, is_greedy))
    }

    const fn forked(inner: StateId, next: StateId, is_greedy: bool) -> State {
        if is_greedy {
            State::Fork(inner, next)
        } else {
            State::Fork(next, inner)
        }
    }
}
