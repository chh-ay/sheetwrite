//! The bytes of a workbook's images. They never change and are in no undo, so
//! that neither an undo nor a list of objects carries them.

mod header;

use std::rc::Rc;

use header::stated_size;

use crate::drawing::sha256::sha256;
use crate::record::{choice, write_string, Input, Record};

/// The SHA-256 of the bytes, written as `sha256-` and 64 hex digits. Equal
/// images are held once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImageId([u8; 32]);

impl ImageId {
    const PREFIX: &str = "sha256-";

    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha256(bytes))
    }

    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let digits = text.strip_prefix(Self::PREFIX)?.as_bytes();
        let mut digest = [0; 32];
        if digits.len() != digest.len() * 2 {
            return None;
        }

        for (byte, [high, low]) in digest.iter_mut().zip(digits.as_chunks().0) {
            *byte = hex_value(*high)? << 4 | hex_value(*low)?;
        }

        Some(Self(digest))
    }

    #[must_use]
    pub fn to_text(self) -> String {
        let mut text = String::from(Self::PREFIX);
        for byte in self.0 {
            let digits = [byte >> 4, byte & 0xf];
            text.extend(digits.map(|digit| char::from_digit(digit.into(), 16).unwrap_or_default()));
        }

        text
    }
}

const fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

impl Record for ImageId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::from_text(&text), || Self([0; 32]))
    }

    fn write(&self, out: &mut String) {
        write_string(out, &self.to_text());
    }
}

choice! {
    ImageFormat {
        Png = "image/png",
        Jpeg = "image/jpeg",
        Gif = "image/gif",
        WebP = "image/webp",
        Svg = "image/svg+xml",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub format: ImageFormat,
    pub width_in_pixels: u32,
    pub height_in_pixels: u32,
    pub bytes: Rc<[u8]>,
    /// A PNG of an SVG or a WebP, which Excel doesn't show.
    pub png_for_excel: Option<Rc<[u8]>>,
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

impl Image {
    pub const BYTES_MAX: usize = 5 * 1024 * 1024;
    pub const SIDE_MAX: u32 = 16_384;
    pub const PIXELS_MAX: u64 = 64 * 1024 * 1024;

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
        if can_be_drawn && self.bytes.len().max(png.len()) <= Self::BYTES_MAX {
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
    /// In the order of their ids.
    images: Vec<(ImageId, Image)>,
    byte_count: usize,
}

impl Images {
    pub const COUNT_MAX: usize = 1_000;
    pub const BYTES_MAX: usize = 64 * 1024 * 1024;

    #[must_use]
    pub fn get(&self, id: ImageId) -> Option<&Image> {
        let place = self.place_of(id).ok()?;
        self.images.get(place).map(|(_, image)| image)
    }

    /// Where the image is, or where it would go.
    fn place_of(&self, id: ImageId) -> Result<usize, usize> {
        self.images.binary_search_by_key(&id, |(held, _)| *held)
    }

    pub fn iter(&self) -> impl Iterator<Item = (ImageId, &Image)> {
        self.images.iter().map(|(id, image)| (*id, image))
    }

    /// An image that is there already stays as it is.
    pub fn add(&mut self, id: ImageId, image: Image) -> Result<(), ImageRefusal> {
        let Err(place) = self.place_of(id) else {
            return Ok(());
        };

        image.check()?;
        if self.images.len() == Self::COUNT_MAX {
            return Err(ImageRefusal::TooManyImages);
        }

        let byte_count = self.byte_count + image.byte_count();
        if byte_count > Self::BYTES_MAX {
            return Err(ImageRefusal::TooManyBytes);
        }

        if ImageId::of(&image.bytes) != id {
            return Err(ImageRefusal::WrongId);
        }

        self.byte_count = byte_count;
        self.images.insert(place, (id, image));
        Ok(())
    }

    /// An undo can still name an image that no picture shows.
    pub fn keep_only(&mut self, is_named: impl Fn(ImageId) -> bool) {
        self.images.retain(|(id, _)| is_named(*id));
        self.byte_count = self
            .images
            .iter()
            .map(|(_, image)| image.byte_count())
            .sum();
    }
}

#[cfg(test)]
mod tests;
