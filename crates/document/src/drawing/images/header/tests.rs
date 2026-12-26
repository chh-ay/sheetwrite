use super::stated_size;
use crate::drawing::images::ImageFormat;

struct File {
    name: &'static str,
    format: ImageFormat,
    /// Its first bytes, in hexadecimal.
    start: &'static str,
}

/// Files that Pillow wrote, each 300 by 7 pixels.
const FILES: [File; 7] = [
    File {
        name: "png",
        format: ImageFormat::Png,
        start: "89504e470d0a1a0a0000000d494844520000012c00000007",
    },
    File {
        name: "gif",
        format: ImageFormat::Gif,
        start: "4749463839612c01070080000000000000000021fe026869002c000000002c010700",
    },
    File {
        name: "jpeg",
        format: ImageFormat::Jpeg,
        start: concat!(
            "ffd8ffe000104a46494600010100000100010000ffdb004300080606070605080707070909080a0c",
            "140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720222c231c1c2837292c30313434341f27",
            "393d38323c2e333432ffc0000b080007012c"
        ),
    },
    File {
        name: "progressive jpeg, turned by its Exif data",
        format: ImageFormat::Jpeg,
        start: concat!(
            "ffd8ffe000104a46494600010100000100010000ffe100224578696600004d4d002a000000080001",
            "01120003000000010006000000000000ffdb004300080606070605080707070909080a0c140d0c0b",
            "0b0c1912130f141d1a1f1e1d1a1c1c20242e2720222c231c1c2837292c30313434341f27393d3832",
            "3c2e333432ffc2000b080007012c"
        ),
    },
    File {
        name: "lossy webp",
        format: ImageFormat::WebP,
        start: "524946465c000000574542505650382050000000d003009d012a2c010700",
    },
    File {
        name: "lossless webp",
        format: ImageFormat::WebP,
        start: "5249464624000000574542505650384c170000002f2b810100",
    },
    File {
        name: "webp with Exif data",
        format: ImageFormat::WebP,
        start: "52494646a800000057454250565038580a000000180000002b0100060000",
    },
];

fn bytes_of(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn reads_the_size_that_a_file_states() {
    for File {
        name,
        format,
        start,
    } in FILES
    {
        assert_eq!(
            stated_size(format, &bytes_of(start)),
            Some([300, 7]),
            "{name}"
        );
    }
}

#[test]
fn a_gif_is_as_large_as_its_first_frame_needs() {
    let size_of = |rest: &str| {
        let bytes = bytes_of(&format!("474946383961{rest}"));
        stated_size(ImageFormat::Gif, &bytes)
    };

    // Of 10 by 10, with a frame of 1,000 by 1,000 at 5,000, 3,000.
    assert_eq!(
        size_of("0a000a000000002c8813b80be803e803"),
        Some([6_000, 4_000])
    );

    // The largest frame there can be, in the farthest corner.
    assert_eq!(
        size_of("0a000a000000002cffffffffffffffff"),
        Some([131_070, 131_070])
    );

    // The file ends without a frame.
    assert_eq!(size_of("0a000a000000003b"), None);
}

#[test]
fn a_file_that_ends_early_or_has_another_format_states_none() {
    for File {
        name,
        format,
        start,
    } in FILES
    {
        let bytes = bytes_of(start);
        for length in 0..bytes.len() {
            let cut = &bytes[..length];
            assert_eq!(stated_size(format, cut), None, "{name}, {length} bytes");
        }

        for other in FILES.map(|file| file.format) {
            let is_same = other == format;
            assert_eq!(
                stated_size(other, &bytes).is_some(),
                is_same,
                "{name} as {other:?}"
            );
        }
    }

    // Segments without a length to go on, and an image without a frame.
    for hex in [
        "ffd8ffe00000ffe00000",
        "ffd8ffffffff",
        "ffd8ffda0002",
        "ffd8ffd9",
    ] {
        assert_eq!(
            stated_size(ImageFormat::Jpeg, &bytes_of(hex)),
            None,
            "{hex}"
        );
    }
}
