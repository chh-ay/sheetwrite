//! What a subject gives for each of its objects in a drawing. The drawing owns the rest: the place,
//! the order, the numbers and the relationships.

use std::borrow::Cow;

use sheetwrite_document::{
    AltText, Anchor, ContentId, ImageFormat, Layer, ObjectId, SealedPiece, ShortText,
};

use crate::xml::tag::StartTag;
use crate::xml::writer::Element;

/// The extension that marks an object as decorative for screen readers.
const DECORATIVE_EXTENSION: &str = "{C183D7F6-B498-43B3-948B-1728B52AA6E4}";
const DECORATIVE_NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2017/decorative";

/// What the drawing reads and writes around a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) id: ObjectId,
    pub(crate) anchor: Anchor,
    pub(crate) layer: Layer,
    pub(crate) is_unlocked: bool,
    pub(crate) is_left_out_of_print: bool,
}

pub(crate) trait Frame {
    fn place(&self) -> Place;
    fn content(&self) -> FrameContent<'_>;
}

pub(crate) enum FrameContent<'a> {
    /// As the file had it.
    Sealed(&'a SealedPiece),
    New {
        frame: &'a dyn NewFrame,
        /// What the file had, if the object came from one and says something else by now.
        original: Option<&'a SealedPiece>,
    },
}

pub(crate) trait NewFrame {
    /// What the frame's XML names, in the order of [`Given::link`].
    fn parts(&self) -> Vec<FramePart<'_>>;

    /// Writes one element, the frame's own, or `mc:AlternateContent` around it. The prefixes
    /// `xdr`, `a` and `r` are known there.
    fn write(&self, inside: &mut Element<'_>, given: &Given);

    /// Whether the new frame says what this tag of the original does, or the tag says nothing.
    /// The user hears about any other one.
    fn says(&self, tag: StartTag<'_>) -> bool;
}

#[expect(dead_code, reason = "charts are the first with parts of their own")]
pub(crate) enum FramePart<'a> {
    New(NewFramePart<'a>),
    /// Once in the file, however many frames show it.
    Image(ContentId, ImageFormat),
    /// One part of an original with this name, and all below it.
    Of {
        relationship: &'static str,
        piece: &'a SealedPiece,
        name: &'a ShortText,
    },
}

pub(crate) struct NewFramePart<'a> {
    pub(crate) kind: &'static PartKind,
    /// Called when its turn comes, so that not all parts are in memory at once.
    pub(crate) write: WriteXml<'a>,
    pub(crate) below: Vec<PartBelow<'a>>,
}

pub(crate) type WriteXml<'a> = Box<dyn Fn(&mut String) + 'a>;

pub(crate) struct PartBelow<'a> {
    /// By which the XML of the part above names it.
    pub(crate) id: &'static str,
    pub(crate) part: FramePart<'a>,
}

#[derive(Debug)]
pub(crate) struct PartKind {
    /// Of the part's name, up to its number, such as `xl/charts/chart`.
    pub(crate) stem: &'static str,
    /// The whole URI.
    pub(crate) relationship: &'static str,
    pub(crate) content_type: &'static str,
}

/// What the drawing gives a new frame.
#[derive(Debug)]
pub(crate) struct Given {
    pub(super) number: u32,
    pub(super) links: Vec<String>,
}

/// How people and screen readers call an object.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Naming<'a> {
    pub(crate) name: Option<&'a ShortText>,
    /// For one without a name, such as `Picture`; its number follows.
    pub(crate) usual_name: &'static str,
    pub(crate) alt_text: Option<&'a AltText>,
    pub(crate) is_decorative: bool,
}

impl Given {
    /// The id for the part at this place in [`NewFrame::parts`].
    pub(crate) fn link(&self, place: usize) -> &str {
        &self.links[place]
    }

    /// `xdr:cNvPr`, which every kind of frame has.
    pub(crate) fn write_naming(&self, properties: &mut Element<'_>, naming: Naming<'_>) {
        let name = naming.name.map_or_else(
            || Cow::Owned(format!("{} {}", naming.usual_name, self.number)),
            |own| Cow::Borrowed(own.as_str()),
        );

        let tag = properties
            .child("xdr:cNvPr")
            .attribute("id", self.number)
            .attribute("name", &*name)
            .optional_attribute("descr", naming.alt_text.map(AltText::as_str));
        if naming.is_decorative {
            let mut content = tag.content();
            let mut extensions = content.child("a:extLst").content();
            let extension = extensions.child("a:ext");
            extension
                .attribute("uri", DECORATIVE_EXTENSION)
                .content()
                .child("adec:decorative")
                .attribute("xmlns:adec", DECORATIVE_NAMESPACE)
                .attribute("val", true);
        }
    }
}
