//! Pictures in the drawing of a sheet, and their images.

mod read;
mod write;

pub(crate) use self::read::read_frame;
pub(crate) use self::write::PictureFrame;

/// The extension that names an SVG beside the PNG that every reader shows.
const SVG_EXTENSION: &str = "{96DAC541-7B7A-43D3-8B79-37D633B846F1}";
const SVG_NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
