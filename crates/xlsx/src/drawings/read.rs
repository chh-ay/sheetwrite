use std::fmt;
use std::io::{Read, Seek};
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::Axis;
use sheetwrite_document::{
    AltText, Contents, FileProblems, Images, KeptFrame, Layer, Loss, NewIds, OnDemandObject,
    ProblemCode, SealedFrame, SealedPiece, SharedBytes, SheetId, ShortText,
};

use super::frame::Place;
use super::named_sheets::{FoundSheets, SheetNames};
use super::raw_frame::{raw_frames, RawFrame};
use super::DIAGRAM_DATA;
use crate::error::{Error, PackageFault, Result};
use crate::package::relationships::{Relationship, Target};
use crate::package::sealed::{NotSealed, Sealer};
use crate::package::PackageReader;
use crate::xml::kept_element::KeptElement;
use crate::xml::reader::{Token, XmlReader};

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
    element: &'f [u8],
    drawing: &'f DrawingPart<'f>,
}

impl<'f> FoundFrame<'f> {
    pub(crate) fn xml(&self) -> XmlReader<&'f [u8]> {
        XmlReader::new(self.element, self.drawing.name)
    }

    pub(crate) fn target_part(&self, link: &str) -> Option<&'f str> {
        match &self.drawing.links.get(link)?.target {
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
    fn bytes(&mut self, name: &str) -> Option<SharedBytes>;
}

impl<F: Read + Seek> PartSource for PackageReader<F> {
    fn bytes(&mut self, name: &str) -> Option<SharedBytes> {
        self.shared_bytes(name).ok()
    }
}

/// The drawing then keeps the frame with all its parts, so nobody can lose one.
#[derive(Debug)]
pub(crate) struct NotRead(pub(crate) Option<Loss<'static>>);

pub(crate) type FrameResult = Result<OnDemandObject, NotRead>;
pub(crate) type ReadFrame = fn(&FoundFrame<'_>, &mut FrameSources<'_>) -> FrameResult;
/// Who reads this kind of frame, if anybody does.
pub(crate) type ReaderOfFrame = fn(&str) -> Option<ReadFrame>;

/// What all frames of a drawing share.
pub(crate) struct DrawingPart<'p> {
    name: &'p str,
    xml: String,
    /// By their ids.
    links: FxHashMap<String, Relationship>,
    sheets: SheetNames<'p>,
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

impl<'p> DrawingPart<'p> {
    pub(crate) fn open<F: Read + Seek>(
        package: &mut PackageReader<F>,
        name: &'p str,
        sheets: SheetNames<'p>,
    ) -> Result<Self> {
        let links = package.relationships(name)?.into_iter();
        Ok(Self {
            name,
            xml: package.text(name)?,
            links: links.map(|link| (link.id.clone(), link)).collect(),
            sheets,
        })
    }

    /// From the lowest to the highest.
    pub(crate) fn objects<F: Read + Seek>(
        &self,
        package: &mut PackageReader<F>,
        reader_of: ReaderOfFrame,
        target: &mut DrawingTarget<'_>,
        problems: &mut FileProblems,
    ) -> Result<Vec<OnDemandObject>> {
        let mut sealer = Sealer::default();
        let mut objects = Vec::new();
        for (layer, raw) in (0..).zip(raw_frames(&self.xml, self.name)?) {
            let Some(anchor) = raw.anchor.settle(target.lines) else {
                problems.report(NO_PLACE, None);
                continue;
            };

            let cell = anchor.first_cell();
            let sealed = self.seal(&raw, package, &mut sealer, target.contents);
            let original = match sealed {
                Ok(frame) => Some(frame),
                Err(reason) => {
                    problems.report(reason.loss(), cell);
                    None
                }
            };

            let described = &raw.described;
            let found = FoundFrame {
                place: Place {
                    id: target.new_ids.next(),
                    anchor,
                    layer: Layer(layer),
                    is_unlocked: raw.is_unlocked,
                    is_left_out_of_print: raw.is_left_out_of_print,
                },
                name: described.name.as_deref().and_then(ShortText::new),
                alt_text: described.alt_text.as_deref().and_then(AltText::new),
                element: &raw.xml.as_bytes()[described.element.clone()],
                drawing: self,
            };
            let mut sources = FrameSources {
                parts: &mut *package,
                images: &mut *target.images,
                contents: &mut *target.contents,
                original: original.clone(),
            };

            let reader = reader_of(&described.kind).ok_or(NotRead(None));
            let read = reader.and_then(|read_frame| read_frame(&found, &mut sources));
            if let Err(NotRead(Some(loss))) = read {
                problems.report(loss, cell);
            }

            let kept = || original.map(|frame| kept_frame(found.place, frame));
            objects.extend(read.ok().or_else(kept));
        }

        Ok(objects)
    }

    /// Each link once, also when the frame names it twice.
    fn links_named<'i>(&self, ids: impl Iterator<Item = &'i str>) -> Vec<Relationship> {
        let mut seen = FxHashSet::default();
        ids.filter(|id| seen.insert(*id))
            .filter_map(|id| self.links.get(id))
            .cloned()
            .collect()
    }

    fn seal<F: Read + Seek>(
        &self,
        raw: &RawFrame,
        package: &mut PackageReader<F>,
        sealer: &mut Sealer,
        contents: &mut Contents,
    ) -> Result<SealedFrame, NotSealed> {
        let element = KeptElement::check(raw.xml.as_bytes(), self.name)?;
        let of_frame = self.links_named(element.links());
        let in_data = links_in_diagram_data(package, &of_frame)?;
        let all = element.links().chain(in_data.iter().map(String::as_str));
        let own_links = self.links_named(all);

        let below = sealer.seal(package, &own_links, contents)?;
        let content = contents.add(Rc::from(raw.xml.as_bytes()))?;
        let piece = SealedPiece {
            content,
            links: below.links,
            parts: below.parts,
        };

        let mut found = FoundSheets::default();
        found.add_xml(raw.xml.as_bytes(), self.name, self.sheets)?;
        found.add_places(piece.links.as_slice(), self.sheets);
        for part in piece.parts.as_slice() {
            found.add_places(part.links.as_slice(), self.sheets);
            if part.content_type.as_str().ends_with("+xml") {
                let bytes = contents.get(part.content);
                let known = bytes.ok_or_else(|| Error::from(PackageFault::MissingPart))?;
                found.add_xml(known, part.name.as_str(), self.sheets)?;
            }
        }

        Ok(found.into_frame(piece))
    }
}

/// The link to the picture that Excel drew of a diagram, which the frame itself doesn't name.
fn links_in_diagram_data<F: Read + Seek>(
    package: &mut PackageReader<F>,
    of_frame: &[Relationship],
) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for link in of_frame {
        let Target::Part(data) = &link.target else {
            continue;
        };
        if !link.kind.ends_with(DIAGRAM_DATA) {
            continue;
        }

        let mut xml = package.xml(data)?;
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"dataModelExt" => {
                    let id = tag.attribute(b"relId");
                    found.extend(id.map(|written| written.decode().into_owned()));
                }
                Token::Start(_) | Token::Text(_) | Token::End => {}
                Token::Finish => break,
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
