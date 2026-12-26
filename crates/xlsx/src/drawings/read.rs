use std::fmt;
use std::io::{Read, Seek};
use std::ops::Range;
use std::rc::Rc;

use sheetwrite_base::number_conversion::usize_from_u64;
use sheetwrite_base::{Axis, CellPos, Col, Row};
use sheetwrite_document::{
    AltText, Anchor, AnchorAtCell, AnchorAtPosition, Contents, Corner, Emu, FileProblems, Images,
    KeptFrame, Layer, Loss, NewIds, OnDemandObject, ProblemCode, SealedFrame, SealedPiece, SheetId,
    ShortText, Size, Span,
};

use super::frame::Place;
use super::named_sheets::{FoundSheets, SheetNames};
use crate::error::{Error, PackageFault, Result};
use crate::number::{parse_flag, parse_number};
use crate::package::relationships::{Relationship, Target};
use crate::package::sealed::{NotSealed, Sealer};
use crate::package::PackageReader;
use crate::subjects;
use crate::xml::kept_element::{IdInXml, KeptElement};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::xml::writer::OpenTag;

const NO_PLACE: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "The place of an object in a drawing can't be read. It was left out.",
);

/// Where rows and columns start, which only the settings of the sheet say.
pub trait LinePlaces {
    /// From the start of the sheet, in EMU.
    fn start_of(&self, axis: Axis, line: u32) -> u64;
}

/// What reading a drawing needs from the workbook that its objects go to.
pub struct DrawingTarget<'t> {
    /// In the order of the file.
    pub sheet_ids: &'t [SheetId],
    pub lines: &'t dyn LinePlaces,
    pub new_ids: &'t NewIds,
    pub images: &'t mut Images,
    pub contents: &'t mut Contents,
}

impl fmt::Debug for DrawingTarget<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DrawingTarget")
            .field("sheet_ids", &self.sheet_ids)
            .finish_non_exhaustive()
    }
}

/// One object of a drawing, for the subject that reads its kind.
pub(crate) struct FoundFrame<'f> {
    pub(crate) place: Place,
    pub(crate) name: Option<ShortText>,
    pub(crate) alt_text: Option<AltText>,
    /// The subject's own element, without `mc:AlternateContent` around it.
    pub(crate) element: &'f str,
    links: &'f [Relationship],
    part: &'f str,
}

impl<'f> FoundFrame<'f> {
    pub(crate) fn xml(&self) -> XmlReader<&'f [u8]> {
        XmlReader::new(self.element.as_bytes(), self.part)
    }

    pub(crate) fn target_part(&self, link: &str) -> Option<&'f str> {
        let mut links = self.links.iter();
        match &links.find(|known| known.id == link)?.target {
            Target::Part(name) => Some(name),
            Target::Location(_) | Target::External(_) | Target::Unusable(_) => None,
        }
    }
}

/// What subjects read besides the frame itself.
pub(crate) struct FrameSources<'s> {
    pub(crate) parts: &'s mut dyn PartSource,
    pub(crate) images: &'s mut Images,
    pub(crate) contents: &'s mut Contents,
    /// The whole frame, if it can be kept. Whoever reads the frame takes it along.
    pub(crate) original: Option<SealedFrame>,
}

pub(crate) trait PartSource {
    fn bytes(&mut self, name: &str) -> Result<Rc<[u8]>, NotSealed>;
}

impl<F: Read + Seek> PartSource for PackageReader<F> {
    fn bytes(&mut self, name: &str) -> Result<Rc<[u8]>, NotSealed> {
        self.shared_bytes(name)
    }
}

/// The drawing then keeps the frame with all its parts, so nobody can lose one.
#[derive(Debug)]
pub(crate) struct NotRead(pub(crate) Option<Loss<'static>>);

pub(crate) type ReadFrame =
    fn(&FoundFrame<'_>, &mut FrameSources<'_>) -> Result<OnDemandObject, NotRead>;

/// The objects of a drawing, from the lowest to the highest.
pub(crate) fn read_drawing<F: Read + Seek>(
    package: &mut PackageReader<F>,
    part: &str,
    sheets: (&[String], usize),
    target: &mut DrawingTarget<'_>,
    problems: &mut FileProblems,
) -> Result<Vec<OnDemandObject>> {
    let xml = package.text(part)?;
    let relationships = package.relationships(part)?;
    let names = SheetNames {
        names: sheets.0,
        ids: target.sheet_ids,
        own: sheets.1,
    };

    let mut objects = Vec::new();
    for (index, raw) in raw_frames(&xml, part)?.into_iter().enumerate() {
        let Some(anchor) = raw.anchor.settle(target.lines) else {
            problems.report(NO_PLACE, None);
            continue;
        };

        let cell = anchor.first_cell();
        let place = Place {
            id: target.new_ids.next(),
            anchor,
            layer: Layer(i32::try_from(index).unwrap_or(i32::MAX)),
            is_unlocked: raw.is_unlocked,
            is_left_out_of_print: raw.is_left_out_of_print,
        };

        let sealed = seal(package, &raw, part, &relationships, names, target.contents);
        let original = match sealed {
            Ok(frame) => Some(frame),
            Err(reason) => {
                problems.report(reason.loss(), cell);
                None
            }
        };

        let found = FoundFrame {
            name: raw.name.as_deref().and_then(ShortText::new),
            alt_text: raw.alt_text.as_deref().and_then(AltText::new),
            element: &raw.xml[raw.element.clone()],
            links: &relationships,
            part,
            place,
        };
        let mut sources = FrameSources {
            parts: &mut *package,
            images: &mut *target.images,
            contents: &mut *target.contents,
            original: original.clone(),
        };

        let read = subjects::reader_of_frame(&raw.kind).map_or(Err(NotRead(None)), |read_frame| {
            read_frame(&found, &mut sources)
        });
        match read {
            Ok(object) => objects.push(object),
            Err(NotRead(loss)) => {
                if let Some(known) = loss {
                    problems.report(known, cell);
                }
                objects.extend(original.map(|frame| kept_frame(found.place, frame)));
            }
        }
    }

    Ok(objects)
}

fn kept_frame(place: Place, frame: SealedFrame) -> OnDemandObject {
    OnDemandObject::KeptFrame(Box::new(KeptFrame {
        id: place.id,
        anchor: place.anchor,
        layer: place.layer,
        is_unlocked: place.is_unlocked,
        is_left_out_of_print: place.is_left_out_of_print,
        frame,
    }))
}

fn seal<F: Read + Seek>(
    package: &mut PackageReader<F>,
    raw: &RawFrame,
    part: &str,
    relationships: &[Relationship],
    sheets: SheetNames<'_>,
    contents: &mut Contents,
) -> Result<SealedFrame, NotSealed> {
    let element = KeptElement::check(raw.xml.as_bytes(), part)?;
    let named: Vec<&String> = element
        .ids()
        .filter_map(|id| match id {
            IdInXml::Link(link) => Some(link),
            IdInXml::Shape(_) | IdInXml::ConnectorEnd(_) => None,
        })
        .collect();
    let own_links = relationships
        .iter()
        .filter(|link| named.contains(&&link.id));
    let own: Vec<Relationship> = own_links.cloned().collect();

    let (links, parts) = Sealer::new(contents).seal(package, &own)?;

    let mut found = FoundSheets::default();
    found.add_xml(raw.xml.as_bytes(), part, sheets)?;
    found.add_places(links.as_slice(), sheets);
    for below in parts.as_slice() {
        found.add_places(below.links.as_slice(), sheets);
        if below.content_type.as_str().ends_with("+xml") {
            let bytes = contents.get(below.content);
            let known = bytes.ok_or_else(|| Error::from(PackageFault::MissingPart))?;
            found.add_xml(known, below.name.as_str(), sheets)?;
        }
    }

    let content = contents
        .add(Rc::from(raw.xml.as_bytes()))
        .map_err(|_refusal| NotSealed::TooLarge)?;
    let (named_sheets, may_name_any_sheet) = found.finish();
    Ok(SealedFrame {
        piece: SealedPiece {
            content,
            links,
            parts,
        },
        named_sheets,
        may_name_any_sheet,
    })
}

/// What the XML says about one frame, before anything around it is asked.
struct RawFrame {
    /// The content of the anchor, which stands alone.
    xml: String,
    /// The subject's own element in it.
    element: Range<usize>,
    /// The namespace of a graphic, or the local name of the element.
    kind: String,
    name: Option<String>,
    alt_text: Option<String>,
    anchor: RawAnchor,
    is_unlocked: bool,
    is_left_out_of_print: bool,
}

#[derive(Default)]
struct RawAnchor {
    kind: AnchorKind,
    from: [Option<u64>; 4],
    to: [Option<u64>; 4],
    position: [Option<u64>; 2],
    size: [Option<u64>; 2],
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AnchorKind {
    #[default]
    Span,
    Cell,
    Fixed,
}

/// A namespace that an element around the frame declares, as written.
type Declaration = (Vec<u8>, String);

/// An object can lie a little outside of the sheet, where no cell is.
fn coordinate(written: &[u8]) -> Option<u64> {
    let number = parse_number(written)?;
    if number <= 0.0 {
        return Some(0);
    }

    let digits = format!("{number:.0}");
    digits.parse().ok().filter(|length| *length <= Emu::MAX)
}

fn raw_frames(xml: &str, part: &str) -> Result<Vec<RawFrame>> {
    let mut reader = XmlReader::new(xml.as_bytes(), part);
    let mut declared: Vec<Declaration> = Vec::new();
    let mut frames = Vec::new();
    // The condition of a choice around an anchor, as for form controls.
    let mut condition: Option<String> = None;

    loop {
        let start = match reader.next_token()? {
            Token::Start(tag) => {
                let name = tag.local_name();
                if name == b"Fallback" {
                    reader.skip_element()?;
                    continue;
                }

                let kind = match name {
                    b"twoCellAnchor" => match tag.attribute(b"editAs").map(|mode| mode.bytes()) {
                        Some(b"oneCell") => Some(AnchorKind::Cell),
                        Some(b"absolute") => Some(AnchorKind::Fixed),
                        Some(_) | None => Some(AnchorKind::Span),
                    },
                    b"oneCellAnchor" => Some(AnchorKind::Cell),
                    b"absoluteAnchor" => Some(AnchorKind::Fixed),
                    _ => None,
                };
                if name == b"Choice" {
                    condition = tag
                        .attribute(b"Requires")
                        .map(|prefixes| prefixes.decode().into_owned());
                }
                if kind.is_none() {
                    add_declarations(tag, &mut declared);
                }
                kind
            }
            Token::Finish => return Ok(frames),
            // Anchors and fallbacks are read to their end, so this is the end of a choice.
            Token::End => {
                condition = None;
                continue;
            }
            Token::Text(_) => continue,
        };

        if let Some(kind) = start {
            let anchor = RawAnchor {
                kind,
                ..RawAnchor::default()
            };
            frames.extend(raw_frame(
                &mut reader,
                xml,
                anchor,
                &declared,
                condition.as_deref(),
                part,
            )?);
        }
    }
}

fn add_declarations(tag: StartTag<'_>, declared: &mut Vec<Declaration>) {
    for attribute in tag.attributes() {
        let name = attribute.name;
        if name == b"xmlns" || name.starts_with(b"xmlns:") {
            declared.retain(|(known, _)| known != name);
            let written = String::from_utf8_lossy(attribute.value.bytes());
            declared.push((name.to_vec(), written.into_owned()));
        }
    }
}

/// Reads up to the end of the anchor. `None` for one without an object.
fn raw_frame(
    reader: &mut XmlReader<&[u8]>,
    xml: &str,
    mut anchor: RawAnchor,
    declared: &[Declaration],
    condition: Option<&str>,
    part: &str,
) -> Result<Option<RawFrame>> {
    let mut content = None;
    let (mut is_unlocked, mut is_left_out_of_print) = (false, false);

    loop {
        let (start, name_end, own) = match reader.next_token()? {
            Token::Start(tag) => {
                let pair = |names: [&[u8]; 2]| {
                    names.map(|name| tag.attribute(name).and_then(|at| coordinate(at.bytes())))
                };
                match tag.local_name() {
                    b"from" => {
                        anchor.from = read_corner(reader)?;
                        continue;
                    }
                    b"to" => {
                        anchor.to = read_corner(reader)?;
                        continue;
                    }
                    b"pos" => {
                        anchor.position = pair([b"x", b"y"]);
                        reader.skip_element()?;
                        continue;
                    }
                    b"ext" => {
                        anchor.size = pair([b"cx", b"cy"]);
                        reader.skip_element()?;
                        continue;
                    }
                    b"clientData" => {
                        let is_off = |name: &[u8]| {
                            let flag = tag.attribute(name);
                            flag.is_some_and(|written| !parse_flag(written.bytes()))
                        };
                        is_unlocked = is_off(b"fLocksWithSheet");
                        is_left_out_of_print = is_off(b"fPrintsWithSheet");
                        reader.skip_element()?;
                        continue;
                    }
                    _ => {}
                }

                let mut own = Vec::new();
                add_declarations(tag, &mut own);
                let bytes = tag.byte_count();
                (bytes, 1 + tag.name().len(), own)
            }
            Token::End => break,
            Token::Text(_) => continue,
            Token::Finish => return Ok(None),
        };

        let first = usize_from_u64(reader.offset()) - start;
        reader.skip_element()?;
        let last = usize_from_u64(reader.offset());
        content.get_or_insert((first..last, name_end, own));
    }

    let Some((place, name_end, own)) = content else {
        return Ok(None);
    };
    let alone = standing_alone(&xml[place], name_end, &own, declared, condition);
    let Some(described) = Described::read(&alone, part)? else {
        return Ok(None);
    };

    Ok(Some(RawFrame {
        element: described.element,
        kind: described.kind,
        name: described.name,
        alt_text: described.alt_text,
        xml: alone,
        anchor,
        is_unlocked,
        is_left_out_of_print,
    }))
}

/// With the namespaces that it had from the elements around it. A choice around the whole anchor
/// goes inside of it, where it says the same.
fn standing_alone(
    element: &str,
    name_end: usize,
    own: &[Declaration],
    declared: &[Declaration],
    condition: Option<&str>,
) -> String {
    // The condition of a choice names prefixes without a colon.
    let has_conditions = condition.is_some() || element.contains("Requires=");
    let mut missing = String::new();
    for (name, namespace) in declared {
        let written = String::from_utf8_lossy(name);
        let is_used = written
            .strip_prefix("xmlns:")
            .is_none_or(|prefix| has_conditions || element.contains(&format!("{prefix}:")));
        if is_used && !own.iter().any(|(known, _)| known == name) {
            missing.extend([
                " ",
                &written,
                "=\"",
                &namespace.replace('"', "&quot;"),
                "\"",
            ]);
        }
    }

    let Some(prefixes) = condition else {
        let (tag, rest) = element.split_at(name_end);
        return format!("{tag}{missing}{rest}");
    };

    let mut xml = String::new();
    let mut alternatives = OpenTag::new(&mut xml, "mc:AlternateContent")
        .attribute_piece(&missing)
        .content();
    alternatives
        .child("mc:Choice")
        .attribute("Requires", prefixes)
        .content()
        .piece(element);
    alternatives.fixed("<mc:Fallback/>");
    alternatives.end();
    xml
}

fn read_corner(reader: &mut XmlReader<&[u8]>) -> Result<[Option<u64>; 4]> {
    let mut corner = [None; 4];
    let mut place = None;
    loop {
        match reader.next_token()? {
            Token::Start(tag) => {
                let names: [&[u8]; 4] = [b"col", b"colOff", b"row", b"rowOff"];
                place = names.iter().position(|name| *name == tag.local_name());
                if place.is_none() {
                    reader.skip_element()?;
                }
            }
            Token::Text(text) => {
                if let Some(index) = place {
                    corner[index] = coordinate(text.bytes());
                }
            }
            // The end of a number, or of the corner itself.
            Token::End if place.take().is_some() => {}
            Token::End | Token::Finish => return Ok(corner),
        }
    }
}

/// What a frame says about itself, whoever reads it.
struct Described {
    element: Range<usize>,
    kind: String,
    name: Option<String>,
    alt_text: Option<String>,
}

impl Described {
    fn read(xml: &str, part: &str) -> Result<Option<Self>> {
        let Some((element, local_name)) = own_element(xml, part)? else {
            return Ok(None);
        };

        let mut reader = XmlReader::new(xml[element.clone()].as_bytes(), part);
        let mut described = Self {
            element,
            kind: local_name,
            name: None,
            alt_text: None,
        };
        let mut is_named = false;
        loop {
            match reader.next_token()? {
                Token::Start(tag) => {
                    let text = |name: &[u8]| tag.attribute(name).map(|at| at.decode().into_owned());
                    match tag.local_name() {
                        b"graphicData" => described.kind = text(b"uri").unwrap_or_default(),
                        // Those of a group's members come after its own.
                        b"cNvPr" if !is_named => {
                            is_named = true;
                            described.name = text(b"name");
                            described.alt_text = text(b"descr");
                        }
                        _ => {}
                    }
                }
                Token::End | Token::Text(_) => {}
                Token::Finish => return Ok(Some(described)),
            }
        }
    }
}

/// The first element that isn't about alternatives, with its local name.
fn own_element(xml: &str, part: &str) -> Result<Option<(Range<usize>, String)>> {
    let mut reader = XmlReader::new(xml.as_bytes(), part);
    loop {
        let (tag_bytes, name) = match reader.next_token()? {
            Token::Start(tag) if matches!(tag.local_name(), b"AlternateContent" | b"Choice") => {
                continue;
            }
            Token::Start(tag) => {
                let name = String::from_utf8_lossy(tag.local_name()).into_owned();
                (tag.byte_count(), name)
            }
            Token::End | Token::Text(_) => continue,
            Token::Finish => return Ok(None),
        };

        let start = usize_from_u64(reader.offset()) - tag_bytes;
        reader.skip_element()?;
        return Ok(Some((start..usize_from_u64(reader.offset()), name)));
    }
}

impl RawAnchor {
    /// `None` when a number is missing.
    fn settle(&self, lines: &dyn LinePlaces) -> Option<Anchor> {
        if self.kind == AnchorKind::Fixed && self.from[0].is_none() {
            let [from_left, from_top] = both(self.position)?;
            return Some(Anchor::Fixed(AnchorAtPosition {
                from_left,
                from_top,
                size: size_of(both(self.size)?),
            }));
        }

        let from = corner(self.from)?;
        if let Some(size) = both(self.size) {
            return Some(Anchor::Cell(AnchorAtCell {
                corner: from,
                size: size_of(size),
            }));
        }

        let to = corner(self.to)?;
        let [start, end] = [&from, &to].map(|at| {
            let left = lines.start_of(Axis::Column, at.cell.col.index()) + at.x_offset.get();
            let top = lines.start_of(Axis::Row, at.cell.row.index()) + at.y_offset.get();
            [left, top]
        });
        let length = |place: usize| Emu::new(end[place].saturating_sub(start[place]));
        let size = || Some(size_of([length(0)?, length(1)?]));

        match self.kind {
            // Some programs swap the corners of a line that goes up.
            AnchorKind::Span => Span::new(from.clone(), to.clone())
                .or_else(|| Span::new(from.clone(), from))
                .map(Anchor::Span),
            AnchorKind::Cell => Some(Anchor::Cell(AnchorAtCell {
                size: size()?,
                corner: from,
            })),
            AnchorKind::Fixed => Some(Anchor::Fixed(AnchorAtPosition {
                from_left: Emu::new(start[0])?,
                from_top: Emu::new(start[1])?,
                size: size()?,
            })),
        }
    }
}

fn both(lengths: [Option<u64>; 2]) -> Option<[Emu; 2]> {
    let [first, second] = lengths;
    Some([Emu::new(first?)?, Emu::new(second?)?])
}

const fn size_of([width, height]: [Emu; 2]) -> Size {
    Size { width, height }
}

/// A place past the end of the sheet counts as its last line.
fn corner([column, x_offset, row, y_offset]: [Option<u64>; 4]) -> Option<Corner> {
    let line = |axis: Axis, written: u64| {
        let last = axis.length() - 1;
        u32::try_from(written).map_or(last, |known| known.min(last))
    };
    Some(Corner {
        cell: CellPos {
            row: Row::new(line(Axis::Row, row?))?,
            col: Col::new(line(Axis::Column, column?))?,
        },
        x_offset: Emu::new(x_offset.unwrap_or(0))?,
        y_offset: Emu::new(y_offset.unwrap_or(0))?,
    })
}

#[cfg(test)]
mod tests;
