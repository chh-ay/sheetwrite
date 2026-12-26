//! Cuts the XML of a drawing into its frames, whoever reads them.

use std::ops::Range;

use sheetwrite_base::number_conversion::usize_from_u64;

use super::raw_anchor::{lengths, read_corner, RawAnchor};
use crate::error::Result;
use crate::number::parse_flag;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::xml::writer::OpenTag;

/// What the XML says about one frame, before anything around it is asked.
pub(super) struct RawFrame {
    /// The content of the anchor, which stands alone.
    pub(super) xml: String,
    pub(super) described: Described,
    pub(super) anchor: RawAnchor,
    pub(super) is_unlocked: bool,
    pub(super) is_left_out_of_print: bool,
}

/// What a frame says about itself.
pub(super) struct Described {
    /// The subject's own element, without `mc:AlternateContent` around it.
    pub(super) element: Range<usize>,
    /// The namespace of a graphic, or the local name of the element.
    pub(super) kind: String,
    pub(super) name: Option<String>,
    pub(super) alt_text: Option<String>,
}

/// A namespace that an element declares: the attribute's name, and its value as written.
struct Declaration {
    name: String,
    namespace: String,
}

/// The start tag of a frame's content.
struct ContentTag {
    byte_count: usize,
    name_end: usize,
    declared: Vec<Declaration>,
}

struct FrameCutter<'x> {
    xml: &'x str,
    part: &'x str,
    reader: XmlReader<&'x [u8]>,
    /// By the elements around the next anchor.
    declared: Vec<Declaration>,
    /// Of the choice around the next anchor, as Excel has it for form controls.
    condition: Option<String>,
}

pub(super) fn raw_frames(xml: &str, part: &str) -> Result<Vec<RawFrame>> {
    let mut cutter = FrameCutter {
        xml,
        part,
        reader: XmlReader::new(xml.as_bytes(), part),
        declared: Vec::new(),
        condition: None,
    };
    let mut frames = Vec::new();
    while let Some(anchor) = cutter.next_anchor()? {
        frames.extend(cutter.frame(anchor)?);
    }

    Ok(frames)
}

impl FrameCutter<'_> {
    fn next_anchor(&mut self) -> Result<Option<RawAnchor>> {
        loop {
            let tag = match self.reader.next_token()? {
                Token::Start(tag) => tag,
                // Anchors and fallbacks are read to their end, so this ends a choice.
                Token::End => {
                    self.condition = None;
                    continue;
                }
                Token::Text(_) => continue,
                Token::Finish => return Ok(None),
            };
            if let Some(anchor) = RawAnchor::open(tag) {
                return Ok(Some(anchor));
            }
            if tag.local_name() == b"Fallback" {
                self.reader.skip_element()?;
                continue;
            }

            if tag.local_name() == b"Choice" {
                let prefixes = tag.attribute(b"Requires");
                self.condition = prefixes.map(|written| written.decode().into_owned());
            }
            for declaration in declarations(tag) {
                self.declared.retain(|known| known.name != declaration.name);
                self.declared.push(declaration);
            }
        }
    }

    /// Reads up to the end of the anchor. `None` for one without an object.
    fn frame(&mut self, mut anchor: RawAnchor) -> Result<Option<RawFrame>> {
        let mut content = None;
        let (mut is_unlocked, mut is_left_out_of_print) = (false, false);

        loop {
            let tag = match self.reader.next_token()? {
                Token::Start(tag) => tag,
                Token::Text(_) => continue,
                Token::End | Token::Finish => break,
            };
            match tag.local_name() {
                b"from" => {
                    anchor.from = read_corner(&mut self.reader)?;
                    continue;
                }
                b"to" => {
                    anchor.to = read_corner(&mut self.reader)?;
                    continue;
                }
                b"pos" => anchor.position = lengths(tag, [b"x", b"y"]),
                b"ext" => anchor.size = lengths(tag, [b"cx", b"cy"]),
                b"clientData" => {
                    is_unlocked = is_turned_off(tag, b"fLocksWithSheet");
                    is_left_out_of_print = is_turned_off(tag, b"fPrintsWithSheet");
                }
                _ if content.is_none() => {
                    let start = ContentTag {
                        byte_count: tag.byte_count(),
                        name_end: 1 + tag.name().len(),
                        declared: declarations(tag),
                    };
                    let place = element_after(&mut self.reader, start.byte_count)?;
                    content = Some(self.standing_alone(place, &start));
                    continue;
                }
                _ => {}
            }
            self.reader.skip_element()?;
        }

        let Some(xml) = content else {
            return Ok(None);
        };
        let described = Described::read(&xml, self.part)?;
        Ok(described.map(|known| RawFrame {
            xml,
            described: known,
            anchor,
            is_unlocked,
            is_left_out_of_print,
        }))
    }
}

impl FrameCutter<'_> {
    /// The element with the namespaces that it had from the elements around it. A choice around
    /// the whole anchor goes inside of it, where it says the same.
    fn standing_alone(&self, place: Range<usize>, start: &ContentTag) -> String {
        let element = &self.xml[place];
        // The condition of a choice names prefixes without a colon.
        let has_conditions = self.condition.is_some() || element.contains("Requires=");
        let is_missing = |around: &&Declaration| {
            let prefix = around.name.strip_prefix("xmlns:");
            let is_used = |known: &str| has_conditions || element.contains(&format!("{known}:"));
            prefix.is_none_or(is_used) && !start.declared.iter().any(|own| own.name == around.name)
        };

        let mut missing = String::new();
        for Declaration { name, namespace } in self.declared.iter().filter(is_missing) {
            let quoted = namespace.replace('"', "&quot;");
            missing.extend([" ", name, "=\"", &quoted, "\""]);
        }

        let Some(prefixes) = &self.condition else {
            let (tag, rest) = element.split_at(start.name_end);
            return [tag, &missing, rest].concat();
        };

        let mut xml = String::new();
        let mut alternatives = OpenTag::new(&mut xml, "mc:AlternateContent")
            .attribute_piece(&missing)
            .content();
        alternatives
            .child("mc:Choice")
            .attribute("Requires", prefixes.as_str())
            .content()
            .piece(element);
        alternatives.fixed("<mc:Fallback/>");
        alternatives.end();
        xml
    }
}

/// Both flags of `xdr:clientData` are on when the file doesn't have them.
fn is_turned_off(tag: StartTag<'_>, name: &[u8]) -> bool {
    let flag = tag.attribute(name);
    flag.is_some_and(|written| !parse_flag(written.bytes()))
}

fn declarations(tag: StartTag<'_>) -> Vec<Declaration> {
    let declares = tag
        .attributes()
        .filter(|attribute| attribute.name == b"xmlns" || attribute.name.starts_with(b"xmlns:"));
    let written = |bytes| String::from_utf8_lossy(bytes).into_owned();
    declares
        .map(|attribute| Declaration {
            name: written(attribute.name),
            namespace: written(attribute.value.bytes()),
        })
        .collect()
}

impl Described {
    fn read(xml: &str, part: &str) -> Result<Option<Self>> {
        let Some((element, local_name)) = own_element(xml, part)? else {
            return Ok(None);
        };

        let mut reader = XmlReader::new(&xml.as_bytes()[element.clone()], part);
        let mut described = Self {
            element,
            kind: local_name,
            name: None,
            alt_text: None,
        };
        let mut is_named = false;
        loop {
            match reader.next_token()? {
                Token::Start(tag) => is_named |= described.add(tag, is_named),
                Token::End | Token::Text(_) => {}
                Token::Finish => return Ok(Some(described)),
            }
        }
    }

    /// Says whether the tag has the name of the frame. Those of a group's members come after it.
    fn add(&mut self, tag: StartTag<'_>, is_named: bool) -> bool {
        let text = |name: &[u8]| tag.attribute(name).map(|at| at.decode().into_owned());
        match tag.local_name() {
            b"graphicData" => self.kind = text(b"uri").unwrap_or_default(),
            b"cNvPr" if !is_named => {
                self.name = text(b"name");
                self.alt_text = text(b"descr");
                return true;
            }
            _ => {}
        }
        false
    }
}

/// Where an element is, and its local name.
type NamedElement = (Range<usize>, String);

/// The first element that isn't about alternatives.
fn own_element(xml: &str, part: &str) -> Result<Option<NamedElement>> {
    let mut reader = XmlReader::new(xml.as_bytes(), part);
    loop {
        let tag = match reader.next_token()? {
            Token::Start(tag) => tag,
            Token::End | Token::Text(_) => continue,
            Token::Finish => return Ok(None),
        };
        if matches!(tag.local_name(), b"AlternateContent" | b"Choice") {
            continue;
        }

        let name = String::from_utf8_lossy(tag.local_name()).into_owned();
        let tag_bytes = tag.byte_count();
        return Ok(Some((element_after(&mut reader, tag_bytes)?, name)));
    }
}

/// Reads up to the end of the element whose tag of so many bytes was given last.
fn element_after(reader: &mut XmlReader<&[u8]>, tag_bytes: usize) -> Result<Range<usize>> {
    let start = usize_from_u64(reader.offset()) - tag_bytes;
    reader.skip_element()?;
    Ok(start..usize_from_u64(reader.offset()))
}
