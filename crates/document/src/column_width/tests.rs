use super::{DigitWidth, WidthInPixels};
use crate::record::from_json;
use crate::style::Font;

fn digit(font: &str) -> DigitWidth {
    let read: Font = from_json(font).unwrap();
    DigitWidth::of(&read)
}

/// Excel shows a new column 64 pixels wide in Calibri and Arial, and 72 in its two fonts
/// for Chinese.
#[test]
fn a_width_in_digits_depends_on_the_default_font() {
    for (font, pixels, digits) in [
        ("{}", 64.0, 9.140_625),
        (r#"{"name":"Calibri","size":11}"#, 64.0, 9.140_625),
        (r#"{"name":"Aptos Narrow","size":11}"#, 64.0, 9.140_625),
        (r#"{"name":"ARIAL","size":10}"#, 64.0, 9.140_625),
        (r#"{"name":"等线","size":11}"#, 72.0, 9.0),
        (r#"{"name":"SimSun","size":11}"#, 72.0, 9.0),
        (r#"{"name":"Calibri","size":22}"#, 140.0, 10.0),
    ] {
        let width = digit(font)
            .digits(WidthInPixels::new(pixels).unwrap())
            .unwrap();
        assert_eq!(width.get().to_bits(), f64::to_bits(digits), "{font}");
    }
}

/// Up to a digit of 128 pixels. In a larger font, a file's steps are too wide for it.
#[test]
fn each_whole_pixel_comes_back_from_its_digits() {
    for font in [
        r#"{"size":1}"#,
        "{}",
        r#"{"name":"SimSun"}"#,
        r#"{"size":36}"#,
        r#"{"size":201}"#,
    ] {
        let own = digit(font);
        for pixels in 0..=255 {
            let given = WidthInPixels::new(f64::from(pixels)).unwrap();
            let back = own.pixels(own.digits(given).unwrap());
            assert_eq!(back.to_bits(), given.get().to_bits(), "{font} {pixels}");
        }
    }
}

#[test]
fn no_column_is_wider_than_excels_widest() {
    let calibri = digit("{}");
    let widest = WidthInPixels::new(256.0 * 7.0).unwrap();
    assert!(calibri.digits(widest).is_some());

    let wider = WidthInPixels::new(256.0 * 7.0 + 1.0).unwrap();
    assert_eq!(calibri.digits(wider), None);
}
