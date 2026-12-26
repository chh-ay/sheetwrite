//! The size that an image file states about itself. A few bytes can ask for
//! gigabytes of pixels, so a size that someone passes along isn't enough.

use super::ImageFormat;

/// Width and height in pixels; `None` when the bytes don't start as this format
/// does. An SVG has no size of its own.
pub(super) fn stated_size(format: ImageFormat, bytes: &[u8]) -> Option<[u32; 2]> {
    match format {
        ImageFormat::Png => png_size(bytes),
        ImageFormat::Gif => gif_size(bytes),
        ImageFormat::Jpeg => jpeg_size(bytes),
        ImageFormat::WebP => webp_size(bytes),
        ImageFormat::Svg => None,
    }
}

/// Two numbers of `N` bytes each.
fn pair<const N: usize>(bytes: &[u8]) -> Option<[[u8; N]; 2]> {
    let (first, rest) = bytes.split_first_chunk()?;
    Some([*first, *rest.first_chunk()?])
}

fn png_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let header = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR")?;
    Some(pair(header)?.map(u32::from_be_bytes))
}

fn gif_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let header = bytes
        .strip_prefix(b"GIF87a")
        .or_else(|| bytes.strip_prefix(b"GIF89a"))?;
    let [screen_width, screen_height] = little_endian_pair(header)?;

    let packed = *header.get(4)?;
    let has_colors = packed & 0x80 != 0;
    let colors_length = if has_colors { 6 << (packed & 7) } else { 0 };
    let mut rest = header.get(7 + colors_length..)?;

    loop {
        match rest {
            // Browsers make room up to the far corner of the first frame, and
            // cut off later ones.
            [0x2c, frame @ ..] => {
                let [left, top] = little_endian_pair(frame)?;
                let [width, height] = little_endian_pair(frame.get(4..)?)?;
                return Some([
                    screen_width.max(left + width),
                    screen_height.max(top + height),
                ]);
            }
            [0x21, _kind, parts @ ..] => rest = after_gif_parts(parts)?,
            _ => return None,
        }
    }
}

fn little_endian_pair(bytes: &[u8]) -> Option<[u32; 2]> {
    Some(pair(bytes)?.map(|side| u16::from_le_bytes(side).into()))
}

/// Each part starts with its length, and an empty one ends them.
fn after_gif_parts(mut parts: &[u8]) -> Option<&[u8]> {
    loop {
        let (&length, rest) = parts.split_first()?;
        parts = rest.get(usize::from(length)..)?;

        if length == 0 {
            return Some(parts);
        }
    }
}

/// Goes from segment to segment up to the one that starts a frame.
fn jpeg_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let mut rest = bytes.strip_prefix(b"\xff\xd8")?;

    loop {
        let [marker, after_marker @ ..] = rest.strip_prefix(b"\xff")? else {
            return None;
        };

        match marker {
            // Any number of these can stand before a marker.
            0xff => rest = rest.get(1..)?,
            // The pixels start, or the image ends, without a frame.
            0xd9 | 0xda => return None,
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                // After the length and the bits of a sample.
                let [height, width] = pair(after_marker.get(3..)?)?.map(u16::from_be_bytes);
                return Some([width.into(), height.into()]);
            }
            _ => {
                let length = u16::from_be_bytes(*after_marker.first_chunk()?);
                rest = after_marker.get(usize::from(length)..)?;
            }
        }
    }
}

fn webp_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let after_length = bytes.strip_prefix(b"RIFF")?.get(4..)?;
    let chunk = after_length.strip_prefix(b"WEBP")?;
    let (name, after_name) = chunk.split_first_chunk::<4>()?;
    let content = after_name.get(4..)?;

    match name {
        b"VP8 " => {
            let frame = content.get(3..)?.strip_prefix(b"\x9d\x01\x2a")?;
            // The upper two bits say how to scale it.
            Some(pair(frame)?.map(|side| u32::from(u16::from_le_bytes(side) & 0x3fff)))
        }
        b"VP8L" => {
            let packed = u32::from_le_bytes(*content.strip_prefix(b"\x2f")?.first_chunk()?);
            Some([packed, packed >> 14].map(|side| (side & 0x3fff) + 1))
        }
        b"VP8X" => {
            let sides = pair(content.get(4..)?)?;
            Some(sides.map(|[low, middle, high]| u32::from_le_bytes([low, middle, high, 0]) + 1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
