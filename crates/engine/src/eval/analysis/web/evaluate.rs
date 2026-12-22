//! Evaluation of an XPath 1.0 expression over a parsed document, with the
//! data model, conversions and core functions of the XPath 1.0
//! recommendation. Names compare as written, prefix included, so `/a` finds
//! an `a` in a default namespace, as FILTERXML does.

use super::xml::{is_xml_space, Document, Kind};
use super::xpath::{Arithmetic, Axis, Compare, Expr, Function, NodeTest, Start, Step};
use crate::convert::{div_floor, f64_from_usize, u32_from_usize, usize_from_u32};
use crate::float_text::NumberText;
use rustc_hash::{FxHashMap, FxHashSet};

/// Units of work one evaluation may do: a node visited, an expression
/// evaluated or [`TEXT_BYTES_PER_UNIT`] of text. Past it FILTERXML shows
/// `#NUM!`, as other work limits do.
const MAX_WORK: usize = 10_000_000;
/// Text copied for the price of about one node visit.
const TEXT_BYTES_PER_UNIT: usize = 64;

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

/// Whether `left` and `right` are in the order `compare` asks for; an
/// equality is not an order.
fn ordered(compare: Compare, left: f64, right: f64) -> bool {
    match compare {
        Compare::Less => left < right,
        Compare::LessEqual => left <= right,
        Compare::Greater => left > right,
        Compare::GreaterEqual => left >= right,
        Compare::Equal | Compare::NotEqual => false,
    }
}

/// Whether some text of `left` and some text of `right` compare true. It
/// reads each text once: trying every pair for every node of a predicate
/// took 5 seconds on 800 nodes.
fn some_pair(compare: Compare, left: &[String], right: &[String]) -> bool {
    let (Some(first), Some(_)) = (left.first(), right.first()) else {
        return false;
    };
    let ordered_pair = |smaller: &[String], larger: &[String]| {
        // Some pair is in order when the smallest and the largest are.
        let least = numbers(smaller).reduce(f64::min)?;
        let most = numbers(larger).reduce(f64::max)?;
        Some((least, most))
    };
    match compare {
        Compare::Equal => {
            let known: FxHashSet<&str> = right.iter().map(String::as_str).collect();
            left.iter().any(|text| known.contains(text.as_str()))
        }
        Compare::NotEqual => left.iter().chain(right).any(|text| text != first),
        Compare::Less => ordered_pair(left, right).is_some_and(|(least, most)| least < most),
        Compare::LessEqual => ordered_pair(left, right).is_some_and(|(least, most)| least <= most),
        Compare::Greater => ordered_pair(right, left).is_some_and(|(least, most)| least < most),
        Compare::GreaterEqual => {
            ordered_pair(right, left).is_some_and(|(least, most)| least <= most)
        }
    }
}

/// The numbers `texts` read as, without those that read as none.
fn numbers(texts: &[String]) -> impl Iterator<Item = f64> + '_ {
    texts
        .iter()
        .map(|text| text_number(text))
        .filter(|number| !number.is_nan())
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
        let object = match expression {
            Expr::Or(operands) => Object::Boolean(self.any(operands, context, true)?),
            Expr::And(operands) => Object::Boolean(!self.any(operands, context, false)?),
            Expr::Compare(first, rest) => {
                let mut left = self.evaluate(first, context)?;
                for (compare, operand) in rest {
                    let right = self.evaluate(operand, context)?;
                    left = Object::Boolean(self.compare(*compare, &left, &right)?);
                }
                left
            }
            Expr::Arithmetic(first, rest) => {
                let mut total = self.number(first, context)?;
                for (operation, operand) in rest {
                    let number = self.number(operand, context)?;
                    total = match operation {
                        Arithmetic::Add => total + number,
                        Arithmetic::Subtract => total - number,
                        Arithmetic::Multiply => total * number,
                        Arithmetic::Divide => total / number,
                        Arithmetic::Modulo => truncated_remainder(total, number),
                    };
                }
                Object::Number(total)
            }
            Expr::Negate(operand) => Object::Number(-self.number(operand, context)?),
            Expr::Union(operands) => {
                let mut nodes = Vec::new();
                for operand in operands {
                    nodes.extend(self.nodes(operand, context)?);
                }
                Object::Nodes(sorted(nodes))
            }
            Expr::Literal(text) => Object::Text(text.to_string()),
            Expr::Number(number) => Object::Number(*number),
            Expr::Call(function, arguments) => self.call(*function, arguments, context)?,
            Expr::Path(start, steps) => Object::Nodes(self.path(start, steps, context)?),
        };
        let text_bytes = match &object {
            Object::Text(text) => text.len(),
            Object::Nodes(_) | Object::Boolean(_) | Object::Number(_) => 0,
        };
        self.charge(1 + div_floor(text_bytes, TEXT_BYTES_PER_UNIT))?;
        Ok(object)
    }

    /// Whether some operand's boolean is `wanted`; later operands are not
    /// evaluated.
    fn any(&mut self, operands: &[Expr], context: Context, wanted: bool) -> Evaluated<bool> {
        for operand in operands {
            if self.boolean(operand, context)? == wanted {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The text XPath gives `node`, charged for the nodes and text it reads.
    fn value_of(&mut self, node: u32) -> Evaluated<String> {
        let text = self.document.string_value(node);
        let visited = usize_from_u32(self.document.node(node).end - node);
        self.charge(visited + div_floor(text.len(), TEXT_BYTES_PER_UNIT))?;
        Ok(text)
    }

    fn values_of(&mut self, nodes: &[u32]) -> Evaluated<Vec<String>> {
        nodes.iter().map(|&node| self.value_of(node)).collect()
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
        self.to_number(&object)
    }

    fn text(&mut self, expression: &Expr, context: Context) -> Evaluated<String> {
        match self.evaluate(expression, context)? {
            Object::Text(text) => Ok(text),
            object @ (Object::Nodes(_) | Object::Boolean(_) | Object::Number(_)) => {
                self.to_text(&object)
            }
        }
    }

    fn to_boolean(object: &Object) -> bool {
        match object {
            Object::Nodes(nodes) => !nodes.is_empty(),
            Object::Boolean(flag) => *flag,
            Object::Number(number) => *number != 0.0 && !number.is_nan(),
            Object::Text(text) => !text.is_empty(),
        }
    }

    fn to_number(&mut self, object: &Object) -> Evaluated<f64> {
        Ok(match object {
            Object::Number(number) => *number,
            Object::Boolean(flag) => f64::from(u8::from(*flag)),
            Object::Text(text) => text_number(text),
            Object::Nodes(_) => text_number(&self.to_text(object)?),
        })
    }

    fn to_text(&mut self, object: &Object) -> Evaluated<String> {
        Ok(match object {
            Object::Nodes(nodes) => match nodes.first() {
                Some(&node) => self.value_of(node)?,
                None => String::new(),
            },
            Object::Boolean(flag) => if *flag { "true" } else { "false" }.to_owned(),
            Object::Number(number) => number_text(*number),
            Object::Text(text) => text.clone(),
        })
    }

    /// A comparison by XPath 1.0 §3.4: with a node list, true when some
    /// node's value compares true.
    fn compare(&mut self, compare: Compare, left: &Object, right: &Object) -> Evaluated<bool> {
        match (left, right) {
            (Object::Nodes(left_nodes), Object::Nodes(right_nodes)) => {
                let left_texts = self.values_of(left_nodes)?;
                let right_texts = self.values_of(right_nodes)?;
                Ok(some_pair(compare, &left_texts, &right_texts))
            }
            (Object::Nodes(nodes), Object::Number(_) | Object::Text(_)) => self
                .some_node(nodes, |evaluator, value| {
                    evaluator.compare_values(compare, value, right)
                }),
            (Object::Number(_) | Object::Text(_), Object::Nodes(nodes)) => self
                .some_node(nodes, |evaluator, value| {
                    evaluator.compare_values(compare, left, value)
                }),
            // A node list next to a boolean counts as whether it has nodes.
            (Object::Nodes(nodes), Object::Boolean(_)) => {
                self.compare_values(compare, &Object::Boolean(!nodes.is_empty()), right)
            }
            (Object::Boolean(_), Object::Nodes(nodes)) => {
                self.compare_values(compare, left, &Object::Boolean(!nodes.is_empty()))
            }
            (
                Object::Boolean(_) | Object::Number(_) | Object::Text(_),
                Object::Boolean(_) | Object::Number(_) | Object::Text(_),
            ) => self.compare_values(compare, left, right),
        }
    }

    /// Whether the text of some node of `nodes` passes `test`.
    fn some_node(
        &mut self,
        nodes: &[u32],
        test: impl Fn(&mut Self, &Object) -> Evaluated<bool>,
    ) -> Evaluated<bool> {
        for &node in nodes {
            let value = Object::Text(self.value_of(node)?);
            if test(self, &value)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn compare_values(
        &mut self,
        compare: Compare,
        left: &Object,
        right: &Object,
    ) -> Evaluated<bool> {
        if matches!(compare, Compare::Equal | Compare::NotEqual) {
            let equal = match (left, right) {
                (Object::Boolean(_), _) | (_, Object::Boolean(_)) => {
                    Self::to_boolean(left) == Self::to_boolean(right)
                }
                (Object::Text(left_text), Object::Text(right_text)) => left_text == right_text,
                (Object::Nodes(_) | Object::Number(_) | Object::Text(_), _) => {
                    self.to_number(left)? == self.to_number(right)?
                }
            };
            return Ok(equal == (compare == Compare::Equal));
        }
        Ok(ordered(
            compare,
            self.to_number(left)?,
            self.to_number(right)?,
        ))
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
            // An ancestor's span reaches past `node`; a preceding node's does not.
            Axis::Preceding => (0..node)
                .rev()
                .filter(|&candidate| {
                    !self.is_attribute(candidate) && document.node(candidate).end <= node
                })
                .collect(),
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
            None => self.value_of(context.node),
        }
    }

    fn number_argument(&mut self, arguments: &[Expr], context: Context) -> Evaluated<f64> {
        match arguments.first() {
            Some(argument) => self.number(argument, context),
            None => Ok(text_number(&self.value_of(context.node)?)),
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
                Object::Boolean(self.in_language(context.node, &wanted)?)
            }
            Function::Number => Object::Number(self.number_argument(arguments, context)?),
            Function::Sum => {
                let nodes = self.nodes(Self::first(arguments)?, context)?;
                let texts = self.values_of(&nodes)?;
                Object::Number(texts.iter().map(|text| text_number(text)).sum())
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
        let sources = self.text_argument(arguments, 1, context)?;
        let replacements = self.text_argument(arguments, 2, context)?;
        let mut replaced = FxHashMap::default();
        let mut replacement = replacements.chars();
        for source in sources.chars() {
            // The first of a repeated source character decides, and each one
            // uses up a replacement.
            let target = replacement.next();
            replaced.entry(source).or_insert(target);
        }
        Ok(Object::Text(
            text.chars()
                .filter_map(|character| {
                    replaced.get(&character).copied().unwrap_or(Some(character))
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
    fn in_language(&mut self, node: u32, wanted: &str) -> Evaluated<bool> {
        let wanted_lower = wanted.to_ascii_lowercase();
        let mut current = Some(node);
        while let Some(index) = current {
            self.charge(1)?;
            let entry = self.document.node(index);
            let declared = (index + 1..entry.end)
                .take_while(|&candidate| self.is_attribute(candidate))
                .map(|candidate| self.document.node(candidate))
                .find(|attribute| &*attribute.name == "xml:lang");
            if let Some(attribute) = declared {
                let language = attribute.text.to_ascii_lowercase();
                return Ok(language == wanted_lower
                    || language
                        .strip_prefix(&wanted_lower)
                        .is_some_and(|rest| rest.starts_with('-')));
            }
            current = entry.parent;
        }
        Ok(false)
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
