//! The format of a cell, a row or a column, and what a conditional format or a
//! table changes of it. Everything can be left unset, which isn't the same as
//! off: `bold: Some(false)` turns bold off over a bold column.

mod alignment;
mod border;
mod color;
mod fill;
mod font;
mod number_format;
mod protection;
mod whole_format;

pub use alignment::Alignment;
pub use alignment::HorizontalAlignment;
pub use alignment::Indent;
pub use alignment::ReadingOrder;
pub use alignment::RelativeIndent;
pub use alignment::RotationDegrees;
pub use alignment::TextRotation;
pub use alignment::VerticalAlignment;
pub use border::Border;
pub use border::Borders;
pub use border::DiagonalBorder;
pub use border::LineStyle;
pub use color::Color;
pub use color::PaletteIndex;
pub use color::Rgb;
pub use color::ThemeColor;
pub use color::Tint;
pub use fill::Fill;
pub use fill::Fraction;
pub use fill::Gradient;
pub use fill::GradientShape;
pub use fill::GradientStop;
pub use fill::GradientStops;
pub use fill::InnerRectangle;
pub use fill::Pattern;
pub use fill::PatternFill;
pub use font::Font;
pub use font::FontFamily;
pub use font::FontName;
pub use font::FontSize;
pub use font::TextPosition;
pub use font::ThemeFont;
pub use font::Underline;
pub use number_format::BuiltInFormat;
pub use number_format::FormatCode;
pub use number_format::NumberFormat;
pub use protection::CellProtection;

use crate::record::record;

record! {
    #[derive(Default, Hash)]
    Style {
        number_format: Option<NumberFormat> = "numberFormat",
        font: Font = "font",
        fill: Option<Fill> = "fill",
        borders: Borders = "borders",
        alignment: Alignment = "alignment",
        protection: CellProtection = "protection",
    }
}

#[cfg(test)]
mod tests;
