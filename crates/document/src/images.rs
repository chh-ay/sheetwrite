//! What a workbook knows of its images. Their bytes lie in [`Contents`].

mod header;

use header::stated_size;

use crate::contents::{ContentId, ContentRefusal, Contents, SharedBytes};
use crate::record::choice;

choice! {
    ImageFormat {
        Png = "image/png",
        Jpeg = "image/jpeg",
        Gif = "image/gif",
        WebP = "image/webp",
        Svg = "image/svg+xml",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub format: ImageFormat,
    pub width_in_pixels: u32,
    pub height_in_pixels: u32,
    /// A PNG of an SVG or a WebP, which Excel doesn't show.
    pub png_for_excel: Option<ContentId>,
    byte_count: usize,
}

/// An image with its bytes, before the workbook has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewImage {
    pub format: ImageFormat,
    pub width_in_pixels: u32,
    pub height_in_pixels: u32,
    pub bytes: SharedBytes,
    pub png_for_excel: Option<SharedBytes>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageRefusal {
    /// The bytes were damaged on the way, or belong to another image.
    WrongId,
    /// The bytes don't start as this format does.
    WrongFormat,
    /// Too many bytes or pixels, or none.
    WrongSize,
    TooManyImages,
    TooManyBytes,
}

impl From<ContentRefusal> for ImageRefusal {
    fn from(refusal: ContentRefusal) -> Self {
        match refusal {
            ContentRefusal::WrongId => Self::WrongId,
            ContentRefusal::TooManyBytes => Self::TooManyBytes,
        }
    }
}

impl Image {
    pub const BYTES_MAX: usize = 5 * 1024 * 1024;
    pub const SIDE_MAX: u32 = 16_384;
    pub const PIXELS_MAX: u64 = 64 * 1024 * 1024;
}

impl NewImage {
    /// With the format and the size that the bytes themselves state. `None` for an SVG, which
    /// states none, and for any other format.
    #[must_use]
    pub fn read(bytes: SharedBytes) -> Option<Self> {
        let formats = [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::WebP,
        ];
        let mut stated = formats.into_iter();
        let (format, [width_in_pixels, height_in_pixels]) =
            stated.find_map(|format| Some((format, stated_size(format, &bytes)?)))?;

        Some(Self {
            format,
            width_in_pixels,
            height_in_pixels,
            bytes,
            png_for_excel: None,
        })
    }

    fn byte_count(&self) -> usize {
        self.bytes.len() + self.png_for_excel.as_ref().map_or(0, |png| png.len())
    }

    /// The size that was passed along can differ from the one in the file: a
    /// photo taken upright is stored lying down.
    fn check(&self) -> Result<(), ImageRefusal> {
        let shown = [self.width_in_pixels, self.height_in_pixels];
        let stated = if self.format == ImageFormat::Svg {
            is_svg(&self.bytes).then_some(shown)
        } else {
            stated_size(self.format, &self.bytes)
        };

        let takes_png = matches!(self.format, ImageFormat::Svg | ImageFormat::WebP);
        let png = self.png_for_excel.as_deref().unwrap_or_default();
        let png_size = if self.png_for_excel.is_none() {
            Some(shown)
        } else if takes_png {
            stated_size(ImageFormat::Png, png)
        } else {
            None
        };

        let sizes = [Some(shown), stated, png_size];
        if sizes.contains(&None) {
            return Err(ImageRefusal::WrongFormat);
        }

        let can_be_drawn = sizes.into_iter().flatten().all(can_be_drawn);
        if can_be_drawn && self.bytes.len().max(png.len()) <= Image::BYTES_MAX {
            Ok(())
        } else {
            Err(ImageRefusal::WrongSize)
        }
    }
}

fn can_be_drawn(sides: [u32; 2]) -> bool {
    let pixel_count: u64 = sides.map(u64::from).iter().product();

    (1..=Image::PIXELS_MAX).contains(&pixel_count)
        && sides.iter().all(|&side| side <= Image::SIDE_MAX)
}

/// An SVG can start with a byte order mark, a comment or white space.
fn is_svg(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|text| text.contains("<svg"))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Images {
    /// In the order of their ids, which are those of their bytes.
    images: Vec<(ContentId, Image)>,
    byte_count: usize,
}

impl Images {
    pub const COUNT_MAX: usize = 1_000;
    pub const BYTES_MAX: usize = 64 * 1024 * 1024;

    #[must_use]
    pub fn get(&self, id: ContentId) -> Option<&Image> {
        let place = self.place_of(id).ok()?;
        self.images.get(place).map(|(_, image)| image)
    }

    /// Where the image is, or where it would go.
    fn place_of(&self, id: ContentId) -> Result<usize, usize> {
        self.images.binary_search_by_key(&id, |(held, _)| *held)
    }

    pub fn iter(&self) -> impl Iterator<Item = (ContentId, &Image)> {
        self.images.iter().map(|(id, image)| (*id, image))
    }

    /// An image that is there already stays as it is.
    pub fn add(
        &mut self,
        contents: &mut Contents,
        id: ContentId,
        image: NewImage,
    ) -> Result<(), ImageRefusal> {
        let Err(place) = self.place_of(id) else {
            return Ok(());
        };

        image.check()?;
        if self.images.len() == Self::COUNT_MAX {
            return Err(ImageRefusal::TooManyImages);
        }

        let byte_count = image.byte_count();
        if self.byte_count + byte_count > Self::BYTES_MAX {
            return Err(ImageRefusal::TooManyBytes);
        }

        contents.add_as(id, image.bytes)?;
        let png_for_excel = image
            .png_for_excel
            .map(|png| contents.add(png))
            .transpose()?;

        self.byte_count += byte_count;
        let held = Image {
            format: image.format,
            width_in_pixels: image.width_in_pixels,
            height_in_pixels: image.height_in_pixels,
            png_for_excel,
            byte_count,
        };
        self.images.insert(place, (id, held));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
