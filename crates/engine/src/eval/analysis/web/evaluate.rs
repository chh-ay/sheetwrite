//! Evaluation of an XPath 1.0 expression over a parsed document, with the
//! data model, conversions and core functions of the XPath 1.0
//! recommendation. Names compare as written, prefix included, so `/a` finds
//! an `a` in a default namespace, as FILTERXML does.

use super::xml::{is_xml_space, Document, Kind};
use super::xpath::{Arithmetic, Axis, Compare, Expr, Function, NodeTest, Start, Step};
use crate::convert::{f64_from_usize, u32_from_usize};
use crate::float_text::NumberText;

/// Node visits one evaluation may make; past it FILTERXML shows `#NUM!`,
/// as other work limits do.
const MAX_WORK: usize = 10_000_000;

/// Why an expression has no node list for FILTERXML.
pub(super) enum Failure {
    /// The work limit was reached.
    TooMuchWork,
    /// The expression is not a node list, or a function got a wrong type.
    Invalid,
}

type Evaluated<T> = Result<T, Failure>;

pub(super) enum Object {
    /// Distinct nodes in document order.
    Nodes(Vec<u32>),
    Boolean(bool),
    Number(f64),
    Text(String),
}

#[derive(Clone, Copy)]
struct Context {
    node: u32,
    position: usize,
    size: usize,
}

pub(super) struct Evaluator<'a> {
    document: &'a Document,
    work: usize,
}

/// XPath's `number()` of text: optional white space around an optional
/// minus sign and decimal digits; anything else is NaN.
fn text_number(text: &str) -> f64 {
    let trimmed = text.trim_matches(is_xml_space);
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    let mut points = 0;
    let well_formed = !digits.is_empty()
        && digits != "."
        && digits.chars().all(|character| {
            if character == '.' {
                points += 1;
            }
            character.is_ascii_digit() || character == '.'
        })
        && points <= 1;
    if well_formed {
        trimmed.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// XPath's `string()` of a number: no exponent, no trailing `.0`.
fn number_text(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_owned();
    }
    if number == 0.0 {
        return "0".to_owned();
    }
    NumberText::of(number).as_str().to_owned()
}

/// XPath's `round()`: halves round up, toward positive infinity.
fn round_half_up(number: f64) -> f64 {
    if !number.is_finite() || number.fract() == 0.0 {
        return number;
    }
    let rounded = (number + 0.5).floor();
    if rounded == 0.0 && number < 0.0 {
        -0.0
    } else {
        rounded
    }
}

/// XPath's `mod`: the remainder of truncating division.
#[expect(
    clippy::modulo_arithmetic,
    reason = "XPath's `mod` takes the dividend's sign, as `%` does"
)]
fn truncated_remainder(dividend: f64, divisor: f64) -> f64 {
    dividend % divisor
}

fn sorted(mut nodes: Vec<u32>) -> Vec<u32> {
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}

impl<'a> Evaluator<'a> {
    pub(super) const fn new(document: &'a Document) -> Self {
        Self { document, work: 0 }
    }

    const fn charge(&mut self, nodes: usize) -> Evaluated<()> {
        self.work = self.work.saturating_add(nodes);
        if self.work > MAX_WORK {
            Err(Failure::TooMuchWork)
        } else {
            Ok(())
        }
    }

    /// The nodes `expression` selects from the document root.
    pub(super) fn select(&mut self, expression: &Expr) -> Evaluated<Vec<u32>> {
        let root = Context {
            node: 0,
            position: 1,
            size: 1,
        };
        match self.evaluate(expression, root)? {
            Object::Nodes(nodes) => Ok(nodes),
            Object::Boolean(_) | Object::Number(_) | Object::Text(_) => Err(Failure::Invalid),
        }
    }

    fn evaluate(&mut self, expression: &Expr, context: Context) -> Evaluated<Object> {
        Ok(match expression {
            Expr::Or(left, right) => {
                Object::Boolean(self.boolean(left, context)? || self.boolean(right, context)?)
            }
            Expr::And(left, right) => {
                Object::Boolean(self.boolean(left, context)? && self.boolean(right, context)?)
            }
            Expr::Compare(compare, left, right) => {
                let left_object = self.evaluate(left, context)?;
                let right_object = self.evaluate(right, context)?;
                Object::Boolean(self.compare(*compare, &left_object, &right_object))
            }
            Expr::Arithmetic(operation, left, right) => {
                let left_number = self.number(left, context)?;
                let right_number = self.number(right, context)?;
                Object::Number(match operation {
                    Arithmetic::Add => left_number + right_number,
                    Arithmetic::Subtract => left_number - right_number,
                    Arithmetic::Multiply => left_number * right_number,
                    Arithmetic::Divide => left_number / right_number,
                    Arithmetic::Modulo => truncated_remainder(left_number, right_number),
                })
            }
            Expr::Negate(operand) => Object::Number(-self.number(operand, context)?),
            Expr::Union(left, right) => {
                let mut nodes = self.nodes(left, context)?;
                nodes.extend(self.nodes(right, context)?);
                Object::Nodes(sorted(nodes))
            }
            Expr::Literal(text) => Object::Text(text.to_string()),
            Expr::Number(number) => Object::Number(*number),
            Expr::Call(function, arguments) => self.call(*function, arguments, context)?,
            Expr::Path(start, steps) => Object::Nodes(self.path(start, steps, context)?),
        })
    }

    fn nodes(&mut self, expression: &Expr, context: Context) -> Evaluated<Vec<u32>> {
        match self.evaluate(expression, context)? {
            Object::Nodes(nodes) => Ok(nodes),
            Object::Boolean(_) | Object::Number(_) | Object::Text(_) => Err(Failure::Invalid),
        }
    }

    fn boolean(&mut self, expression: &Expr, context: Context) -> Evaluated<bool> {
        let object = self.evaluate(expression, context)?;
        Ok(Self::to_boolean(&object))
    }

    fn number(&mut self, expression: &Expr, context: Context) -> Evaluated<f64> {
        let object = self.evaluate(expression, context)?;
        Ok(self.to_number(&object))
    }

    fn text(&mut self, expression: &Expr, context: Context) -> Evaluated<String> {
        let object = self.evaluate(expression, context)?;
        Ok(self.to_text(&object))
    }

    fn to_boolean(object: &Object) -> bool {
        match object {
            Object::Nodes(nodes) => !nodes.is_empty(),
            Object::Boolean(flag) => *flag,
            Object::Number(number) => *number != 0.0 && !number.is_nan(),
            Object::Text(text) => !text.is_empty(),
        }
    }

    fn to_number(&self, object: &Object) -> f64 {
        match object {
            Object::Number(number) => *number,
            Object::Boolean(flag) => f64::from(u8::from(*flag)),
            Object::Nodes(_) | Object::Text(_) => text_number(&self.to_text(object)),
        }
    }

    fn to_text(&self, object: &Object) -> String {
        match object {
            Object::Nodes(nodes) => nodes
                .first()
                .map(|&node| self.document.string_value(node))
                .unwrap_or_default(),
            Object::Boolean(flag) => if *flag { "true" } else { "false" }.to_owned(),
            Object::Number(number) => number_text(*number),
            Object::Text(text) => text.clone(),
        }
    }

    /// A comparison by XPath 1.0 §3.4: with a node list, true when some
    /// node's value compares true.
    fn compare(&self, compare: Compare, left: &Object, right: &Object) -> bool {
        match (left, right) {
            (Object::Nodes(left_nodes), Object::Nodes(right_nodes)) => {
                let right_texts: Vec<Object> = right_nodes
                    .iter()
                    .map(|&node| Object::Text(self.document.string_value(node)))
                    .collect();
                left_nodes.iter().any(|&node| {
                    let left_text = Object::Text(self.document.string_value(node));
                    right_texts
                        .iter()
                        .any(|text| self.compare_values(compare, &left_text, text))
                })
            }
            (Object::Nodes(nodes), Object::Boolean(_)) => {
                self.compare_values(compare, &Object::Boolean(!nodes.is_empty()), right)
            }
            (Object::Boolean(_), Object::Nodes(nodes)) => {
                self.compare_values(compare, left, &Object::Boolean(!nodes.is_empty()))
            }
            (Object::Nodes(nodes), Object::Number(_) | Object::Text(_)) => nodes
                .iter()
                .any(|&node| self.compare_values(compare, &self.node_like(node, right), right)),
            (Object::Number(_) | Object::Text(_), Object::Nodes(nodes)) => nodes
                .iter()
                .any(|&node| self.compare_values(compare, left, &self.node_like(node, left))),
            (
                Object::Boolean(_) | Object::Number(_) | Object::Text(_),
                Object::Boolean(_) | Object::Number(_) | Object::Text(_),
            ) => self.compare_values(compare, left, right),
        }
    }

    /// A node's value as the type it is compared with: a number or text.
    fn node_like(&self, node: u32, other: &Object) -> Object {
        let text = self.document.string_value(node);
        if matches!(other, Object::Number(_)) {
            Object::Number(text_number(&text))
        } else {
            Object::Text(text)
        }
    }

    fn compare_values(&self, compare: Compare, left: &Object, right: &Object) -> bool {
        if matches!(compare, Compare::Equal | Compare::NotEqual) {
            let equal = if matches!(left, Object::Boolean(_)) || matches!(right, Object::Boolean(_))
            {
                Self::to_boolean(left) == Self::to_boolean(right)
            } else if matches!(left, Object::Number(_)) || matches!(right, Object::Number(_)) {
                self.to_number(left) == self.to_number(right)
            } else {
                self.to_text(left) == self.to_text(right)
            };
            return equal == (compare == Compare::Equal);
        }
        let left_number = self.to_number(left);
        let right_number = self.to_number(right);
        match compare {
            Compare::Less => left_number < right_number,
            Compare::LessEqual => left_number <= right_number,
            Compare::Greater => left_number > right_number,
            Compare::GreaterEqual => left_number >= right_number,
            Compare::Equal | Compare::NotEqual => false,
        }
    }

    fn path(&mut self, start: &Start, steps: &[Step], context: Context) -> Evaluated<Vec<u32>> {
        let mut nodes = match start {
            Start::Root => vec![0],
            Start::Context => vec![context.node],
            Start::Filter(primary, predicates) => {
                let selected = self.nodes(primary, context)?;
                self.filter(selected, predicates)?
            }
        };
        for step in steps {
            let mut next = Vec::new();
            for &node in &nodes {
                let mut on_axis = self.axis(node, step.axis)?;
                on_axis.retain(|&candidate| self.matches(candidate, step.axis, &step.test));
                next.extend(self.filter(on_axis, &step.predicates)?);
            }
            nodes = sorted(next);
        }
        Ok(nodes)
    }

    /// The nodes of `nodes` that every predicate keeps, each counting
    /// positions in the order `nodes` lists them.
    fn filter(&mut self, mut nodes: Vec<u32>, predicates: &[Expr]) -> Evaluated<Vec<u32>> {
        for predicate in predicates {
            nodes = self.kept(&nodes, predicate)?;
        }
        Ok(nodes)
    }

    /// The nodes of `nodes` that `predicate` keeps.
    fn kept(&mut self, nodes: &[u32], predicate: &Expr) -> Evaluated<Vec<u32>> {
        let size = nodes.len();
        let mut kept = Vec::with_capacity(size);
        for (index, &node) in nodes.iter().enumerate() {
            let context = Context {
                node,
                position: index + 1,
                size,
            };
            if self.keeps(predicate, context)? {
                kept.push(node);
            }
        }
        Ok(kept)
    }

    /// A predicate's verdict: a number keeps the node at that position.
    fn keeps(&mut self, predicate: &Expr, context: Context) -> Evaluated<bool> {
        Ok(match self.evaluate(predicate, context)? {
            Object::Number(number) => number == f64_from_usize(context.position),
            object @ (Object::Nodes(_) | Object::Boolean(_) | Object::Text(_)) => {
                Self::to_boolean(&object)
            }
        })
    }

    /// The siblings after `node`, or before it nearest first; none for an
    /// attribute.
    fn siblings(&self, node: u32, axis: Axis) -> Vec<u32> {
        let Some(parent) = self.document.node(node).parent else {
            return Vec::new();
        };
        if self.is_attribute(node) {
            return Vec::new();
        }
        let siblings = self.document.children(parent);
        if axis == Axis::FollowingSibling {
            siblings.filter(|&sibling| sibling > node).collect()
        } else {
            let mut before: Vec<u32> = siblings.filter(|&sibling| sibling < node).collect();
            before.reverse();
            before
        }
    }

    fn is_attribute(&self, node: u32) -> bool {
        self.document.node(node).kind == Kind::Attribute
    }

    /// The nodes on `axis` from `node`, in the axis's order.
    fn axis(&mut self, node: u32, axis: Axis) -> Evaluated<Vec<u32>> {
        let document = self.document;
        let total = u32_from_usize(document.nodes.len());
        let entry = document.node(node);
        let nodes: Vec<u32> = match axis {
            Axis::Itself => vec![node],
            Axis::Child => document.children(node).collect(),
            Axis::Descendant | Axis::DescendantOrSelf => {
                let first = if axis == Axis::DescendantOrSelf {
                    node
                } else {
                    node + 1
                };
                (first..entry.end)
                    .filter(|&candidate| candidate == node || !self.is_attribute(candidate))
                    .collect()
            }
            Axis::Parent => entry.parent.into_iter().collect(),
            Axis::Ancestor | Axis::AncestorOrSelf => {
                let mut chain = Vec::new();
                if axis == Axis::AncestorOrSelf {
                    chain.push(node);
                }
                let mut current = entry.parent;
                while let Some(parent) = current {
                    chain.push(parent);
                    current = document.node(parent).parent;
                }
                chain
            }
            Axis::Attribute => (node + 1..entry.end)
                .take_while(|&candidate| self.is_attribute(candidate))
                .collect(),
            Axis::FollowingSibling | Axis::PrecedingSibling => self.siblings(node, axis),
            Axis::Following => {
                let first = if self.is_attribute(node) {
                    node + 1
                } else {
                    entry.end
                };
                (first..total)
                    .filter(|&candidate| !self.is_attribute(candidate))
                    .collect()
            }
            Axis::Preceding => {
                let ancestors = self.axis(node, Axis::Ancestor)?;
                (0..node)
                    .rev()
                    .filter(|&candidate| {
                        !self.is_attribute(candidate) && !ancestors.contains(&candidate)
                    })
                    .collect()
            }
            Axis::Namespace => Vec::new(),
        };
        self.charge(nodes.len().max(1))?;
        Ok(nodes
            .into_iter()
            .filter(|&candidate| !document.node(candidate).continues_text)
            .collect())
    }

    fn matches(&self, node: u32, axis: Axis, test: &NodeTest) -> bool {
        let entry = self.document.node(node);
        let principal = if axis == Axis::Attribute {
            Kind::Attribute
        } else {
            Kind::Element
        };
        match test {
            NodeTest::Node => true,
            NodeTest::Text => matches!(entry.kind, Kind::Text | Kind::CData),
            NodeTest::Comment => entry.kind == Kind::Comment,
            NodeTest::Instruction(target) => {
                entry.kind == Kind::Instruction
                    && target.as_ref().is_none_or(|name| *name == entry.name)
            }
            NodeTest::AnyName => entry.kind == principal,
            NodeTest::Name(name) => entry.kind == principal && *name == entry.name,
            NodeTest::Prefixed(prefix) => {
                entry.kind == principal
                    && entry
                        .name
                        .split_once(':')
                        .is_some_and(|(written, _)| written == &**prefix)
            }
        }
    }

    /// The first node of an optional node-list argument, or the context node.
    fn node_argument(&mut self, arguments: &[Expr], context: Context) -> Evaluated<Option<u32>> {
        match arguments.first() {
            Some(argument) => Ok(self.nodes(argument, context)?.first().copied()),
            None => Ok(Some(context.node)),
        }
    }

    fn text_argument(
        &mut self,
        arguments: &[Expr],
        index: usize,
        context: Context,
    ) -> Evaluated<String> {
        match arguments.get(index) {
            Some(argument) => self.text(argument, context),
            None => Ok(self.document.string_value(context.node)),
        }
    }

    fn number_argument(&mut self, arguments: &[Expr], context: Context) -> Evaluated<f64> {
        match arguments.first() {
            Some(argument) => self.number(argument, context),
            None => Ok(text_number(&self.document.string_value(context.node))),
        }
    }

    fn call(
        &mut self,
        function: Function,
        arguments: &[Expr],
        context: Context,
    ) -> Evaluated<Object> {
        Ok(match function {
            Function::Last => Object::Number(f64_from_usize(context.size)),
            Function::Position => Object::Number(f64_from_usize(context.position)),
            Function::Count => Object::Number(f64_from_usize(
                self.nodes(Self::first(arguments)?, context)?.len(),
            )),
            Function::Id => {
                // Without a DTD no attribute is an ID, so `id()` finds nothing.
                self.evaluate(Self::first(arguments)?, context)?;
                Object::Nodes(Vec::new())
            }
            Function::LocalName | Function::Name | Function::NamespaceUri => {
                let node = self.node_argument(arguments, context)?;
                Object::Text(node.map_or_else(String::new, |found| self.name_of(found, function)))
            }
            Function::Boolean => Object::Boolean(self.boolean(Self::first(arguments)?, context)?),
            Function::Not => Object::Boolean(!self.boolean(Self::first(arguments)?, context)?),
            Function::True => Object::Boolean(true),
            Function::False => Object::Boolean(false),
            Function::Lang => {
                let wanted = self.text(Self::first(arguments)?, context)?;
                Object::Boolean(self.in_language(context.node, &wanted))
            }
            Function::Number => Object::Number(self.number_argument(arguments, context)?),
            Function::Sum => {
                let nodes = self.nodes(Self::first(arguments)?, context)?;
                Object::Number(
                    nodes
                        .iter()
                        .map(|&node| text_number(&self.document.string_value(node)))
                        .sum(),
                )
            }
            Function::Floor => Object::Number(self.number_argument(arguments, context)?.floor()),
            Function::Ceiling => Object::Number(self.number_argument(arguments, context)?.ceil()),
            Function::Round => {
                Object::Number(round_half_up(self.number_argument(arguments, context)?))
            }
            Function::String => Object::Text(self.text_argument(arguments, 0, context)?),
            Function::Concat => {
                let mut joined = String::new();
                for argument in arguments {
                    joined.push_str(&self.text(argument, context)?);
                }
                Object::Text(joined)
            }
            Function::StringLength => Object::Number(f64_from_usize(
                self.text_argument(arguments, 0, context)?.chars().count(),
            )),
            Function::NormalizeSpace => Object::Text(
                self.text_argument(arguments, 0, context)?
                    .split(is_xml_space)
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            Function::Substring => self.substring(arguments, context)?,
            Function::StartsWith
            | Function::Contains
            | Function::SubstringBefore
            | Function::SubstringAfter => {
                let first = self.text_argument(arguments, 0, context)?;
                let second = self.text_argument(arguments, 1, context)?;
                text_pair(function, &first, &second)
            }
            Function::Translate => self.translate(arguments, context)?,
        })
    }

    fn translate(&mut self, arguments: &[Expr], context: Context) -> Evaluated<Object> {
        let text = self.text_argument(arguments, 0, context)?;
        let sources: Vec<char> = self.text_argument(arguments, 1, context)?.chars().collect();
        let replacements: Vec<char> = self.text_argument(arguments, 2, context)?.chars().collect();
        Ok(Object::Text(
            text.chars()
                .filter_map(|character| {
                    sources
                        .iter()
                        .position(|&source| source == character)
                        .map_or(Some(character), |index| replacements.get(index).copied())
                })
                .collect(),
        ))
    }

    fn first(arguments: &[Expr]) -> Evaluated<&Expr> {
        arguments.first().ok_or(Failure::Invalid)
    }

    fn name_of(&self, node: u32, function: Function) -> String {
        let entry = self.document.node(node);
        if function == Function::NamespaceUri {
            return entry.namespace.to_string();
        }
        if function == Function::LocalName {
            return entry
                .name
                .split_once(':')
                .map_or(&*entry.name, |(_, local)| local)
                .to_owned();
        }
        entry.name.to_string()
    }

    /// Whether the nearest `xml:lang` around `node` is `wanted` or one of its
    /// sublanguages, ignoring case.
    fn in_language(&self, node: u32, wanted: &str) -> bool {
        let wanted_lower = wanted.to_ascii_lowercase();
        let mut current = Some(node);
        while let Some(index) = current {
            let entry = self.document.node(index);
            let declared = (index + 1..entry.end)
                .take_while(|&candidate| self.is_attribute(candidate))
                .map(|candidate| self.document.node(candidate))
                .find(|attribute| &*attribute.name == "xml:lang");
            if let Some(attribute) = declared {
                let language = attribute.text.to_ascii_lowercase();
                return language == wanted_lower
                    || language
                        .strip_prefix(&wanted_lower)
                        .is_some_and(|rest| rest.starts_with('-'));
            }
            current = entry.parent;
        }
        false
    }

    /// `substring(text, start, length)`: the characters at positions from
    /// the rounded start, before the rounded start plus the rounded length.
    fn substring(&mut self, arguments: &[Expr], context: Context) -> Evaluated<Object> {
        let text = self.text_argument(arguments, 0, context)?;
        let start = round_half_up(self.number(arguments.get(1).ok_or(Failure::Invalid)?, context)?);
        let end = match arguments.get(2) {
            Some(length) => start + round_half_up(self.number(length, context)?),
            None => f64::INFINITY,
        };
        Ok(Object::Text(
            text.chars()
                .enumerate()
                .filter(|&(index, _)| {
                    let position = f64_from_usize(index + 1);
                    position >= start && position < end
                })
                .map(|(_, character)| character)
                .collect(),
        ))
    }
}

/// `starts-with`, `contains`, `substring-before` and `substring-after`.
fn text_pair(function: Function, first: &str, second: &str) -> Object {
    let split = first.split_once(second);
    if function == Function::StartsWith {
        return Object::Boolean(first.starts_with(second));
    }
    if function == Function::Contains {
        return Object::Boolean(split.is_some());
    }
    let part = split.map_or("", |(before, after)| {
        if function == Function::SubstringBefore {
            before
        } else {
            after
        }
    });
    Object::Text(part.to_owned())
}
