use std::io::Write;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::{
    Anchor, ContentId, Contents, Corner, FileProblems, ImageFormat, Loss, ProblemCode, SealedPiece,
    Size,
};

use super::frame::{Frame, FrameContent, FramePart, Given, NewFrame, NewFramePart, Place};
use super::{DIAGRAM_DATA, DRAWINGML_NAMESPACE, DRAWING_NAMESPACE};
use crate::error::{PackageFault, Result};
use crate::file_words::FileWord as _;
use crate::package::relationships::{Relationship, Target};
use crate::package::sealed::{shared_target, Written};
use crate::package::{PackageWriter, PartName};
use crate::xml::kept_element::{ChangedIds, CheckedXml, IdInXml, KeptElement};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::writer::{Element, OpenTag};
use crate::xml::OFFICE_RELATIONSHIPS;

const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const IMAGE_STEM: &str = "xl/media/image";

const DIAGRAM: Loss<'static> = (
    ProblemCode::DrawingNotSaved,
    "A copied or moved diagram can't be saved beside one that is on the sheet already.",
);
const CONTROL: Loss<'static> = (
    ProblemCode::DrawingNotSaved,
    "A form control or an embedded object, such as a button, a check box or a list box, can't be \
     saved yet. Only a hidden shape of it stays in the file.",
);
const ORIGINAL: Loss<'static> = (
    ProblemCode::OriginalNotKept,
    "An object from the file was changed here, so what only Excel knows of it, such as its border, \
     a link or a macro, can't be saved.",
);
const CONNECTOR_END: Loss<'static> = (
    ProblemCode::ConnectorEnd,
    "A connector lost the object at one of its ends. It stays where it is.",
);

/// Everything in it gets its number before the first byte is written.
#[derive(Default)]
pub(crate) struct NewDrawing<'a> {
    frames: Vec<Box<dyn Frame + 'a>>,
}

struct Settled<'a> {
    place: Place,
    content: SettledContent<'a>,
}

enum SettledContent<'a> {
    Kept {
        xml: CheckedXml,
        piece: &'a SealedPiece,
        /// Links that another frame has under their id already.
        new_links: FxHashMap<&'a str, String>,
    },
    New {
        frame: &'a dyn NewFrame,
        given: Given,
        parts: Vec<FramePart<'a>>,
    },
}

/// The ids that the drawing's own XML names.
struct LinkIds {
    taken: FxHashSet<String>,
    /// Of kept frames only, settled so far, with what another frame can lead to as well.
    kept: FxHashMap<String, Option<ContentId>>,
    last_given: u32,
}

impl LinkIds {
    /// An id that some kept frame names is given to no other link.
    fn of<'p>(pieces: impl Iterator<Item = &'p SealedPiece>) -> Self {
        let links = pieces.flat_map(|piece| piece.links.as_slice());
        Self {
            taken: links.map(|link| link.id.as_str().to_owned()).collect(),
            kept: FxHashMap::default(),
            last_given: 0,
        }
    }

    fn next(&mut self) -> String {
        loop {
            self.last_given += 1;
            let id = format!("rId{}", self.last_given);
            if self.taken.insert(id.clone()) {
                return id;
            }
        }
    }

    /// New ids for the links whose own id leads to something else in this drawing, as for a copy
    /// of a chart, or a shape that somebody cut to a sheet that has some.
    fn settle<'p>(&mut self, piece: &'p SealedPiece) -> FxHashMap<&'p str, String> {
        let mut new_ids = FxHashMap::default();
        for link in piece.links.as_slice() {
            let own_id = link.id.as_str();
            let target = shared_target(piece, link);
            match self.kept.get(own_id) {
                None => {
                    self.kept.insert(own_id.to_owned(), target);
                }
                Some(known) if target.is_some() && *known == target => {}
                Some(_) => {
                    new_ids.insert(own_id, self.next());
                }
            }
        }
        new_ids
    }
}

impl<'a> NewDrawing<'a> {
    pub(crate) fn add(&mut self, frame: impl Frame + 'a) {
        self.frames.push(Box::new(frame));
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub(crate) fn write<W: Write>(
        &self,
        mut package: PackageWriter<W>,
        name: PartName,
        contents: &Contents,
        problems: &mut FileProblems,
    ) -> Result<PackageWriter<W>> {
        let own = self.frames.iter();
        let mut placed: Vec<_> = own.map(|frame| (frame.place(), frame.content())).collect();
        // A later frame lies above an earlier one.
        placed.sort_by(|(one, _), (other, _)| (one.layer, &one.id).cmp(&(other.layer, &other.id)));
        report_originals(&placed, name.as_str(), contents, problems)?;
        let frames = settle(placed, name.as_str(), contents, problems)?;

        let mut relationships = Vec::new();
        for frame in &frames {
            package = write_parts(package, &frame.content, contents, &mut relationships)?;
        }

        // Two kept frames can name the same image by the same id.
        let mut written_ids = FxHashSet::default();
        relationships.retain(|own| written_ids.insert(own.id.clone()));

        let mut part = package.start_claimed(name, CONTENT_TYPE)?;
        for relationship in relationships {
            part.relate_with_id(relationship)?;
        }
        part.write(drawing_xml(&frames).as_bytes())?;
        part.finish()
    }
}

/// Reports each object that is written anew and says less than its original did.
fn report_originals(
    frames: &[(Place, FrameContent<'_>)],
    part_name: &str,
    contents: &Contents,
    problems: &mut FileProblems,
) -> Result<()> {
    for (place, content) in frames {
        let FrameContent::New {
            frame,
            original: Some(piece),
        } = content
        else {
            continue;
        };

        let bytes = contents
            .get(piece.content)
            .ok_or(PackageFault::MissingPart)?;
        if says_more(XmlReader::new(bytes, part_name), *frame)? {
            problems.report(ORIGINAL, place.anchor.first_cell());
        }
    }
    Ok(())
}

fn says_more(mut original: XmlReader<&[u8]>, frame: &dyn NewFrame) -> Result<bool> {
    loop {
        match original.next_token()? {
            Token::Start(tag) => {
                let runs_macro = tag
                    .attribute(b"macro")
                    .is_some_and(|name| !name.bytes().is_empty());
                if runs_macro || !frame.says(tag) {
                    return Ok(true);
                }
            }
            Token::End | Token::Text(_) => {}
            Token::Finish => return Ok(false),
        }
    }
}

/// Kept frames have their numbers and ids already, so they come first.
fn settle<'a>(
    frames: Vec<(Place, FrameContent<'a>)>,
    part_name: &str,
    contents: &Contents,
    problems: &mut FileProblems,
) -> Result<Vec<Settled<'a>>> {
    let mut checked = FxHashMap::default();
    let mut pieces: Vec<(usize, &'a SealedPiece)> = Vec::new();
    for (index, (_, content)) in frames.iter().enumerate() {
        if let FrameContent::Sealed(piece) = content {
            let bytes = contents
                .get(piece.content)
                .ok_or(PackageFault::MissingPart)?;
            checked.insert(index, KeptElement::check(bytes, part_name)?);
            pieces.push((index, piece));
        }
    }

    let mut link_ids = LinkIds::of(pieces.iter().map(|(_, piece)| *piece));
    // The ids of a diagram can't change, so no other frame takes them first.
    pieces.sort_by_key(|(_, piece)| !has_diagram(piece));
    let mut links_by_frame: FxHashMap<_, _> = pieces
        .into_iter()
        .map(|(index, piece)| (index, link_ids.settle(piece)))
        .collect();

    let mut numbers = ShapeNumbers::of(checked.values());
    let mut numbered = Vec::new();
    for (index, (place, content)) in frames.iter().enumerate() {
        let (FrameContent::Sealed(piece), Some(xml), Some(new_links)) =
            (content, checked.get(&index), links_by_frame.remove(&index))
        else {
            continue;
        };

        if !new_links.is_empty() && has_diagram(piece) {
            problems.report(DIAGRAM, place.anchor.first_cell());
            continue;
        }

        for _ in 0..xml.control_count() {
            problems.report(CONTROL, place.anchor.first_cell());
        }
        numbered.push((index, xml, numbers.settle(xml), new_links));
    }

    let mut kept = FxHashMap::default();
    for (index, xml, own_numbers, new_links) in numbered {
        // A line can end at a frame that comes after it.
        let new_ids = ChangedIds {
            links: new_links,
            ..numbers.with_ends(xml, own_numbers)
        };
        kept.insert(index, (xml.with_ids(&new_ids), new_ids.links));
    }
    for _ in 0..numbers.lost_end_count(checked.values()) {
        problems.report(CONNECTOR_END, None);
    }

    let settled = frames.into_iter().enumerate();
    Ok(settled
        .filter_map(|(index, (place, wanted))| {
            let content = match wanted {
                FrameContent::Sealed(piece) => {
                    let (xml, new_links) = kept.remove(&index)?;
                    SettledContent::Kept {
                        xml,
                        piece,
                        new_links,
                    }
                }
                FrameContent::New { frame, .. } => {
                    let parts = frame.parts();
                    let given = Given {
                        number: numbers.next(),
                        links: parts.iter().map(|_| link_ids.next()).collect(),
                    };
                    SettledContent::New {
                        frame,
                        given,
                        parts,
                    }
                }
            };
            Some(Settled { place, content })
        })
        .collect())
}

/// The ids of its links can't change, because its data names them too.
fn has_diagram(piece: &SealedPiece) -> bool {
    let mut links = piece.links.as_slice().iter();
    links.any(|link| link.kind.as_str().ends_with(DIAGRAM_DATA))
}

/// The numbers by which connectors find the shapes at their ends.
struct ShapeNumbers {
    taken: FxHashSet<u32>,
    /// What each number of a kept frame became: in the first frame that has it, in the first copy
    /// of that, and so on.
    kept: FxHashMap<u32, Vec<u32>>,
    last_given: u32,
}

/// The numbers of one kept frame.
struct OwnNumbers {
    /// By those that the frame has.
    new: FxHashMap<u32, u32>,
    /// How many earlier frames have the same ones.
    copy: usize,
}

impl ShapeNumbers {
    /// A number that some frame names is given to no other one, also when nobody has it.
    fn of<'k, 'x: 'k>(frames: impl Iterator<Item = &'k KeptElement<'x>>) -> Self {
        let numbers = frames.flat_map(KeptElement::ids).filter_map(|id| match id {
            IdInXml::Shape(number) | IdInXml::ConnectorEnd(number) => Some(*number),
            IdInXml::Link(_) => None,
        });
        Self {
            taken: numbers.collect(),
            kept: FxHashMap::default(),
            // Excel's drawing itself is 1.
            last_given: 1,
        }
    }

    fn next(&mut self) -> u32 {
        loop {
            self.last_given += 1;
            if self.taken.insert(self.last_given) {
                return self.last_given;
            }
        }
    }

    /// New numbers for the shapes of a frame whose own ones an earlier frame has, as for a copy of
    /// a picture.
    fn settle(&mut self, xml: &KeptElement<'_>) -> OwnNumbers {
        let mut own = FxHashSet::default();
        own.extend(xml.ids().filter_map(|id| match id {
            // Excel gives 0 to what older programs show in place of a frame.
            IdInXml::Shape(number) if *number != 0 => Some(*number),
            IdInXml::Shape(_) | IdInXml::ConnectorEnd(_) | IdInXml::Link(_) => None,
        }));

        let mut settled = OwnNumbers {
            new: FxHashMap::default(),
            copy: 0,
        };
        for number in own {
            let copy = self.kept.get(&number).map_or(0, Vec::len);
            let new = if copy == 0 { number } else { self.next() };
            self.kept.entry(number).or_default().push(new);
            settled.new.insert(number, new);
            settled.copy = settled.copy.max(copy);
        }
        settled
    }

    /// As recorded in Excel 16.0: a copy of a line joins the copies of the shapes at its ends, and
    /// loses an end whose shape wasn't copied with it.
    fn with_ends<'n>(&self, xml: &KeptElement<'_>, own: OwnNumbers) -> ChangedIds<'n> {
        let mut new_ids = ChangedIds {
            shapes: own.new,
            ..ChangedIds::default()
        };
        for id in xml.ids() {
            let IdInXml::ConnectorEnd(end) = id else {
                continue;
            };
            if new_ids.shapes.contains_key(end) {
                continue;
            }

            let of_copy = self.kept.get(end).and_then(|frames| frames.get(own.copy));
            if let Some(new) = of_copy {
                new_ids.shapes.insert(*end, *new);
            } else if own.copy > 0 {
                new_ids.lost_ends.insert(*end);
            } else {
                // Its shape isn't in the drawing any more, which is reported.
            }
        }
        new_ids
    }

    /// The ends of connectors at shapes that aren't in the drawing as the file had them.
    fn lost_end_count<'k, 'x: 'k>(
        &self,
        frames: impl Iterator<Item = &'k KeptElement<'x>>,
    ) -> usize {
        let ids = frames.flat_map(KeptElement::ids);
        ids.filter(|id| matches!(id, IdInXml::ConnectorEnd(end) if !self.kept.contains_key(end)))
            .count()
    }
}

fn write_parts<W: Write>(
    mut package: PackageWriter<W>,
    content: &SettledContent<'_>,
    contents: &Contents,
    relationships: &mut Vec<Relationship>,
) -> Result<PackageWriter<W>> {
    match content {
        SettledContent::Kept {
            piece, new_links, ..
        } => {
            let (rest, own) = package.write_sealed(piece, contents)?;
            package = rest;
            for mut relationship in own {
                if let Some(new_id) = new_links.get(relationship.id.as_str()) {
                    relationship.id.clone_from(new_id);
                }
                relationships.push(relationship);
            }
        }
        SettledContent::New { given, parts, .. } => {
            for (id, part) in given.links.iter().zip(parts) {
                let (rest, relationship) = write_part(package, part, id, contents)?;
                package = rest;
                relationships.push(relationship);
            }
        }
    }

    Ok(package)
}

/// Writes the part with all below it, and gives the relationship for its owner.
fn write_part<W: Write>(
    package: PackageWriter<W>,
    part: &FramePart<'_>,
    id: &str,
    contents: &Contents,
) -> Written<W, Relationship> {
    let related = |kind: &str, name: String| Relationship {
        id: id.to_owned(),
        kind: kind.to_owned(),
        target: Target::Part(name),
    };

    match part {
        FramePart::New(new_part) => {
            let (rest, name) = write_new_part(package, new_part, contents)?;
            Ok((rest, related(new_part.kind.relationship, name)))
        }
        FramePart::Image(image, format) => {
            let claim = |package: &mut PackageWriter<W>| {
                package.claim_numbered_name(IMAGE_STEM, extension_of(*format))
            };
            let (rest, name) = package.write_image(*image, format.word(), contents, claim)?;
            Ok((
                rest,
                related(&format!("{OFFICE_RELATIONSHIPS}/image"), name),
            ))
        }
        FramePart::Of {
            relationship,
            piece,
            name,
        } => {
            let (rest, written) = package.write_sealed_part(name.as_str(), piece, contents)?;
            Ok((rest, related(relationship, written)))
        }
    }
}

fn write_new_part<W: Write>(
    mut package: PackageWriter<W>,
    part: &NewFramePart<'_>,
    contents: &Contents,
) -> Written<W, String> {
    let mut below = Vec::with_capacity(part.below.len());
    for lower in &part.below {
        let (rest, relationship) = write_part(package, &lower.part, lower.id, contents)?;
        package = rest;
        below.push(relationship);
    }

    let claimed = package.claim_numbered_name(part.kind.stem, ".xml");
    let name = claimed.as_str().to_owned();
    let mut new_part = package.start_claimed(claimed, part.kind.content_type)?;
    for relationship in below {
        new_part.relate_with_id(relationship)?;
    }

    let mut xml = String::new();
    (part.write)(&mut xml);
    new_part.write(xml.as_bytes())?;
    Ok((new_part.finish()?, name))
}

fn drawing_xml(frames: &[Settled<'_>]) -> String {
    let mut xml = String::new();
    let mut drawing = OpenTag::root(&mut xml, "xdr:wsDr")
        .attribute("xmlns:xdr", DRAWING_NAMESPACE)
        .attribute("xmlns:a", DRAWINGML_NAMESPACE)
        .attribute("xmlns:r", OFFICE_RELATIONSHIPS)
        .content();

    for Settled { place, content } in frames {
        let mut anchor = open_anchor(&mut drawing, &place.anchor);
        match content {
            SettledContent::Kept { xml: kept, .. } => anchor.kept(kept),
            SettledContent::New { frame, given, .. } => frame.write(&mut anchor, given),
        }

        // Both are on without it.
        let turned_off = |is_off: bool| is_off.then_some(false);
        anchor
            .child("xdr:clientData")
            .optional_attribute("fLocksWithSheet", turned_off(place.is_unlocked))
            .optional_attribute("fPrintsWithSheet", turned_off(place.is_left_out_of_print));
    }

    drawing.end();
    xml
}

fn open_anchor<'e>(drawing: &'e mut Element<'_>, anchor: &Anchor) -> Element<'e> {
    match anchor {
        Anchor::Span(span) => {
            let mut element = drawing.child("xdr:twoCellAnchor").content();
            write_corner(&mut element, "xdr:from", span.from());
            write_corner(&mut element, "xdr:to", span.to());
            element
        }

        Anchor::Cell(at_cell) => {
            let mut element = drawing.child("xdr:oneCellAnchor").content();
            write_corner(&mut element, "xdr:from", &at_cell.corner);
            write_size(&mut element, &at_cell.size);
            element
        }

        Anchor::Fixed(fixed) => {
            let mut element = drawing.child("xdr:absoluteAnchor").content();
            element
                .child("xdr:pos")
                .attribute("x", fixed.from_left.get())
                .attribute("y", fixed.from_top.get());
            write_size(&mut element, &fixed.size);
            element
        }
    }
}

fn write_corner(anchor: &mut Element<'_>, name: &'static str, corner: &Corner) {
    let mut element = anchor.child(name).content();
    element.child("xdr:col").text(corner.cell.col.index());
    element.child("xdr:colOff").text(corner.x_offset.get());
    element.child("xdr:row").text(corner.cell.row.index());
    element.child("xdr:rowOff").text(corner.y_offset.get());
}

fn write_size(anchor: &mut Element<'_>, size: &Size) {
    anchor
        .child("xdr:ext")
        .attribute("cx", size.width.get())
        .attribute("cy", size.height.get());
}

const fn extension_of(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => ".png",
        ImageFormat::Jpeg => ".jpeg",
        ImageFormat::Gif => ".gif",
        ImageFormat::WebP => ".webp",
        ImageFormat::Svg => ".svg",
    }
}

#[cfg(test)]
mod tests;
