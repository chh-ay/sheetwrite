//! An element that goes from one file to the next as it is, but for ids that another one of its part
//! has already.

use std::ops::Range;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::usize_from_u64;

use super::reader::{Token, XmlReader};
use super::tag::StartTag;
use crate::error::{Result, XmlFault};
use crate::number::parse_index;

/// The second is that of files saved as "Strict Open XML".
const RELATIONSHIP_NAMESPACES: [&str; 2] = [
    super::OFFICE_RELATIONSHIPS,
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];

/// One whole element, checked, with the places of all ids in it.
#[derive(Debug)]
pub(crate) struct KeptElement<'x> {
    xml: &'x str,
    ids: Vec<PlacedId>,
    /// Form controls and embedded objects, which are more than their shape.
    control_count: usize,
}

/// The bytes that an id takes, and what it is.
#[derive(Debug)]
struct PlacedId {
    place: Range<usize>,
    id: IdInXml,
    /// The element of a connector's end, which goes when the connector loses that end.
    end_element: Option<Range<usize>>,
}

/// What changes in a frame when it goes into a drawing.
#[derive(Debug, Default)]
pub(crate) struct ChangedIds<'n> {
    /// By the numbers that the frame has.
    pub(crate) shapes: FxHashMap<u32, u32>,
    /// By the ids that the frame has.
    pub(crate) links: FxHashMap<&'n str, String>,
    /// The numbers of shapes that no connector of the frame ends at any more.
    pub(crate) lost_ends: FxHashSet<u32>,
}

/// XML that was read to its end without a fault.
#[derive(Debug)]
pub(crate) struct CheckedXml(String);

impl CheckedXml {
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IdInXml {
    /// The number of a shape in this element.
    Shape(u32),
    /// The number of a shape that a connector ends at, of this element or another one.
    ConnectorEnd(u32),
    Link(String),
}

impl<'x> KeptElement<'x> {
    /// `part` names it in an error.
    pub(crate) fn check(bytes: &'x [u8], part: &str) -> Result<Self> {
        #[expect(clippy::map_err_ignore, reason = "the fault says the same")]
        let xml = std::str::from_utf8(bytes).map_err(|_| XmlFault::Encoding)?;
        let mut reader = XmlReader::new(bytes, part);
        let mut link_prefixes = Vec::new();
        let mut ids = Vec::new();
        let mut control_count = 0;

        loop {
            let (in_tag, tag_bytes) = match reader.next_token()? {
                Token::Start(tag) => {
                    add_link_prefixes(tag, &mut link_prefixes);
                    // It names the control's shape in the older drawing of the sheet.
                    control_count += usize::from(tag.local_name() == b"compatExt");
                    (ids_in(tag, &link_prefixes), tag.byte_count())
                }
                Token::End | Token::Text(_) => continue,
                Token::Finish => {
                    return Ok(Self {
                        xml,
                        ids,
                        control_count,
                    })
                }
            };

            let tag_start = usize_from_u64(reader.offset()) - tag_bytes;
            let is_end = |placed: &PlacedId| matches!(placed.id, IdInXml::ConnectorEnd(_));
            let end_element = if in_tag.iter().any(is_end) {
                reader.skip_element()?;
                Some(tag_start..usize_from_u64(reader.offset()))
            } else {
                None
            };
            ids.extend(
                in_tag
                    .into_iter()
                    .map(|PlacedId { place, id, .. }| PlacedId {
                        place: tag_start + place.start..tag_start + place.end,
                        id,
                        end_element: end_element.clone(),
                    }),
            );
        }
    }

    pub(crate) const fn control_count(&self) -> usize {
        self.control_count
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = &IdInXml> {
        self.ids.iter().map(|placed| &placed.id)
    }

    pub(crate) fn links(&self) -> impl Iterator<Item = &str> {
        self.ids().filter_map(|id| match id {
            IdInXml::Link(link) => Some(link.as_str()),
            IdInXml::Shape(_) | IdInXml::ConnectorEnd(_) => None,
        })
    }

    /// With the new ids in place of those that they are listed under.
    pub(crate) fn with_ids(&self, new: &ChangedIds<'_>) -> CheckedXml {
        let mut changed = String::with_capacity(self.xml.len());
        let mut copied_end = 0;
        for PlacedId {
            place,
            id,
            end_element,
        } in &self.ids
        {
            let new_id = match (id, end_element) {
                (IdInXml::ConnectorEnd(number), Some(element))
                    if new.lost_ends.contains(number) =>
                {
                    changed.push_str(&self.xml[copied_end..element.start]);
                    copied_end = element.end;
                    continue;
                }
                (IdInXml::Shape(number) | IdInXml::ConnectorEnd(number), _) => {
                    new.shapes.get(number).map(u32::to_string)
                }
                (IdInXml::Link(link), _) => new.links.get(link.as_str()).cloned(),
            };
            if let Some(written) = new_id {
                changed.push_str(&self.xml[copied_end..place.start]);
                changed.push_str(&written);
                copied_end = place.end;
            }
        }

        changed.push_str(&self.xml[copied_end..]);
        CheckedXml(changed)
    }
}

/// A prefix keeps its meaning in the whole frame: no program gives one two meanings.
fn add_link_prefixes(tag: StartTag<'_>, prefixes: &mut Vec<Vec<u8>>) {
    for attribute in tag.attributes() {
        let Some(prefix) = attribute.name.strip_prefix(b"xmlns:") else {
            continue;
        };

        let namespace = attribute.value.decode();
        if RELATIONSHIP_NAMESPACES.contains(&&*namespace)
            && !prefixes.iter().any(|known| known == prefix)
        {
            prefixes.push(prefix.to_vec());
        }
    }
}

/// Their places count from the start of the tag, and the elements of ends aren't known yet.
fn ids_in(tag: StartTag<'_>, link_prefixes: &[Vec<u8>]) -> Vec<PlacedId> {
    let mut ids = Vec::new();
    for (attribute, place) in tag.attributes_with_places() {
        let written = attribute.value.bytes();
        let id = match (tag.local_name(), attribute.name) {
            (b"cNvPr", b"id") => parse_index(written).map(IdInXml::Shape),
            (b"stCxn" | b"endCxn", b"id") => parse_index(written).map(IdInXml::ConnectorEnd),
            (_, name) => {
                let colon = name.iter().position(|byte| *byte == b':');
                let prefix = colon.map(|end| &name[..end]);
                let is_link = prefix.is_some_and(|own| link_prefixes.iter().any(|one| one == own));
                is_link.then(|| IdInXml::Link(attribute.value.decode().into_owned()))
            }
        };
        ids.extend(id.map(|known| PlacedId {
            place,
            id: known,
            end_element: None,
        }));
    }

    ids
}
