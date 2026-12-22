use super::{Look, Parsed, NESTING_MAX};
use crate::regular_expression::PatternRefused;

/// A part of a pattern.
pub(in crate::regular_expression) struct Node {
    pub(in crate::regular_expression) kind: NodeKind,
    /// The characters it takes at least.
    pub(in crate::regular_expression) shortest: u32,
    /// How many nodes lie inside one another below it. The limit keeps every
    /// walk over the pattern, and dropping it, within the stack.
    height: usize,
}

pub(in crate::regular_expression) enum NodeKind {
    Empty,
    Character(char),
    /// Its place among the classes of the pattern.
    Class(usize),
    Look(Look),
    Group {
        index: usize,
        inner: Box<Node>,
    },
    Repeat {
        inner: Box<Node>,
        least: u32,
        /// `None` for any number.
        most: Option<u32>,
        is_greedy: bool,
    },
    Sequence(Vec<Node>),
    Choice(Vec<Node>),
}

impl Node {
    const EMPTY: Self = Self::leaf(NodeKind::Empty, 0);

    const fn leaf(kind: NodeKind, shortest: u32) -> Self {
        Self {
            kind,
            shortest,
            height: 0,
        }
    }

    pub(super) const fn character(character: char) -> Self {
        Self::leaf(NodeKind::Character(character), 1)
    }

    pub(super) const fn class(index: usize) -> Self {
        Self::leaf(NodeKind::Class(index), 1)
    }

    pub(super) const fn look(look: Look) -> Self {
        Self::leaf(NodeKind::Look(look), 0)
    }

    fn above(kind: NodeKind, shortest: u32, inner_height: usize) -> Parsed<Self> {
        if inner_height >= NESTING_MAX {
            return Err(PatternRefused);
        }

        Ok(Self {
            kind,
            shortest,
            height: inner_height + 1,
        })
    }

    pub(super) fn group(index: usize, inner: Self) -> Parsed<Self> {
        let (shortest, height) = (inner.shortest, inner.height);
        let kind = NodeKind::Group {
            index,
            inner: Box::new(inner),
        };
        Self::above(kind, shortest, height)
    }

    pub(super) fn repeat(
        inner: Self,
        least: u32,
        most: Option<u32>,
        is_greedy: bool,
    ) -> Parsed<Self> {
        match (least, most) {
            (_, Some(0)) => return Ok(Self::EMPTY),
            (1, Some(1)) => return Ok(inner),
            _ => {}
        }

        let (shortest, height) = (inner.shortest.saturating_mul(least), inner.height);
        let kind = NodeKind::Repeat {
            inner: Box::new(inner),
            least,
            most,
            is_greedy,
        };
        Self::above(kind, shortest, height)
    }

    pub(super) fn sequence(mut parts: Vec<Self>) -> Parsed<Self> {
        if parts.len() < 2 {
            return Ok(parts.pop().unwrap_or(Self::EMPTY));
        }

        let shortest = parts
            .iter()
            .fold(0_u32, |sum, part| sum.saturating_add(part.shortest));
        let height = tallest(&parts);
        Self::above(NodeKind::Sequence(parts), shortest, height)
    }

    /// `choices` holds at least one.
    pub(super) fn choice(mut choices: Vec<Self>) -> Parsed<Self> {
        if choices.len() < 2 {
            return Ok(choices.pop().unwrap_or(Self::EMPTY));
        }

        let shortest = choices.iter().map(|choice| choice.shortest).min();
        let height = tallest(&choices);
        Self::above(NodeKind::Choice(choices), shortest.unwrap_or(0), height)
    }
}

fn tallest(nodes: &[Node]) -> usize {
    nodes.iter().map(|node| node.height).max().unwrap_or(0)
}
