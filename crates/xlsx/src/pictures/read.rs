use sheetwrite_document::{
    ContentId, ImageFormat, Loss, NewImage, OnDemandObject, Picture, ProblemCode,
};

use crate::drawings::read::{FoundFrame, FrameSources, NotRead};
use crate::error::Result;
use crate::number::{parse_flag, parse_number};
use crate::xml::reader::Token;
use crate::xml::tag::StartTag;

const IMAGE: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A picture is damaged, too large or in a format that isn't shown here. It stays in the file.",
);

/// What the XML says beside the name.
#[derive(Default)]
struct PictureXml {
    /// The links to the image that every program shows, and to an SVG beside it.
    shown: Option<String>,
    svg: Option<String>,
    is_decorative: bool,
    keeps_aspect_ratio: bool,
    /// Cropped, turned, mirrored, or only linked: nothing here draws that.
    is_special: bool,
}

/// A picture that can't be shown as Excel does stays a kept frame.
pub(crate) fn read_frame(
    frame: &FoundFrame<'_>,
    sources: &mut FrameSources<'_>,
) -> Result<OnDemandObject, NotRead> {
    let xml = PictureXml::read(frame).map_err(|_damaged| NotRead(Some(IMAGE)))?;
    if xml.is_special {
        return Err(NotRead(None));
    }

    let image = read_image(&xml, frame, sources).ok_or(NotRead(Some(IMAGE)))?;
    let image_id = ContentId::of(&image.bytes);
    let added = sources.images.add(sources.contents, image_id, image);
    added.map_err(|_refusal| NotRead(Some(IMAGE)))?;

    let place = frame.place.clone();
    let picture = Picture {
        id: place.id,
        image_id,
        anchor: place.anchor,
        layer: place.layer,
        name: frame.name.clone(),
        alt_text: frame.alt_text.clone(),
        is_decorative: xml.is_decorative,
        is_aspect_ratio_free: !xml.keeps_aspect_ratio,
        is_unlocked: place.is_unlocked,
        is_left_out_of_print: place.is_left_out_of_print,
        original: None,
    };
    let whole = match sources.original.take() {
        Some(original) => picture.with_original(original),
        None => picture,
    };
    Ok(OnDemandObject::Picture(Box::new(whole)))
}

fn read_image(
    xml: &PictureXml,
    frame: &FoundFrame<'_>,
    sources: &mut FrameSources<'_>,
) -> Option<NewImage> {
    let mut bytes_of = |link: &str| sources.parts.bytes(frame.target_part(link)?).ok();
    let shown = NewImage::read(bytes_of(xml.shown.as_deref()?)?)?;
    // Excel shows no WebP, so another program made this for itself.
    if shown.format == ImageFormat::WebP {
        return None;
    }

    match xml.svg.as_deref().and_then(bytes_of) {
        Some(svg) if shown.format == ImageFormat::Png => Some(NewImage {
            format: ImageFormat::Svg,
            bytes: svg,
            png_for_excel: Some(shown.bytes),
            ..shown
        }),
        Some(_) | None => Some(shown),
    }
}

impl PictureXml {
    fn read(frame: &FoundFrame<'_>) -> Result<Self> {
        let mut found = Self::default();
        let mut reader = frame.xml();
        loop {
            match reader.next_token()? {
                Token::Start(tag) => found.add(tag),
                Token::Finish => return Ok(found),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    fn add(&mut self, tag: StartTag<'_>) {
        let is_on = |name: &[u8]| {
            let flag = tag.attribute(name);
            flag.is_some_and(|written| parse_flag(written.bytes()))
        };
        let is_moved = |name: &&[u8]| {
            let number = tag.attribute(name).and_then(|at| parse_number(at.bytes()));
            number.is_some_and(|by| by != 0.0)
        };

        match tag.local_name() {
            b"blip" => {
                self.shown = link_named(tag, b":embed");
                self.is_special |= link_named(tag, b":link").is_some();
            }
            b"svgBlip" => self.svg = link_named(tag, b":embed"),
            b"srcRect" => {
                let sides: [&[u8]; 4] = [b"l", b"t", b"r", b"b"];
                self.is_special |= sides.iter().any(is_moved);
            }
            b"xfrm" => {
                self.is_special |= is_moved(&&b"rot"[..]) || is_on(b"flipH") || is_on(b"flipV")
            }
            b"picLocks" => self.keeps_aspect_ratio = is_on(b"noChangeAspect"),
            b"decorative" => self.is_decorative = is_on(b"val"),
            _ => {}
        }
    }
}

/// The prefix is the file's choice.
fn link_named(tag: StartTag<'_>, ending: &[u8]) -> Option<String> {
    let mut attributes = tag.attributes();
    let link = attributes.find(|attribute| attribute.name.ends_with(ending))?;
    Some(link.value.decode().into_owned())
}
