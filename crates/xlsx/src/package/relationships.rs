use rustc_hash::FxHashSet;

use crate::error::{PackageFault, Result, XmlFault};
use crate::input::Input;
use crate::part_name::{check_part_name, encode_part_name, resolve_part_name};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::xml::text::push_escaped;
use crate::xml::XML_DECLARATION;

const NAMESPACE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// Excel allows 65,530 links on a sheet, and each link to the web is a relationship.
const RELATIONSHIPS_MAX: usize = 131_072;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    /// How the XML of the source part refers to it.
    pub id: String,
    /// What the target is to the source: a URI.
    pub kind: String,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Part(String),
    /// A place in the same workbook, such as `Sheet2!A1`: a link on a shape.
    Location(String),
    /// Something outside the file, as written.
    External(String),
    /// A target that names no part a package can have, as written. It can't be written again.
    Unusable(String),
}

/// `xl/_rels/workbook.xml.rels` for `xl/workbook.xml`, and `_rels/.rels` for the package.
pub(super) fn relationships_part_name(source: &str) -> String {
    match source.rsplit_once('/') {
        Some((folder, file)) => format!("{folder}/_rels/{file}.rels"),
        None => format!("_rels/{source}.rels"),
    }
}

pub(super) fn parse_relationships(
    mut xml: XmlReader<impl Input>,
    source: &str,
) -> Result<Vec<Relationship>> {
    let Token::Start(root) = xml.next_token()? else {
        return Err(xml.locate(XmlFault::Syntax));
    };

    let is_root = root.local_name() == b"Relationships"
        && root
            .declared_namespace()
            .is_some_and(|namespace| namespace.decode() == NAMESPACE);
    if !is_root {
        return Err(xml.locate(PackageFault::Root));
    }

    let mut relationships = Vec::new();
    let mut ids = FxHashSet::default();

    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"Relationship" => {
                let relationship =
                    parse_relationship(tag, source).map_err(|fault| xml.locate(fault))?;
                if !ids.insert(relationship.id.clone()) {
                    return Err(xml.locate(PackageFault::Relationship));
                }

                if relationships.len() == RELATIONSHIPS_MAX {
                    return Err(xml.locate(PackageFault::TooManyRelationships));
                }

                relationships.push(relationship);
            }
            Token::Finish => return Ok(relationships),
            Token::Start(_) | Token::End | Token::Text(_) => {}
        }
    }
}

fn parse_relationship(tag: StartTag<'_>, source: &str) -> Result<Relationship, PackageFault> {
    let required = |name: &[u8]| {
        tag.attribute(name)
            .map(|value| value.decode().into_owned())
            .ok_or(PackageFault::Relationship)
    };

    let written = required(b"Target")?;
    let external = tag
        .attribute(b"TargetMode")
        .is_some_and(|mode| mode.decode() == "External");

    let target = if external {
        Target::External(written)
    } else if let Some(location) = written.strip_prefix('#') {
        Target::Location(location.to_owned())
    } else {
        resolve_part_name(source, &written).map_or(Target::Unusable(written), Target::Part)
    };

    Ok(Relationship {
        id: required(b"Id")?,
        kind: required(b"Type")?,
        target,
    })
}

#[derive(Debug, Default)]
pub(super) struct NewRelationships {
    listed: Vec<Relationship>,
    ids: FxHashSet<String>,
}

impl NewRelationships {
    pub(super) fn add(&mut self, kind: &str, target: Target) -> Result<String> {
        // One of the ids kept from another file can have this number already.
        let mut number = self.listed.len() + 1;
        while self.ids.contains(&format!("rId{number}")) {
            number += 1;
        }

        let id = format!("rId{number}");
        self.add_with_id(Relationship {
            id: id.clone(),
            kind: kind.to_owned(),
            target,
        })?;

        Ok(id)
    }

    /// Adds one whose id the XML of its part already has. Fails for an id that is taken.
    pub(super) fn add_with_id(&mut self, relationship: Relationship) -> Result<()> {
        match &relationship.target {
            Target::Part(name) => check_part_name(name)?,
            Target::Unusable(_) => return Err(PackageFault::Relationship.into()),
            Target::Location(_) | Target::External(_) => {}
        }

        if !self.ids.insert(relationship.id.clone()) {
            return Err(PackageFault::Relationship.into());
        }

        self.listed.push(relationship);
        Ok(())
    }

    /// The parts that the package needs for them.
    pub(super) fn target_parts(&self) -> impl Iterator<Item = &str> {
        self.listed
            .iter()
            .filter_map(|relationship| match &relationship.target {
                Target::Part(name) => Some(name.as_str()),
                Target::Location(_) | Target::External(_) | Target::Unusable(_) => None,
            })
    }

    pub(super) fn xml(&self) -> Option<String> {
        if self.listed.is_empty() {
            return None;
        }

        let mut xml = format!("{XML_DECLARATION}<Relationships xmlns=\"{NAMESPACE}\">");

        for relationship in &self.listed {
            xml.push_str("<Relationship Id=\"");
            push_escaped(&mut xml, &relationship.id);
            xml.push_str("\" Type=\"");
            push_escaped(&mut xml, &relationship.kind);
            xml.push_str("\" Target=\"");

            match &relationship.target {
                Target::Part(name) => {
                    xml.push('/');
                    push_escaped(&mut xml, &encode_part_name(name));
                }
                Target::Location(location) => {
                    xml.push('#');
                    push_escaped(&mut xml, location);
                }
                Target::Unusable(written) => push_escaped(&mut xml, written),
                Target::External(address) => {
                    push_escaped(&mut xml, address);
                    xml.push_str("\" TargetMode=\"External");
                }
            }

            xml.push_str("\"/>");
        }

        xml.push_str("</Relationships>");
        Some(xml)
    }
}
