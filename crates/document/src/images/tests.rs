use std::rc::Rc;

use super::{Image, ImageFormat, ImageRefusal, Images, NewImage};
use crate::contents::{ContentId, Contents};
use crate::document::{Document, DocumentRefusal};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::record::from_json;

/// The header of a PNG of 2 by 3 pixels.
const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x03";

/// The same for 65,536 by 65,536 pixels.
const HUGE_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\x01\0\0\0\x01\0\0";

fn png(content: &[u8]) -> NewImage {
    NewImage {
        format: ImageFormat::Png,
        width_in_pixels: 2,
        height_in_pixels: 3,
        bytes: Rc::from([PNG_START, content].concat()),
        png_for_excel: None,
    }
}

fn add(images: &mut Images, image: NewImage) -> Result<ContentId, ImageRefusal> {
    let id = ContentId::of(&image.bytes);
    images.add(&mut Contents::default(), id, image).map(|()| id)
}

#[test]
fn an_id_is_read_as_it_is_written() {
    let id = ContentId::of(b"abc");
    let text = "sha256-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    assert_eq!(id.to_text(), text);
    assert_eq!(ContentId::from_text(text), Some(id));

    for wrong in ["", "sha256-", &text[..70], &text.to_uppercase(), &text[7..]] {
        assert_eq!(ContentId::from_text(wrong), None, "{wrong}");
    }
}

#[test]
fn holds_an_image_once_and_drops_it_only_when_asked() {
    let mut images = Images::default();
    let first = add(&mut images, png(b"first")).unwrap();
    let second = add(&mut images, png(b"second")).unwrap();
    assert_eq!(add(&mut images, png(b"first")), Ok(first));
    assert_eq!(images.iter().count(), 2);

    images.keep_only(|id| id == second);

    assert_eq!(images.get(first), None);
    assert!(images.get(second).is_some());
}

#[test]
fn refuses_damaged_images_and_leaves_the_others() {
    let svg = |png_for_excel: Option<&[u8]>| NewImage {
        format: ImageFormat::Svg,
        bytes: Rc::from(&b"<!-- a --> <svg/>"[..]),
        png_for_excel: png_for_excel.map(Rc::from),
        ..png(b"")
    };
    let cases = [
        (
            NewImage {
                format: ImageFormat::Jpeg,
                ..png(b"a")
            },
            ImageRefusal::WrongFormat,
        ),
        (
            NewImage {
                width_in_pixels: 0,
                ..png(b"a")
            },
            ImageRefusal::WrongSize,
        ),
        (
            NewImage {
                height_in_pixels: 16_385,
                ..png(b"a")
            },
            ImageRefusal::WrongSize,
        ),
        (png(&vec![0; Image::BYTES_MAX]), ImageRefusal::WrongSize),
        // The file is larger than it was said to be.
        (
            NewImage {
                bytes: Rc::from(HUGE_PNG),
                ..png(b"")
            },
            ImageRefusal::WrongSize,
        ),
        (svg(Some(HUGE_PNG)), ImageRefusal::WrongSize),
        // Only a format that Excel doesn't show has a PNG beside it.
        (
            NewImage {
                png_for_excel: Some(Rc::from(PNG_START)),
                ..png(b"a")
            },
            ImageRefusal::WrongFormat,
        ),
        (svg(Some(b"GIF89a")), ImageRefusal::WrongFormat),
    ];

    let mut images = Images::default();
    for (image, refusal) in cases {
        assert_eq!(add(&mut images, image), Err(refusal));
    }

    assert_eq!(
        images.add(&mut Contents::default(), ContentId::of(b"other"), png(b"a")),
        Err(ImageRefusal::WrongId)
    );
    assert_eq!(images.iter().count(), 0);
    assert!(add(&mut images, svg(Some(PNG_START))).is_ok());
}

fn put_picture(id: ContentId) -> ObjectChanges {
    let size = r#""size":{"widthInEmu":9525,"heightInEmu":9525}"#;
    let anchor = format!(r#"{{"fixed":{{"fromLeftInEmu":0,"fromTopInEmu":0,{size}}}}}"#);
    let picture = format!(
        r#"{{"id":"p1","imageId":"{}","anchor":{anchor},"layer":0}}"#,
        id.to_text()
    );

    from_json(&format!(
        r#"[{{"type":"picture","sheetId":"s1","put":{picture}}}]"#
    ))
    .unwrap()
}

#[test]
fn a_picture_needs_its_image_and_an_undo_finds_it_again() {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    let id = ContentId::of(&png(b"a").bytes);
    let refused = document.change_as_this_person(put_picture(id).into());
    assert!(
        matches!(
            refused,
            Err(DocumentRefusal::Object(ObjectRefusal::ImageNotFound(_)))
        ),
        "{refused:?}"
    );

    document.add_image(id, png(b"a")).unwrap();
    let remove = document
        .change_as_this_person(put_picture(id).into())
        .unwrap();
    let put_back = document.change_as_this_person(remove).unwrap();

    document.drop_unused_contents(|named| named == id);
    document.change_as_this_person(put_back).unwrap();

    // The picture alone keeps it now.
    document.drop_unused_contents(|_| false);
    assert!(document.images().get(id).is_some());
}

#[test]
fn an_image_and_its_png_stay_and_go_together() {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    let svg = NewImage {
        format: ImageFormat::Svg,
        bytes: Rc::from(&b"<svg/>"[..]),
        png_for_excel: Some(Rc::from(PNG_START)),
        ..png(b"")
    };
    let id = ContentId::of(&svg.bytes);
    document.add_image(id, svg).unwrap();
    let remove = document
        .change_as_this_person(put_picture(id).into())
        .unwrap();

    document.drop_unused_contents(|_| false);
    let png = document.images().get(id).unwrap().png_for_excel.unwrap();
    assert_eq!(&**document.contents().get(png).unwrap(), PNG_START);

    document.change_as_this_person(remove).unwrap();
    document.drop_unused_contents(|_| false);
    assert_eq!(document.contents().iter().count(), 0);
}

#[test]
fn all_images_together_have_a_limit() {
    // As if almost 64 MB were there: hashing them would take seconds.
    let mut images = Images {
        byte_count: Images::BYTES_MAX - PNG_START.len() - 2,
        ..Images::default()
    };

    assert_eq!(
        add(&mut images, png(b"abc")),
        Err(ImageRefusal::TooManyBytes)
    );
    assert!(add(&mut images, png(b"ab")).is_ok());

    // What was dropped makes room.
    images.keep_only(|_| false);
    assert!(add(&mut images, png(b"abc")).is_ok());
}
