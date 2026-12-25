use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::{
    Alignment, Border, Borders, CellProtection, Color, Fill, Font, Gradient, GradientShape,
    NumberFormat, PatternFill, Rgb, Style,
};

use super::number_of_rotation;
use crate::distinct_texts::DistinctTexts;
use crate::file_words::FileWord;
use crate::workbook_writer::spreadsheet_part;
use crate::xml::writer::{DistinctElements, Element, OpenTag, XmlValue};

/// The ids below are Excel's own formats.
const FIRST_OWN_NUMBER_FORMAT: u32 = 164;
/// Excel takes the first two fills for these, whatever a file says.
const FIRST_FILLS: [&str; 2] = ["none", "gray125"];

/// The part with the formats of the cells, each at its place in `listed`. The first one is also
/// the format of cells that name none, and its font is the workbook's usual one.
pub(crate) fn formats_xml(listed: &[Style]) -> String {
    let usual = [Style::default()];
    let formats = if listed.is_empty() { &usual } else { listed };

    let mut parts = Parts::new();
    let places: Vec<Places> = formats
        .iter()
        .map(|format| parts.places_of(format))
        .collect();

    let mut xml = String::new();
    let mut root = spreadsheet_part(&mut xml, "styleSheet").content();
    parts.write_number_formats(&mut root);
    parts.fonts.write_into(root.child("fonts"));
    parts.fills.write_into(root.child("fills"));
    parts.borders.write_into(root.child("borders"));
    root.fixed("<cellStyleXfs count=\"1\"><xf/></cellStyleXfs>");

    let list = root.child("cellXfs").attribute("count", formats.len());
    let mut cell_formats = list.content();
    for (format, used) in formats.iter().zip(&places) {
        write_cell_format(cell_formats.child("xf"), format, used);
    }
    cell_formats.end();

    root.fixed(
        "<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/>\
         </cellStyles>",
    );
    root.end();
    xml
}

struct Parts {
    /// The codes of a workbook's own number formats.
    number_formats: DistinctTexts,
    fonts: DistinctElements,
    fills: DistinctElements,
    borders: DistinctElements,
}

struct Places {
    number_format: u32,
    font: u32,
    fill: u32,
    border: u32,
}

impl Parts {
    fn new() -> Self {
        let mut fills = DistinctElements::new("fill");
        for pattern in FIRST_FILLS {
            fills.place_of(|fill| write_plain_pattern(fill, pattern));
        }

        Self {
            number_formats: DistinctTexts::default(),
            fonts: DistinctElements::new("font"),
            fills,
            borders: DistinctElements::new("border"),
        }
    }

    fn places_of(&mut self, format: &Style) -> Places {
        let number_format = match &format.number_format {
            None => 0,
            Some(NumberFormat::BuiltIn(built_in)) => u32::from(built_in.get()),
            Some(NumberFormat::Code(own)) => {
                FIRST_OWN_NUMBER_FORMAT + self.number_formats.index_of(own.as_str())
            }
        };

        Places {
            number_format,
            font: self.fonts.place_of(|tag| write_font(tag, &format.font)),
            fill: self
                .fills
                .place_of(|tag| write_fill(tag, format.fill.as_ref())),
            border: self
                .borders
                .place_of(|tag| write_borders(tag, &format.borders)),
        }
    }

    fn write_number_formats(&self, root: &mut Element<'_>) {
        if self.number_formats.is_empty() {
            return;
        }

        let list = root.child("numFmts");
        let mut formats = list.attribute("count", self.number_formats.len()).content();
        for (index, code) in self.number_formats.iter().enumerate() {
            formats
                .child("numFmt")
                .attribute("numFmtId", usize_from_u32(FIRST_OWN_NUMBER_FORMAT) + index)
                .attribute("formatCode", code);
        }
    }
}

fn write_cell_format(tag: OpenTag<'_>, format: &Style, used: &Places) {
    let has_alignment = format.alignment != Alignment::default();
    let has_protection = format.protection != CellProtection::default();
    let mut element = tag
        .attribute("numFmtId", used.number_format)
        .attribute("fontId", used.font)
        .attribute("fillId", used.fill)
        .attribute("borderId", used.border)
        .attribute("xfId", false)
        // Excel shows a part without its flag too, but other programs may not.
        .optional_attribute(
            "applyNumberFormat",
            (used.number_format > 0).then_some(true),
        )
        .optional_attribute("applyFont", (used.font > 0).then_some(true))
        .optional_attribute("applyFill", (used.fill > 0).then_some(true))
        .optional_attribute("applyBorder", (used.border > 0).then_some(true))
        .optional_attribute("applyAlignment", has_alignment.then_some(true))
        .optional_attribute("applyProtection", has_protection.then_some(true))
        .content();

    if has_alignment {
        write_alignment(element.child("alignment"), &format.alignment);
    }
    if has_protection {
        element
            .child("protection")
            .optional_attribute("locked", format.protection.locked)
            .optional_attribute("hidden", format.protection.formula_hidden);
    }
}

/// In the order in which Excel writes them.
fn write_font(tag: OpenTag<'_>, font: &Font) {
    let mut element = tag.content();
    let switches = [
        ("b", font.bold),
        ("i", font.italic),
        ("strike", font.strikethrough),
        ("condense", font.condense),
        ("extend", font.extend),
        ("outline", font.outline),
        ("shadow", font.shadow),
    ];
    for (name, switch) in switches {
        if let Some(is_on) = switch {
            let off = (!is_on).then_some(false);
            element.child(name).optional_attribute("val", off);
        }
    }

    write_value_of(&mut element, "u", font.underline);
    write_value_of(&mut element, "vertAlign", font.position);
    write_value_of(&mut element, "sz", font.size.map(|size| size.points()));
    if let Some(color) = font.color {
        write_color(element.child("color"), color);
    }
    write_value_of(
        &mut element,
        "name",
        font.name.as_ref().map(|name| name.as_str()),
    );
    write_value_of(&mut element, "family", font.family);
    write_value_of(&mut element, "charset", font.character_set);
    write_value_of(&mut element, "scheme", font.theme_font);
}

fn write_value_of(font: &mut Element<'_>, name: &'static str, value: Option<impl XmlValue>) {
    if let Some(known) = value {
        font.child(name).attribute("val", known);
    }
}

fn write_color(tag: OpenTag<'_>, color: Color) {
    let (colored, tint) = match color {
        Color::Automatic => {
            tag.attribute("auto", true);
            return;
        }
        Color::Indexed { color: index, tint } => (tag.attribute("indexed", index.get()), tint),
        Color::Rgb { color: rgb, tint } => {
            let Rgb { red, green, blue } = rgb;
            let spelled = format!("FF{red:02X}{green:02X}{blue:02X}");
            (tag.attribute("rgb", spelled.as_str()), tint)
        }
        Color::Theme { color: theme, tint } => (tag.attribute("theme", theme), tint),
    };

    let fraction = tint.fraction();
    colored.optional_attribute("tint", (fraction != 0.0).then_some(fraction));
}

fn write_fill(tag: OpenTag<'_>, fill: Option<&Fill>) {
    match fill {
        None | Some(Fill::None) => write_plain_pattern(tag, FIRST_FILLS[0]),
        Some(Fill::Solid(color)) => {
            let mut element = tag.content();
            let pattern = element.child("patternFill");
            let mut colors = pattern.attribute("patternType", "solid").content();
            write_color(colors.child("fgColor"), *color);
        }
        Some(Fill::Pattern(pattern)) => write_pattern(tag, pattern),
        Some(Fill::Gradient(gradient)) => write_gradient(tag, gradient),
    }
}

fn write_plain_pattern(fill: OpenTag<'_>, word: &str) {
    let mut element = fill.content();
    element.child("patternFill").attribute("patternType", word);
}

fn write_pattern(tag: OpenTag<'_>, fill: &PatternFill) {
    let word = fill.pattern().map_or(FIRST_FILLS[0], FileWord::word);
    let mut element = tag.content();
    let pattern = element.child("patternFill");
    let mut colors = pattern.attribute("patternType", word).content();
    for (name, color) in [
        ("fgColor", fill.line_color()),
        ("bgColor", fill.background_color()),
    ] {
        if let Some(known) = color {
            write_color(colors.child(name), known);
        }
    }
}

fn write_gradient(tag: OpenTag<'_>, gradient: &Gradient) {
    let mut element = tag.content();
    let shape = element.child("gradientFill");
    let mut stops = match &gradient.shape {
        GradientShape::Linear(degrees) => shape.attribute("degree", degrees.get()),
        GradientShape::Path(inner) => shape
            .attribute("type", "path")
            .attribute("left", inner.left.get())
            .attribute("right", inner.right.get())
            .attribute("top", inner.top.get())
            .attribute("bottom", inner.bottom.get()),
    }
    .content();
    for stop in gradient.stops.as_slice() {
        let place = stops
            .child("stop")
            .attribute("position", stop.position.get());
        write_color(place.content().child("color"), stop.color);
    }
}

fn write_borders(tag: OpenTag<'_>, borders: &Borders) {
    let mut element = tag
        .optional_attribute("diagonalUp", borders.diagonal.up)
        .optional_attribute("diagonalDown", borders.diagonal.down)
        .content();
    for (name, border) in [
        ("left", borders.left),
        ("right", borders.right),
        ("top", borders.top),
        ("bottom", borders.bottom),
        ("diagonal", borders.diagonal.line),
    ] {
        write_border(element.child(name), border);
    }

    // These two belong to ranges, and most cells have none.
    for (name, border) in [
        ("vertical", borders.inner_vertical),
        ("horizontal", borders.inner_horizontal),
    ] {
        if border.is_some() {
            write_border(element.child(name), border);
        }
    }
}

fn write_border(tag: OpenTag<'_>, border: Option<Border>) {
    if let Some(Border::Line { style, color }) = border {
        let line = tag.attribute("style", style);
        write_color(line.content().child("color"), color);
    }
}

fn write_alignment(tag: OpenTag<'_>, alignment: &Alignment) {
    let relative_indent = alignment.relative_indent.map(|indent| indent.get());
    tag.optional_attribute("horizontal", alignment.horizontal)
        .optional_attribute("vertical", alignment.vertical)
        .optional_attribute("readingOrder", alignment.reading_order)
        .optional_attribute("textRotation", alignment.rotation.map(number_of_rotation))
        .optional_attribute("indent", alignment.indent.map(|indent| indent.get()))
        .optional_attribute("relativeIndent", relative_indent)
        .optional_attribute("wrapText", alignment.wrap_text)
        .optional_attribute("shrinkToFit", alignment.shrink_to_fit)
        .optional_attribute("justifyLastLine", alignment.justify_last_line);
}

#[cfg(test)]
mod tests;
