//! The format of a cell, a row or a column, and what a conditional format or a
//! table changes of it. Everything can be left unset, which isn't the same as
//! off: `bold: Some(false)` turns bold off over a bold column.

mod alignment;
mod border;
mod color;
mod fill;
mod font;
mod number_format;
mod painted;
mod painted_json;
mod problem;
mod protection;
mod table;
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
pub use painted::PaintedDash;
pub use painted::PaintedLine;
pub use painted::ThemePalette;
pub use problem::style_problem;
pub use protection::CellProtection;
pub use table::StyleId;
pub use table::StyleTable;
pub use table::CELL_FORMATS_MAX;

use crate::record::record;

record! {
    #[derive(Default)]
    Style {
        number_format: Option<NumberFormat> = "numberFormat",
        font: Font = "font",
        fill: Option<Fill> = "fill",
        borders: Borders = "borders",
        alignment: Alignment = "alignment",
        protection: CellProtection = "protection",
    }
}

/// Where a property stands that someone looked for at the top, by the names that
/// style sheets and other libraries have for it.
pub(crate) fn place_in_style(name: &str) -> Option<&'static str> {
    Some(match name {
        "bold" => "font.bold",
        "italic" => "font.italic",
        "underline" => "font.underline",
        "strikethrough" | "strike" => "font.strikethrough",
        "color" | "fontColor" => "font.color",
        "size" | "fontSize" => "font.size",
        "fontFamily" | "fontName" => "font.name",
        "background" | "backgroundColor" | "fillColor" => "fill.solid",
        "align" | "horizontalAlign" | "textAlign" => "alignment.horizontal",
        "verticalAlign" => "alignment.vertical",
        "wrap" | "wrapText" => "alignment.wrapText",
        "indent" => "alignment.indent",
        "rotation" | "textRotation" => "alignment.rotation",
        "shrinkToFit" => "alignment.shrinkToFit",
        "border" => "borders",
        "locked" => "protection.locked",
        _ => return None,
    })
}

pub(crate) mod line_runs;
pub(crate) mod line_settings;
pub(crate) mod line_width;
pub(crate) mod style_runs;
#[cfg(test)]
mod tests;

pub use line_runs::LineRuns;
pub use line_runs::LineSettings;
pub use line_runs::LineValue;
pub use line_settings::ColumnPatch;
pub use line_settings::ColumnSettings;
pub use line_settings::GroupDepth;
pub use line_settings::HeightInPoints;
pub use line_settings::HeightSource;
pub use line_settings::RowHeight;
pub use line_settings::RowPatch;
pub use line_settings::RowSettings;
pub use line_settings::WidthInDigits;
pub use line_width::LineWidth;
pub use style_runs::StyleRun;
pub use style_runs::StyleRuns;
