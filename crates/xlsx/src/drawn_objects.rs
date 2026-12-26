//! Which subject reads each kind of frame in a drawing, and which one writes it. A new kind needs a
//! line in [`FRAMES`] and a field of [`DrawnObjects`]; the drawing itself knows no subject.

use sheetwrite_document::{FileProblems, Images, KeptFrame, Picture};

use crate::drawings::read::ReadFrame;
use crate::drawings::NewDrawing;
use crate::pictures::{self, PictureFrame};

/// By the namespace of a graphic, such as a chart's, or by the element of anything else.
const FRAMES: [(&str, ReadFrame); 1] = [("pic", pictures::read_frame)];

pub(crate) fn reader_of_frame(kind: &str) -> Option<ReadFrame> {
    let mut frames = FRAMES.iter();
    frames
        .find(|(known, _)| *known == kind)
        .map(|(_, read_frame)| *read_frame)
}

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
