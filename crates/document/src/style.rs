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

pub use alignment::{
    Alignment, HorizontalAlignment, Indent, ReadingOrder, RelativeIndent, RotationDegrees,
    TextRotation, VerticalAlignment,
};
pub use border::{Border, Borders, DiagonalBorder, LineStyle};
pub use color::{Color, PaletteIndex, Rgb, ThemeColor, Tint};
pub use fill::{
    Fill, Fraction, Gradient, GradientShape, GradientStop, GradientStops, InnerRectangle, Pattern,
    PatternFill,
};
pub use font::{Font, FontFamily, FontName, FontSize, TextPosition, ThemeFont, Underline};
pub use number_format::{BuiltInFormat, FormatCode, NumberFormat};
pub use painted::{PaintedDash, PaintedLine, ThemePalette};
pub use problem::style_problem;
pub use protection::CellProtection;
pub use table::{StyleId, StyleTable, CELL_FORMATS_MAX};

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

pub use line_runs::{LineRuns, LineSettings, LineValue};
pub use line_settings::{
    ColumnPatch, ColumnSettings, GroupDepth, HeightInPoints, HeightSource, RowHeight, RowPatch,
    RowSettings, WidthInDigits,
};
pub use line_width::LineWidth;
pub use style_runs::{StyleRun, StyleRuns};
