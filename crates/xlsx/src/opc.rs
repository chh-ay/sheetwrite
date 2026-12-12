//! The Open Packaging Conventions over the ZIP container: which part relates
//! to which, and what type each part has.

use crate::error::{FormatFault, Result, ZipFault};
use crate::io::Input;
use crate::limits::Limits;
use crate::schema::{
    CONTENT_TYPES_NAMESPACE, PACKAGE_RELATIONSHIPS_NAMESPACE, RELATIONSHIPS, STRICT_RELATIONSHIPS,
    XML_DECLARATION,
};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::{declares_namespace, local_name, Attributes};
use crate::xml::text::{decode_text, push_escaped};
use crate::zip::part_name;

/// One `<Relationship>` of a `.rels` part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Relationship {
    pub(crate) id: String,
    /// The relationship type, a URI.
    pub(crate) kind: String,
    /// The part the relationship names, resolved from its source part; for
    /// an external relationship, the target as written.
    pub(crate) target: String,
    pub(crate) external: bool,
}

impl Relationship {
    /// Whether this is the office document relationship `name` (such as
    /// `worksheet`) to a part of the package, as written or in Strict OOXML.
    pub(crate) fn is(&self, name: &str) -> bool {
        let named = |prefix: &str| {
            self.kind
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix('/'))
                == Some(name)
        };
        !self.external && (named(RELATIONSHIPS) || named(STRICT_RELATIONSHIPS))
    }
}

/// The relationships part of `source_part`; the package's own is `_rels/.rels`.
pub(crate) fn relationships_part(source_part: &str) -> String {
    let (folder, file) = match source_part.rfind('/') {
        Some(slash) => source_part.split_at(slash + 1),
        None => ("", source_part),
    };
    format!("{folder}_rels/{file}.rels")
}

/// Reads the `.rels` part `input` holds, whose relationships start at `source_part`.
pub(crate) fn read_relationships<I: Input>(
    input: I,
    part: &str,
    source_part: &str,
    limits: &Limits,
) -> Result<Vec<Relationship>> {
    let mut xml = XmlReader::new(input, part, limits);
    let mut relationships = Vec::new();
    loop {
        let token = xml.next().map_err(|error| xml.locate(error))?;
        let (name, raw) = match token {
            Token::Start { name } => (xml.bytes(name), xml.attributes()),
            Token::End | Token::Text(_) | Token::Literal(_) => continue,
            Token::Finish => return Ok(relationships),
        };
        let parsed = if xml.depth() == 1 {
            let root = local_name(name) == b"Relationships"
                && declares_namespace(name, raw, &[PACKAGE_RELATIONSHIPS_NAMESPACE.as_bytes()]);
            root.then_some(()).ok_or_else(|| FormatFault::Root.into())
        } else if local_name(name) == b"Relationship" {
            parse_relationship(raw, source_part)
                .map(|relationship| relationships.push(relationship))
        } else {
            Ok(())
        };
        parsed.map_err(|error| xml.locate(error))?;
    }
}

fn parse_relationship(attributes: Attributes<'_>, source_part: &str) -> Result<Relationship> {
    let (mut written_id, mut written_kind, mut written_target) = (None, None, None);
    let mut external = false;
    for attribute in attributes {
        let value = attribute.value;
        match attribute.name {
            b"Id" => written_id = Some(attribute_text(value)?),
            b"Type" => written_kind = Some(attribute_text(value)?),
            b"Target" => written_target = Some(attribute_text(value)?),
            b"TargetMode" => external = value == b"External",
            _ => {}
        }
    }
    let (Some(id), Some(kind), Some(written)) = (written_id, written_kind, written_target) else {
        return Err(FormatFault::Relationship.into());
    };
    let target = if external {
        written
    } else {
        resolve_target(source_part, &written)?
    };
    Ok(Relationship {
        id,
        kind,
        target,
        external,
    })
}

/// An attribute value as text, with its references resolved.
pub(crate) fn attribute_text(raw: &[u8]) -> Result<String> {
    let mut text = String::new();
    decode_text(raw, &mut text)?;
    Ok(text)
}

/// The part a relationship of `source_part` names with `target`: absolute
/// from the package root, or relative to the source part's folder. A target
/// that climbs out of the package is refused.
fn resolve_target(source_part: &str, target: &str) -> Result<String> {
    let mut segments: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        let mut folders: Vec<&str> = source_part.split('/').collect();
        folders.pop();
        folders
    };
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop().ok_or(FormatFault::Relationship)?;
            }
            name => segments.push(name),
        }
    }
    part_name(segments.join("/").as_bytes()).map_err(|error| {
        if error.kind() == crate::error::ErrorKind::Zip(ZipFault::Name) {
            FormatFault::Relationship.into()
        } else {
            error
        }
    })
}

/// Appends a `.rels` part: each relationship gets the id `rId` plus its
/// position counted from 1, a type under [`RELATIONSHIPS`] and a target.
pub(crate) fn push_relationships(xml: &mut Vec<u8>, relationships: &[(&str, &str)]) {
    xml.extend_from_slice(XML_DECLARATION.as_bytes());
    xml.extend_from_slice(b"<Relationships xmlns=\"");
    xml.extend_from_slice(PACKAGE_RELATIONSHIPS_NAMESPACE.as_bytes());
    xml.extend_from_slice(b"\">");
    for (number, (kind, target)) in (1_u64..).zip(relationships) {
        xml.extend_from_slice(b"<Relationship Id=\"rId");
        crate::number::push_whole(xml, number);
        xml.extend_from_slice(b"\" Type=\"");
        xml.extend_from_slice(RELATIONSHIPS.as_bytes());
        xml.push(b'/');
        xml.extend_from_slice(kind.as_bytes());
        xml.extend_from_slice(b"\" Target=\"");
        push_escaped(xml, target);
        xml.extend_from_slice(b"\"/>");
    }
    xml.extend_from_slice(b"</Relationships>");
}

/// Appends `[Content_Types].xml` with one override per (part, content type).
pub(crate) fn push_content_types(xml: &mut Vec<u8>, parts: &[(String, &str)]) {
    xml.extend_from_slice(XML_DECLARATION.as_bytes());
    xml.extend_from_slice(b"<Types xmlns=\"");
    xml.extend_from_slice(CONTENT_TYPES_NAMESPACE.as_bytes());
    xml.extend_from_slice(b"\"><Default Extension=\"rels\" ContentType=\"");
    xml.extend_from_slice(b"application/vnd.openxmlformats-package.relationships+xml\"/>");
    xml.extend_from_slice(b"<Default Extension=\"xml\" ContentType=\"application/xml\"/>");
    for (part, content_type) in parts {
        xml.extend_from_slice(b"<Override PartName=\"/");
        push_escaped(xml, part);
        xml.extend_from_slice(b"\" ContentType=\"");
        xml.extend_from_slice(content_type.as_bytes());
        xml.extend_from_slice(b"\"/>");
    }
    xml.extend_from_slice(b"</Types>");
}
