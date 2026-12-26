//! The one drawing of a sheet, which charts, pictures and slicers share. No subject sees another
//! one: each gives a [`Frame`](frame::Frame), and the drawing does the rest. Which subjects there
//! are stands in `drawn_objects.rs`.

pub(crate) mod frame;
mod named_sheets;
mod raw_anchor;
mod raw_frame;
pub(crate) mod read;
mod write;

use sheetwrite_document::{ImageFormat, KeptFrame};

use self::frame::{Frame, FrameContent, Place};
pub(crate) use self::named_sheets::SheetNames;
pub use self::read::DrawingTarget;
pub use self::read::LinePlaces;
pub(crate) use self::write::NewDrawing;
use crate::file_words::file_words;

pub(crate) const DRAWING_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
pub(crate) const DRAWINGML_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/main";

/// How the kind of the link to a diagram's data ends. That part names links of the drawing by their
/// ids.
const DIAGRAM_DATA: &str = "/diagramData";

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
