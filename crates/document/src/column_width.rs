//! Widths of columns in pixels. The document has them as a file does, in digits of its
//! default font.

use crate::line_settings::WidthInDigits;
use crate::record::decimal_number;
use crate::style::Font;

decimal_number! {
    /// As a screen of 96 dots per inch shows it, with the space beside the text. How much
    /// Excel allows depends on the font, see [`DigitWidth::digits`].
    WidthInPixels, 0.0..=100_000.0
}

/// A file has widths in steps of this part of a digit.
const STEPS_PER_DIGIT: f64 = 256.0;

/// The pixels of the widest digit in the workbook's default font.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DigitWidth(u16);

/// What Excel shows for a font in one size.
struct MeasuredFont {
    points: f64,
    digit_width: f64,
}

const CALIBRI: MeasuredFont = MeasuredFont {
    points: 11.0,
    digit_width: 7.0,
};

/// Measured in Excel for the default fonts of its versions and languages. Every other
/// font counts as Calibri, which is a guess.
fn measured(name: &str) -> MeasuredFont {
    match name.to_lowercase().as_str() {
        "arial" => MeasuredFont {
            points: 10.0,
            digit_width: 7.0,
        },
        "dengxian" | "等线" | "simsun" | "宋体" => MeasuredFont {
            points: 11.0,
            digit_width: 8.0,
        },
        _ => CALIBRI,
    }
}

impl DigitWidth {
    /// `font` is that of the workbook's plain style. Without a name or a size, it is
    /// Calibri 11, as in Excel.
    #[must_use]
    pub fn of(font: &Font) -> Self {
        let own = font
            .name
            .as_ref()
            .map_or(CALIBRI, |name| measured(name.as_str()));
        let points = font.size.map_or(own.points, |size| size.points());

        let pixels = (own.digit_width * points / own.points).round().max(1.0);
        Self(whole_pixels(pixels))
    }

    /// `None` for more than Excel's widest column.
    #[must_use]
    pub fn digits(self, width: WidthInPixels) -> Option<WidthInDigits> {
        let steps = (width.get() / f64::from(self.0) * STEPS_PER_DIGIT).floor();
        WidthInDigits::new(steps / STEPS_PER_DIGIT)
    }

    /// Excel rounds to half a digit first, in the steps of a file.
    #[must_use]
    pub fn pixels(self, width: WidthInDigits) -> f64 {
        let digit = f64::from(self.0);
        let half_a_pixel = (STEPS_PER_DIGIT / 2.0 / digit).floor();
        ((width.get() * STEPS_PER_DIGIT + half_a_pixel) / STEPS_PER_DIGIT * digit).floor()
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Excel's largest font has 409 points, so a digit has less than 1000 pixels"
)]
const fn whole_pixels(pixels: f64) -> u16 {
    pixels as u16
}

#[cfg(test)]
mod tests;
