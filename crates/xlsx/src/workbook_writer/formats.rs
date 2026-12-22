use std::fmt::Write as _;

use rustc_hash::FxHashMap;
use sheetwrite_document::{
    Alignment, Border, Borders, CellProtection, Color, Fill, Font, FontFamily, Gradient,
    GradientShape, HorizontalAlignment, LineStyle, NumberFormat, Pattern, PatternFill,
    ReadingOrder, Rgb, Style, TextPosition, TextRotation, ThemeColor, ThemeFont, Underline,
    VerticalAlignment,
};

use super::root;
use crate::error::{Result, SheetFault};
use crate::sheet::push_number;
use crate::xml::text::push_escaped;

/// Excel opens no workbook with more.
const FORMATS_MAX: usize = 65_490;
/// The ids below are Excel's own formats.
const FIRST_OWN_NUMBER_FORMAT: usize = 164;
/// Excel takes the first two fills for these, whatever a file says.
const FIRST_FILLS: [&str; 2] = [
    "<fill><patternFill patternType=\"none\"/></fill>",
    "<fill><patternFill patternType=\"gray125\"/></fill>",
];

/// The part with the formats of the cells, each at its place in `listed`. The first one is also
/// the format of cells that name none, and its font is the workbook's usual one.
pub(super) fn formats_xml(listed: &[Style]) -> Result<String> {
    if listed.len() > FORMATS_MAX {
        return Err(SheetFault::TooManyStyles.into());
    }

    let usual = [Style::default()];
    let formats = if listed.is_empty() { &usual } else { listed };

    let mut parts = Parts::default();
    for fill in FIRST_FILLS {
        parts.fills.place_of(fill.to_owned());
    }

    let mut cell_formats = String::new();
    for format in formats {
        parts.push_cell_format(&mut cell_formats, format);
    }

    let mut xml = root("styleSheet");
    parts.number_formats.push_list(&mut xml, "numFmts");
    parts.fonts.push_list(&mut xml, "fonts");
    parts.fills.push_list(&mut xml, "fills");
    parts.borders.push_list(&mut xml, "borders");
    xml.push_str("<cellStyleXfs count=\"1\"><xf/></cellStyleXfs>");
    push_list(&mut xml, "cellXfs", formats.len(), &cell_formats);
    xml.push_str(
        "<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/>\
         </cellStyles></styleSheet>",
    );
    Ok(xml)
}

#[derive(Default)]
struct Parts {
    number_formats: Entries,
    fonts: Entries,
    fills: Entries,
    borders: Entries,
}

/// Parts of one kind, each different one once.
#[derive(Default)]
struct Entries {
    xml: String,
    places: FxHashMap<String, usize>,
}

impl Entries {
    fn place_of(&mut self, entry: String) -> usize {
        self.place_with(entry, |_, new| new.to_owned())
    }

    /// `spell` gets the place of an entry that is new.
    fn place_with(&mut self, entry: String, spell: impl FnOnce(usize, &str) -> String) -> usize {
        let next = self.places.len();
        *self.places.entry(entry).or_insert_with_key(|new| {
            self.xml.push_str(&spell(next, new));
            next
        })
    }

    fn push_list(&self, xml: &mut String, name: &str) {
        if !self.places.is_empty() {
            push_list(xml, name, self.places.len(), &self.xml);
        }
    }
}

impl Parts {
    fn push_cell_format(&mut self, xml: &mut String, format: &Style) {
        let number_format = self.number_format_id(format.number_format.as_ref());
        let font = self.fonts.place_of(font_xml(&format.font));
        let fill = self.fills.place_of(fill_xml(format.fill.as_ref()));
        let border = self.borders.place_of(borders_xml(&format.borders));
        let alignment = alignment_xml(&format.alignment);
        let protection = protection_xml(&format.protection);

        push(
            xml,
            format_args!(
                "<xf numFmtId=\"{number_format}\" fontId=\"{font}\" fillId=\"{fill}\" \
                 borderId=\"{border}\" xfId=\"0\""
            ),
        );

        // Excel shows a part without its flag too, but other programs may not.
        let used_parts = [
            (number_format > 0, " applyNumberFormat=\"1\""),
            (font > 0, " applyFont=\"1\""),
            (fill > 0, " applyFill=\"1\""),
            (border > 0, " applyBorder=\"1\""),
            (!alignment.is_empty(), " applyAlignment=\"1\""),
            (!protection.is_empty(), " applyProtection=\"1\""),
        ];
        for (_, flag) in used_parts.iter().filter(|(is_used, _)| *is_used) {
            xml.push_str(flag);
        }

        if alignment.is_empty() && protection.is_empty() {
            xml.push_str("/>");
            return;
        }

        xml.push('>');
        xml.push_str(&alignment);
        xml.push_str(&protection);
        xml.push_str("</xf>");
    }

    fn number_format_id(&mut self, format: Option<&NumberFormat>) -> usize {
        let code = match format {
            None => return 0,
            Some(NumberFormat::BuiltIn(built_in)) => return usize::from(built_in.get()),
            Some(NumberFormat::Code(own)) => own.as_str().to_owned(),
        };

        let place = self.number_formats.place_with(code, |new_place, new| {
            let id = FIRST_OWN_NUMBER_FORMAT + new_place;
            let mut xml = format!("<numFmt numFmtId=\"{id}\" formatCode=\"");
            push_escaped(&mut xml, new);
            xml.push_str("\"/>");
            xml
        });
        FIRST_OWN_NUMBER_FORMAT + place
    }
}

fn push_list(xml: &mut String, name: &str, count: usize, entries: &str) {
    push(
        xml,
        format_args!("<{name} count=\"{count}\">{entries}</{name}>"),
    );
}

fn push(xml: &mut String, text: std::fmt::Arguments<'_>) {
    let _infallible = xml.write_fmt(text);
}

/// In the order in which Excel writes them.
fn font_xml(font: &Font) -> String {
    let mut xml = "<font>".to_owned();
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
        match switch {
            Some(true) => push(&mut xml, format_args!("<{name}/>")),
            Some(false) => push(&mut xml, format_args!("<{name} val=\"0\"/>")),
            None => {}
        }
    }

    push_value(&mut xml, "u", font.underline.map(underline_word));
    push_value(&mut xml, "vertAlign", font.position.map(position_word));
    if let Some(size) = font.size {
        xml.push_str("<sz val=\"");
        push_number(&mut xml, size.points());
        xml.push_str("\"/>");
    }
    if let Some(color) = font.color {
        push_color(&mut xml, "color", color);
    }
    if let Some(name) = &font.name {
        xml.push_str("<name val=\"");
        push_escaped(&mut xml, name.as_str());
        xml.push_str("\"/>");
    }
    push_value(&mut xml, "family", font.family.map(family_number));
    if let Some(set) = font.character_set {
        push(&mut xml, format_args!("<charset val=\"{set}\"/>"));
    }
    push_value(&mut xml, "scheme", font.theme_font.map(theme_font_word));

    xml.push_str("</font>");
    xml
}

fn push_value(xml: &mut String, name: &str, value: Option<&str>) {
    if let Some(word) = value {
        push(xml, format_args!("<{name} val=\"{word}\"/>"));
    }
}

fn push_color(xml: &mut String, name: &str, color: Color) {
    let tint = match color {
        Color::Automatic => {
            push(xml, format_args!("<{name} auto=\"1\"/>"));
            return;
        }
        Color::Indexed { color: index, tint } => {
            push(xml, format_args!("<{name} indexed=\"{}\"", index.get()));
            tint
        }
        Color::Rgb { color: rgb, tint } => {
            let Rgb { red, green, blue } = rgb;
            push(
                xml,
                format_args!("<{name} rgb=\"FF{red:02X}{green:02X}{blue:02X}\""),
            );
            tint
        }
        Color::Theme { color: theme, tint } => {
            push(
                xml,
                format_args!("<{name} theme=\"{}\"", theme_place(theme)),
            );
            tint
        }
    };

    let fraction = tint.fraction();
    if fraction != 0.0 {
        xml.push_str(" tint=\"");
        push_number(xml, fraction);
        xml.push('"');
    }
    xml.push_str("/>");
}

fn fill_xml(fill: Option<&Fill>) -> String {
    let mut xml = "<fill>".to_owned();
    match fill {
        None | Some(Fill::None) => return FIRST_FILLS[0].to_owned(),
        Some(Fill::Solid(color)) => {
            xml.push_str("<patternFill patternType=\"solid\">");
            push_color(&mut xml, "fgColor", *color);
            xml.push_str("</patternFill>");
        }
        Some(Fill::Pattern(pattern)) => push_pattern(&mut xml, pattern),
        Some(Fill::Gradient(gradient)) => push_gradient(&mut xml, gradient),
    }

    xml.push_str("</fill>");
    xml
}

fn push_pattern(xml: &mut String, fill: &PatternFill) {
    let word = fill.pattern().map_or("none", pattern_word);
    push(xml, format_args!("<patternFill patternType=\"{word}\""));

    let colors = [
        ("fgColor", fill.line_color()),
        ("bgColor", fill.background_color()),
    ];
    if colors.iter().all(|(_, color)| color.is_none()) {
        xml.push_str("/>");
        return;
    }

    xml.push('>');
    for (name, color) in colors {
        if let Some(known) = color {
            push_color(xml, name, known);
        }
    }
    xml.push_str("</patternFill>");
}

fn push_gradient(xml: &mut String, gradient: &Gradient) {
    xml.push_str("<gradientFill");
    match &gradient.shape {
        GradientShape::Linear(degrees) => push_numbers(xml, &[("degree", degrees.get())]),
        GradientShape::Path(inner) => {
            xml.push_str(" type=\"path\"");
            let edges = [
                ("left", inner.left.get()),
                ("right", inner.right.get()),
                ("top", inner.top.get()),
                ("bottom", inner.bottom.get()),
            ];
            push_numbers(xml, &edges);
        }
    }
    xml.push('>');

    for stop in gradient.stops.as_slice() {
        xml.push_str("<stop");
        push_numbers(xml, &[("position", stop.position.get())]);
        xml.push('>');
        push_color(xml, "color", stop.color);
        xml.push_str("</stop>");
    }
    xml.push_str("</gradientFill>");
}

fn push_numbers(xml: &mut String, attributes: &[(&str, f64)]) {
    for (name, number) in attributes {
        push(xml, format_args!(" {name}=\""));
        push_number(xml, *number);
        xml.push('"');
    }
}

fn borders_xml(borders: &Borders) -> String {
    let mut xml = "<border".to_owned();
    push_flag(&mut xml, "diagonalUp", borders.diagonal.up);
    push_flag(&mut xml, "diagonalDown", borders.diagonal.down);
    xml.push('>');

    push_border(&mut xml, "left", borders.left);
    push_border(&mut xml, "right", borders.right);
    push_border(&mut xml, "top", borders.top);
    push_border(&mut xml, "bottom", borders.bottom);
    push_border(&mut xml, "diagonal", borders.diagonal.line);
    // These two belong to ranges, and most cells have none.
    if borders.inner_vertical.is_some() {
        push_border(&mut xml, "vertical", borders.inner_vertical);
    }
    if borders.inner_horizontal.is_some() {
        push_border(&mut xml, "horizontal", borders.inner_horizontal);
    }

    xml.push_str("</border>");
    xml
}

fn push_border(xml: &mut String, name: &str, border: Option<Border>) {
    let Some(Border::Line { style, color }) = border else {
        push(xml, format_args!("<{name}/>"));
        return;
    };

    push(
        xml,
        format_args!("<{name} style=\"{}\">", line_style_word(style)),
    );
    push_color(xml, "color", color);
    push(xml, format_args!("</{name}>"));
}

/// Empty when nothing is set.
fn alignment_xml(alignment: &Alignment) -> String {
    let mut attributes = String::new();
    let mut push_attribute = |name: &str, value: Option<String>| {
        if let Some(text) = value {
            push(&mut attributes, format_args!(" {name}=\"{text}\""));
        }
    };

    let words = [
        ("horizontal", alignment.horizontal.map(horizontal_word)),
        ("vertical", alignment.vertical.map(vertical_word)),
        ("readingOrder", alignment.reading_order.map(order_number)),
    ];
    for (name, word) in words {
        push_attribute(name, word.map(str::to_owned));
    }

    let rotation = alignment.rotation.map(rotation_number);
    let indent = alignment.indent.map(|indent| indent.get());
    let relative_indent = alignment.relative_indent.map(|indent| indent.get());
    push_attribute("textRotation", rotation.map(|number| number.to_string()));
    push_attribute("indent", indent.map(|number| number.to_string()));
    push_attribute(
        "relativeIndent",
        relative_indent.map(|number| number.to_string()),
    );

    push_flag(&mut attributes, "wrapText", alignment.wrap_text);
    push_flag(&mut attributes, "shrinkToFit", alignment.shrink_to_fit);
    push_flag(
        &mut attributes,
        "justifyLastLine",
        alignment.justify_last_line,
    );
    element_with("alignment", &attributes)
}

/// Empty when nothing is set.
fn protection_xml(protection: &CellProtection) -> String {
    let mut attributes = String::new();
    push_flag(&mut attributes, "locked", protection.locked);
    push_flag(&mut attributes, "hidden", protection.formula_hidden);
    element_with("protection", &attributes)
}

fn element_with(name: &str, attributes: &str) -> String {
    if attributes.is_empty() {
        return String::new();
    }

    format!("<{name}{attributes}/>")
}

fn push_flag(xml: &mut String, name: &str, flag: Option<bool>) {
    if let Some(is_on) = flag {
        push(xml, format_args!(" {name}=\"{}\"", u8::from(is_on)));
    }
}

/// Up to 90 a file counts upwards from level, and after it downwards.
const fn rotation_number(rotation: TextRotation) -> u8 {
    match rotation {
        TextRotation::Degrees(degrees) => {
            let angle = degrees.get();
            if angle < 0 {
                90 + angle.unsigned_abs()
            } else {
                angle.unsigned_abs()
            }
        }
        TextRotation::ByContext => 254,
        TextRotation::Stacked => 255,
    }
}

const fn theme_place(color: ThemeColor) -> u8 {
    match color {
        ThemeColor::Background1 => 0,
        ThemeColor::Text1 => 1,
        ThemeColor::Background2 => 2,
        ThemeColor::Text2 => 3,
        ThemeColor::Accent1 => 4,
        ThemeColor::Accent2 => 5,
        ThemeColor::Accent3 => 6,
        ThemeColor::Accent4 => 7,
        ThemeColor::Accent5 => 8,
        ThemeColor::Accent6 => 9,
        ThemeColor::Hyperlink => 10,
        ThemeColor::FollowedHyperlink => 11,
    }
}

const fn underline_word(underline: Underline) -> &'static str {
    match underline {
        Underline::None => "none",
        Underline::Single => "single",
        Underline::Double => "double",
        Underline::SingleAccounting => "singleAccounting",
        Underline::DoubleAccounting => "doubleAccounting",
    }
}

const fn position_word(position: TextPosition) -> &'static str {
    match position {
        TextPosition::Baseline => "baseline",
        TextPosition::Superscript => "superscript",
        TextPosition::Subscript => "subscript",
    }
}

const fn family_number(family: FontFamily) -> &'static str {
    match family {
        FontFamily::NotApplicable => "0",
        FontFamily::Roman => "1",
        FontFamily::Swiss => "2",
        FontFamily::Modern => "3",
        FontFamily::Script => "4",
        FontFamily::Decorative => "5",
    }
}

const fn theme_font_word(font: ThemeFont) -> &'static str {
    match font {
        ThemeFont::None => "none",
        ThemeFont::Headings => "major",
        ThemeFont::Body => "minor",
    }
}

const fn horizontal_word(alignment: HorizontalAlignment) -> &'static str {
    match alignment {
        HorizontalAlignment::General => "general",
        HorizontalAlignment::Left => "left",
        HorizontalAlignment::Center => "center",
        HorizontalAlignment::Right => "right",
        HorizontalAlignment::Fill => "fill",
        HorizontalAlignment::Justify => "justify",
        HorizontalAlignment::CenterAcrossSelection => "centerContinuous",
        HorizontalAlignment::Distributed => "distributed",
    }
}

const fn vertical_word(alignment: VerticalAlignment) -> &'static str {
    match alignment {
        VerticalAlignment::Top => "top",
        VerticalAlignment::Center => "center",
        VerticalAlignment::Bottom => "bottom",
        VerticalAlignment::Justify => "justify",
        VerticalAlignment::Distributed => "distributed",
    }
}

const fn order_number(order: ReadingOrder) -> &'static str {
    match order {
        ReadingOrder::ByContext => "0",
        ReadingOrder::LeftToRight => "1",
        ReadingOrder::RightToLeft => "2",
    }
}

const fn line_style_word(style: LineStyle) -> &'static str {
    match style {
        LineStyle::Hair => "hair",
        LineStyle::Thin => "thin",
        LineStyle::Medium => "medium",
        LineStyle::Thick => "thick",
        LineStyle::Double => "double",
        LineStyle::Dotted => "dotted",
        LineStyle::Dashed => "dashed",
        LineStyle::DashDot => "dashDot",
        LineStyle::DashDotDot => "dashDotDot",
        LineStyle::MediumDashed => "mediumDashed",
        LineStyle::MediumDashDot => "mediumDashDot",
        LineStyle::MediumDashDotDot => "mediumDashDotDot",
        LineStyle::SlantDashDot => "slantDashDot",
    }
}

const fn pattern_word(pattern: Pattern) -> &'static str {
    match pattern {
        Pattern::DarkGray => "darkGray",
        Pattern::MediumGray => "mediumGray",
        Pattern::LightGray => "lightGray",
        Pattern::Gray125 => "gray125",
        Pattern::Gray0625 => "gray0625",
        Pattern::DarkHorizontal => "darkHorizontal",
        Pattern::DarkVertical => "darkVertical",
        Pattern::DarkDown => "darkDown",
        Pattern::DarkUp => "darkUp",
        Pattern::DarkGrid => "darkGrid",
        Pattern::DarkTrellis => "darkTrellis",
        Pattern::LightHorizontal => "lightHorizontal",
        Pattern::LightVertical => "lightVertical",
        Pattern::LightDown => "lightDown",
        Pattern::LightUp => "lightUp",
        Pattern::LightGrid => "lightGrid",
        Pattern::LightTrellis => "lightTrellis",
    }
}
