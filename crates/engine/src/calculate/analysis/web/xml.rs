//! Reads one well-formed document without a DTD, as Excel's XML parser loads it: text that is only
//! XML white space is dropped, and CDATA sections are kept as written.

use crate::convert::{u32_from_usize, usize_from_u32};

/// Nodes are stored in document order: an element, then its attributes, then its children.
pub(super) struct Node {
    pub(super) kind: Kind,
    pub(super) parent: Option<u32>,
    /// The index after this node's last attribute or descendant.
    pub(super) end: u32,
    pub(super) name: Box<str>,
    /// The text of a text, CDATA, comment or processing-instruction node, or an attribute's value.
    pub(super) text: Box<str>,
    pub(super) namespace: Box<str>,
    /// XPath reads a run of text and CDATA nodes as one, starting at its first node.
    pub(super) continues_text: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Root,
    Element,
    Attribute,
    Text,
    CData,
    Comment,
    Instruction,
}

pub(super) struct Document {
    pub(super) nodes: Vec<Node>,
}

/// FILTERXML shows `#VALUE!` for it.
pub(super) struct Malformed;

type Parsed<T> = Result<T, Malformed>;

const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

pub(super) const fn is_xml_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r')
}

const fn is_xml_char(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// XML 1.0 §2.3 lists these code point ranges. A Unicode property table would stay in the engine's
/// first module.
pub(super) const fn is_name_start(character: char) -> bool {
    matches!(
        character,
        ':' | 'A'..='Z'
            | '_'
            | 'a'..='z'
            | '\u{C0}'..='\u{D6}'
            | '\u{D8}'..='\u{F6}'
            | '\u{F8}'..='\u{2FF}'
            | '\u{370}'..='\u{37D}'
            | '\u{37F}'..='\u{1FFF}'
            | '\u{200C}'..='\u{200D}'
            | '\u{2070}'..='\u{218F}'
            | '\u{2C00}'..='\u{2FEF}'
            | '\u{3001}'..='\u{D7FF}'
            | '\u{F900}'..='\u{FDCF}'
            | '\u{FDF0}'..='\u{FFFD}'
            | '\u{10000}'..='\u{EFFFF}'
    )
}

/// XML 1.0 §2.3 lists these.
pub(super) const fn is_name_char(character: char) -> bool {
    is_name_start(character)
        || matches!(
            character,
            '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}'
        )
}

fn prefix(name: &str) -> &str {
    name.split_once(':').map_or("", |(prefix, _)| prefix)
}

struct Parser<'a> {
    rest: &'a str,
    nodes: Vec<Node>,
    open: Vec<u32>,
    /// Each holds a prefix, its URI and the depth of `open` at which it was declared.
    namespaces: Vec<Declaration>,
}

type Declaration = (Box<str>, Box<str>, usize);

impl<'a> Parser<'a> {
    fn eat(&mut self, literal: &str) -> bool {
        match self.rest.strip_prefix(literal) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn skip_space(&mut self) -> bool {
        let trimmed = self.rest.trim_start_matches(is_xml_space);
        let skipped = trimmed.len() != self.rest.len();
        self.rest = trimmed;
        skipped
    }

    fn until(&mut self, terminator: &str) -> Parsed<&'a str> {
        let (text, rest) = self.rest.split_once(terminator).ok_or(Malformed)?;
        if !text.chars().all(is_xml_char) {
            return Err(Malformed);
        }
        self.rest = rest;
        Ok(text)
    }

    fn name(&mut self) -> Parsed<&'a str> {
        let mut characters = self.rest.char_indices();
        match characters.next() {
            Some((_, first)) if is_name_start(first) => {}
            Some(_) | None => return Err(Malformed),
        }
        let end = characters
            .find(|&(_, character)| !is_name_char(character))
            .map_or(self.rest.len(), |(index, _)| index);
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(name)
    }

    fn push(&mut self, kind: Kind, name: &str, text: String) -> u32 {
        let index = u32_from_usize(self.nodes.len());
        self.nodes.push(Node {
            kind,
            parent: self.open.last().copied(),
            end: index + 1,
            name: name.into(),
            text: text.into_boxed_str(),
            namespace: Box::default(),
            continues_text: false,
        });
        index
    }

    fn namespace_of(&self, name: &str, element: bool) -> Parsed<Box<str>> {
        let declared = prefix(name);
        if declared == "xml" {
            return Ok(XML_NAMESPACE.into());
        }
        if declared.is_empty() && !element {
            return Ok(Box::default());
        }
        match self
            .namespaces
            .iter()
            .rev()
            .find(|(known, ..)| &**known == declared)
        {
            Some((_, uri, _)) => Ok(uri.clone()),
            None if declared.is_empty() => Ok(Box::default()),
            None => Err(Malformed),
        }
    }

    /// White space alone adds no node.
    fn text(&mut self) -> Parsed<()> {
        let end = self.rest.find('<').unwrap_or(self.rest.len());
        let (raw, rest) = self.rest.split_at(end);
        self.rest = rest;
        let text = expand_references(raw)?;
        if text.chars().all(is_xml_space) {
            return Ok(());
        }
        if self.at_document_level() {
            return Err(Malformed);
        }
        self.push_text(Kind::Text, text);
        Ok(())
    }

    fn start_tag(&mut self) -> Parsed<()> {
        let name = self.name()?;
        let element = self.push(Kind::Element, name, String::new());
        let mut attributes: Vec<(&'a str, String)> = Vec::new();
        loop {
            let spaced = self.skip_space();
            if self.eat("/>") || self.rest.starts_with('>') {
                break;
            }
            if !spaced {
                return Err(Malformed);
            }
            let attribute = self.name()?;
            self.skip_space();
            if !self.eat("=") {
                return Err(Malformed);
            }
            self.skip_space();
            let quote = if self.eat("\"") {
                "\""
            } else if self.eat("'") {
                "'"
            } else {
                return Err(Malformed);
            };
            let raw = self.until(quote)?;
            if raw.contains('<') || attributes.iter().any(|(known, _)| *known == attribute) {
                return Err(Malformed);
            }
            let value = expand_references(&raw.replace(is_xml_space, " "))?;
            attributes.push((attribute, value));
        }
        let self_closing = !self.eat(">");
        self.open.push(element);
        let depth = self.open.len();
        for (attribute, value) in &attributes {
            let declared = if *attribute == "xmlns" {
                Some("")
            } else {
                attribute.strip_prefix("xmlns:")
            };
            if let Some(prefix) = declared {
                self.namespaces
                    .push((prefix.into(), value.as_str().into(), depth));
            }
        }
        let namespace = self.namespace_of(name, true)?;
        self.node_mut(element).namespace = namespace;
        for (attribute, value) in attributes {
            if attribute == "xmlns" || attribute.starts_with("xmlns:") {
                continue;
            }
            let namespace = self.namespace_of(attribute, false)?;
            let node = self.push(Kind::Attribute, attribute, value);
            self.node_mut(node).namespace = namespace;
        }
        if self_closing {
            self.close();
        }
        Ok(())
    }

    fn close(&mut self) {
        let depth = self.open.len();
        self.namespaces.retain(|&(.., declared)| declared < depth);
        let end = u32_from_usize(self.nodes.len());
        if let Some(element) = self.open.pop() {
            self.node_mut(element).end = end;
        }
    }

    fn push_text(&mut self, kind: Kind, text: String) {
        let parent = self.open.last().copied();
        let continues_text = self.nodes.last().is_some_and(|previous| {
            matches!(previous.kind, Kind::Text | Kind::CData) && previous.parent == parent
        });
        let node = self.push(kind, "", text);
        self.node_mut(node).continues_text = continues_text;
    }

    fn node_mut(&mut self, index: u32) -> &mut Node {
        &mut self.nodes[usize_from_u32(index)]
    }

    const fn at_document_level(&self) -> bool {
        self.open.len() == 1
    }

    fn end_tag(&mut self) -> Parsed<()> {
        let name = self.name()?;
        self.skip_space();
        let open = *self.open.last().ok_or(Malformed)?;
        if self.at_document_level() || !self.eat(">") || &*self.node_mut(open).name != name {
            return Err(Malformed);
        }
        self.close();
        Ok(())
    }

    fn markup(&mut self, seen_root: &mut bool) -> Parsed<()> {
        if self.eat("<!--") {
            let text = self.until("-->")?;
            if text.contains("--") {
                return Err(Malformed);
            }
            self.push(Kind::Comment, "", text.to_owned());
        } else if self.eat("<![CDATA[") {
            if self.at_document_level() {
                return Err(Malformed);
            }
            let text = self.until("]]>")?;
            self.push_text(Kind::CData, text.to_owned());
        } else if self.eat("<?") {
            let target = self.name()?;
            if target.eq_ignore_ascii_case("xml") {
                return Err(Malformed);
            }
            self.skip_space();
            let text = self.until("?>")?;
            self.push(Kind::Instruction, target, text.to_owned());
        } else if self.eat("</") {
            self.end_tag()?;
        } else if self.eat("<") {
            // A document has one root element, and nothing is a DTD.
            if self.at_document_level() && std::mem::replace(seen_root, true) {
                return Err(Malformed);
            }
            self.start_tag()?;
        } else {
            self.text()?;
        }
        Ok(())
    }
}

/// Without a DTD, any but the character and predefined entity references is undefined.
fn expand_references(raw: &str) -> Parsed<String> {
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        text.push_str(rest.get(..start).ok_or(Malformed)?);
        let (reference, after) = rest
            .get(start + 1..)
            .and_then(|tail| tail.split_once(';'))
            .ok_or(Malformed)?;
        let character = match reference {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => character_reference(reference).ok_or(Malformed)?,
        };
        text.push(character);
        rest = after;
    }
    text.push_str(rest);
    if !text.chars().all(is_xml_char) {
        return Err(Malformed);
    }
    Ok(text)
}

fn character_reference(reference: &str) -> Option<char> {
    let digits = reference.strip_prefix('#')?;
    let code = match digits.strip_prefix('x') {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => digits.parse().ok()?,
    };
    char::from_u32(code).filter(|&character| is_xml_char(character))
}

impl Document {
    pub(super) fn parse(source: &str) -> Parsed<Self> {
        let mut parser = Parser {
            rest: source,
            nodes: Vec::new(),
            open: Vec::new(),
            namespaces: Vec::new(),
        };
        let root = parser.push(Kind::Root, "", String::new());
        parser.open.push(root);
        let declaration = parser.rest.strip_prefix("<?xml");
        if declaration.is_some_and(|rest| rest.starts_with(is_xml_space)) {
            parser.until("?>")?;
        }
        let mut seen_root = false;
        while !parser.rest.is_empty() {
            parser.markup(&mut seen_root)?;
        }
        if !parser.at_document_level() || !seen_root {
            return Err(Malformed);
        }
        parser.close();
        Ok(Self {
            nodes: parser.nodes,
        })
    }

    pub(super) fn node(&self, index: u32) -> &Node {
        &self.nodes[usize_from_u32(index)]
    }

    /// Attributes are left out.
    pub(super) fn children(&self, index: u32) -> impl Iterator<Item = u32> + '_ {
        let end = self.node(index).end;
        let first = index + 1;
        std::iter::successors((first < end).then_some(first), move |&child| {
            let next = self.node(child).end;
            (next < end).then_some(next)
        })
        .filter(move |&child| self.node(child).kind != Kind::Attribute)
    }

    /// Returns an element's or the root's descendant text, or the node's own text.
    pub(super) fn string_value(&self, index: u32) -> String {
        let node = self.node(index);
        match node.kind {
            Kind::Root | Kind::Element => (index + 1..node.end)
                .map(|descendant| self.node(descendant))
                .filter(|descendant| matches!(descendant.kind, Kind::Text | Kind::CData))
                .map(|descendant| &*descendant.text)
                .collect(),
            Kind::Text | Kind::CData => (index..node_count(self))
                .map(|next| self.node(next))
                .enumerate()
                .take_while(|&(offset, next)| offset == 0 || next.continues_text)
                .map(|(_, next)| &*next.text)
                .collect(),
            Kind::Attribute | Kind::Comment | Kind::Instruction => node.text.to_string(),
        }
    }
}

fn node_count(document: &Document) -> u32 {
    u32_from_usize(document.nodes.len())
}
