//! The one drawing of a sheet, which charts, pictures and slicers share. No subject sees another
//! one: each gives a [`Frame`](frame::Frame), and the drawing does the rest.

pub(crate) mod frame;
mod named_sheets;
mod raw_anchor;
mod raw_frame;
pub(crate) mod read;
mod write;

use sheetwrite_document::{FileProblems, ImageFormat, Images, KeptFrame, Picture};

use self::frame::{Frame, FrameContent, Place};
pub(crate) use self::named_sheets::SheetNames;
pub use self::read::DrawingTarget;
pub use self::read::LinePlaces;
pub(crate) use self::write::NewDrawing;
use crate::file_words::file_words;
use crate::pictures::PictureFrame;

pub(crate) const DRAWING_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
pub(crate) const DRAWINGML_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/main";

/// How the kind of the link to a diagram's data ends. That part names links of the drawing by their
/// ids.
const DIAGRAM_DATA: &str = "/diagramData";

/// What floats over the cells of a sheet, in any order.
#[derive(Debug, Clone, Default)]
pub struct DrawnObjects {
    pub pictures: Vec<Picture>,
    /// What only another program can show.
    pub kept_frames: Vec<KeptFrame>,
}

impl DrawnObjects {
    pub(crate) fn to_drawing(
        &self,
        images: &Images,
        problems: &mut FileProblems,
    ) -> NewDrawing<'_> {
        // Without `..`, so that no kind of object is forgotten here.
        let Self {
            pictures,
            kept_frames,
        } = self;

        let mut drawing = NewDrawing::default();
        for picture in pictures {
            match PictureFrame::new(picture, images) {
                Ok(frame) => drawing.add(frame),
                Err(loss) => problems.report(loss, picture.anchor.first_cell()),
            }
        }
        for kept in kept_frames {
            drawing.add(kept);
        }

        drawing
    }
}

impl Frame for &KeptFrame {
    fn place(&self) -> Place {
        Place {
            id: self.id.clone(),
            anchor: self.anchor.clone(),
            layer: self.layer,
            is_unlocked: self.is_unlocked,
            is_left_out_of_print: self.is_left_out_of_print,
        }
    }

    fn content(&self) -> FrameContent<'_> {
        FrameContent::Sealed(&self.frame.piece)
    }
}

file_words! {
    // The content type of its part.
    ImageFormat {
        Png = "image/png",
        Jpeg = "image/jpeg",
        Gif = "image/gif",
        WebP = "image/webp",
        Svg = "image/svg+xml",
    }
}
