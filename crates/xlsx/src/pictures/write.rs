use sheetwrite_document::{ContentId, ImageFormat, Images, Loss, Picture, ProblemCode};

use super::{SVG_EXTENSION, SVG_NAMESPACE};
use crate::drawings::frame::{Frame, FrameContent, FramePart, Given, Naming, NewFrame, Place};
use crate::xml::writer::Element;

const NO_PNG: Loss<'static> = (
    ProblemCode::DrawingNotSaved,
    "Excel shows an SVG or WebP picture only with a PNG beside it. One without it wasn't saved.",
);

/// A picture with what Excel shows of its image.
pub(crate) struct PictureFrame<'a> {
    picture: &'a Picture,
    shown: (ContentId, ImageFormat),
    svg: Option<ContentId>,
}

impl<'a> PictureFrame<'a> {
    pub(crate) fn new(picture: &'a Picture, images: &Images) -> Result<Self, Loss<'static>> {
        let id = picture.image_id;
        let image = images.get(id).ok_or(NO_PNG)?;
        let png = || Ok((image.png_for_excel.ok_or(NO_PNG)?, ImageFormat::Png));
        let shown = match image.format {
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif => (id, image.format),
            ImageFormat::WebP | ImageFormat::Svg => png()?,
        };

        Ok(Self {
            picture,
            shown,
            svg: (image.format == ImageFormat::Svg).then_some(id),
        })
    }
}

impl Frame for PictureFrame<'_> {
    fn place(&self) -> Place {
        let picture = self.picture;
        Place {
            id: picture.id.clone(),
            anchor: picture.anchor.clone(),
            layer: picture.layer,
            is_unlocked: picture.is_unlocked,
            is_left_out_of_print: picture.is_left_out_of_print,
        }
    }

    fn content(&self) -> FrameContent<'_> {
        match self.picture.unchanged_frame() {
            Some(original) => FrameContent::Sealed(&original.piece),
            None => FrameContent::New(self),
        }
    }
}

impl NewFrame for PictureFrame<'_> {
    fn parts(&self) -> Vec<FramePart<'_>> {
        let (shown, format) = self.shown;
        let svg = self.svg.map(|id| FramePart::Image(id, ImageFormat::Svg));
        [FramePart::Image(shown, format)]
            .into_iter()
            .chain(svg)
            .collect()
    }

    fn write(&self, inside: &mut Element<'_>, given: &Given) {
        let mut frame = inside.child("xdr:pic").content();
        self.write_properties(&mut frame, given);

        let mut fill = frame.child("xdr:blipFill").content();
        self.write_image(&mut fill, given);
        fill.fixed("<a:stretch><a:fillRect/></a:stretch>");
        fill.end();

        frame
            .child("xdr:spPr")
            .content()
            .fixed("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>");
    }
}

impl PictureFrame<'_> {
    fn write_properties(&self, frame: &mut Element<'_>, given: &Given) {
        let picture = self.picture;
        let mut properties = frame.child("xdr:nvPicPr").content();
        given.write_naming(
            &mut properties,
            Naming {
                name: picture.name.as_ref(),
                usual_name: "Picture",
                alt_text: picture.alt_text.as_ref(),
                is_decorative: picture.is_decorative,
            },
        );
        let locks = properties.child("xdr:cNvPicPr");
        if !picture.is_aspect_ratio_free {
            locks
                .content()
                .child("a:picLocks")
                .attribute("noChangeAspect", true);
        }
    }

    fn write_image(&self, fill: &mut Element<'_>, given: &Given) {
        let shown = fill.child("a:blip").attribute("r:embed", given.link(0));
        if self.svg.is_some() {
            let mut blip = shown.content();
            let mut extensions = blip.child("a:extLst").content();
            let extension = extensions.child("a:ext").attribute("uri", SVG_EXTENSION);
            extension
                .content()
                .child("asvg:svgBlip")
                .attribute("xmlns:asvg", SVG_NAMESPACE)
                .attribute("r:embed", given.link(1));
        }
    }
}
