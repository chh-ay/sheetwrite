use sheetwrite_document::problem::FileProblems;
use sheetwrite_document::problem::Loss;
use sheetwrite_document::problem::ProblemCode;
use sheetwrite_document::style::Alignment;
use sheetwrite_document::style::Border;
use sheetwrite_document::style::Borders;
use sheetwrite_document::style::BuiltInFormat;
use sheetwrite_document::style::CellProtection;
use sheetwrite_document::style::Color;
use sheetwrite_document::style::Fill;
use sheetwrite_document::style::Font;
use sheetwrite_document::style::FontName;
use sheetwrite_document::style::FontSize;
use sheetwrite_document::style::Gradient;
use sheetwrite_document::style::GradientShape;
use sheetwrite_document::style::NumberFormat;
use sheetwrite_document::style::Pattern;
use sheetwrite_document::style::PatternFill;
use sheetwrite_document::style::Rgb;
use sheetwrite_document::style::Style;
use sheetwrite_document::style::CELL_FORMATS_MAX;

use super::{number_of_rotation, Use};
use crate::xml::distinct_texts::DistinctTexts;
use crate::xml::file_words::FileWord;
use crate::xml::spreadsheet::spreadsheet_part;
use crate::xml::writer::{DistinctElements, Element, OpenTag, XmlValue};

/// The ids below are Excel's own formats.
const FIRST_OWN_NUMBER_FORMAT: u32 = 164;
const NO_FILL: &str = "none";

/// Excel takes the currency of these from the computer when a file has only the number.
const LOCAL_AMOUNTS: [u8; 8] = [5, 6, 7, 8, 41, 42, 43, 44];

const USUAL_FONT: &str = "Calibri";
const USUAL_FONT_POINTS: f64 = 11.0;

/// Each number format, with its cells locked or not and their formulas hidden or not.
const SIMPLIFIED_FORMATS_MAX: usize = (OWN_NUMBER_FORMATS_MAX + 164) * 4;
/// From here on, a new format keeps only its number format, so that dates and amounts stay
/// readable, and its protection.
const WHOLE_FORMATS_MAX: usize = CELL_FORMATS_MAX - SIMPLIFIED_FORMATS_MAX;
const SIMPLIFIED: Loss<'static> = (
    ProblemCode::SimplifiedFormat,
    "The workbook has more cell formats than Excel can open. Some cells keep only their number \
     format and protection.",
);

/// Recorded in Excel 16 in English: 206 different codes open, 207 don't. Microsoft's list of
/// limits says 200 to 250, depending on the language.
const OWN_NUMBER_FORMATS_MAX: usize = 206;

/// The formats of a new workbook. Each gets its place when it is asked for, and all are written
/// at the end.
#[derive(Debug, Clone)]
pub struct NewFormats {
    /// The codes of the workbook's own number formats.
    number_formats: DistinctTexts,
    /// The codes for which there was no room.
    replaced_number_formats: DistinctTexts,
    fonts: DistinctElements,
    fills: DistinctElements,
    borders: DistinctElements,
    /// Only the usual format, which Excel calls Normal.
    named_formats: DistinctElements,
    cell_formats: DistinctElements,
    changes: DistinctElements,
    /// Its font gives every other font the name and the size that it lacks.
    usual: Style,
    problems: FileProblems,
}

struct Places {
    number_format: u32,
    font: u32,
    fill: u32,
    border: u32,
}

impl Default for NewFormats {
    fn default() -> Self {
        Self::new(Style::default())
    }
}

impl NewFormats {
    /// `usual` is the format of cells that name none. Its place is 0.
    #[must_use]
    pub fn new(usual: Style) -> Self {
        let mut fills = DistinctElements::new("fill");
        fills.place_of(|fill| write_plain_pattern(fill, NO_FILL));
        fills.place_of(|fill| write_plain_pattern(fill, Pattern::Gray125.word()));

        let mut whole = usual.as_whole_format();
        let font = &mut whole.font;
        font.name = font.name.take().or_else(|| FontName::new(USUAL_FONT));
        font.size = font
            .size
            .or_else(|| FontSize::from_points(USUAL_FONT_POINTS));

        let mut formats = Self {
            number_formats: DistinctTexts::default(),
            replaced_number_formats: DistinctTexts::default(),
            fonts: DistinctElements::new("font"),
            fills,
            borders: DistinctElements::new("border"),
            named_formats: DistinctElements::new("xf"),
            cell_formats: DistinctElements::new("xf"),
            changes: DistinctElements::new("dxf"),
            usual: whole.clone(),
            problems: FileProblems::default(),
        };
        formats.add(&whole);
        formats
    }

    /// The place of a cell's format in the file.
    pub fn place_of(&mut self, format: Style) -> u32 {
        let whole = format.as_whole_format();
        if self.count() < WHOLE_FORMATS_MAX {
            return self.add(&whole);
        }
        if let Some(known) = self.find(&whole) {
            return known;
        }

        self.problems.report(SIMPLIFIED, None);
        let simplified = Style {
            number_format: whole.number_format,
            protection: whole.protection,
            ..Style::default()
        };
        self.add(&simplified)
    }

    /// The place of what a conditional format or a table style changes. There, "off" turns
    /// something off.
    pub fn place_of_change(&mut self, change: &Style) -> u32 {
        let number_format = change.number_format.clone().map(|format| self.kept(format));
        let id = number_format
            .as_ref()
            .map(|format| self.number_format_id(format));
        let kept = Style {
            number_format,
            ..change.clone()
        };
        self.changes.place_of(|tag| write_change(tag, &kept, id))
    }

    /// By what number the file knows a number format.
    pub fn number_format_id(&mut self, format: &NumberFormat) -> u32 {
        match excel_number(&self.kept(format.clone())) {
            Ok(number) => number,
            Err(code) => FIRST_OWN_NUMBER_FORMAT + self.number_formats.index_of(code),
        }
    }

    /// `format`, or a similar one of Excel's if there is no room for it.
    fn kept(&mut self, format: NumberFormat) -> NumberFormat {
        let Err(code) = excel_number(&format) else {
            return format;
        };
        if self.number_formats.len() < OWN_NUMBER_FORMATS_MAX
            || self.number_formats.find(code).is_some()
        {
            return format;
        }

        if self.replaced_number_formats.find(code).is_none() {
            self.replaced_number_formats.index_of(code);
            let first = self.replaced_number_formats.iter().next().unwrap_or(code);
            let message = format!(
                "Excel can't open a workbook with more than {OWN_NUMBER_FORMATS_MAX} number \
                 formats of its own. Cells with one of the others, from {first} on, show their \
                 value in a similar format."
            );
            self.problems
                .report((ProblemCode::SimplifiedFormat, &message), None);
        }
        NumberFormat::BuiltIn(BuiltInFormat::similar_to(code))
    }

    #[must_use]
    pub const fn problems(&self) -> &FileProblems {
        &self.problems
    }

    pub(crate) const fn count(&self) -> usize {
        self.cell_formats.len()
    }

    fn add(&mut self, format: &Style) -> u32 {
        let font = self.whole_font(&format.font);
        let number_format = format.number_format.as_ref();
        let places = Places {
            number_format: number_format.map_or(0, |known| self.number_format_id(known)),
            font: self.fonts.place_of(|tag| write_font(tag, &font)),
            fill: self
                .fills
                .place_of(|tag| write_fill(tag, format.fill.as_ref(), Use::Cell)),
            border: self
                .borders
                .place_of(|tag| write_borders(tag, &format.borders)),
        };
        if self.named_formats.len() == 0 {
            self.named_formats
                .place_of(|tag| write_cell_format(tag, format, &places, None));
        }
        self.cell_formats
            .place_of(|tag| write_cell_format(tag, format, &places, Some(0)))
    }

    /// Without leaving the parts of an unknown format behind.
    fn find(&self, format: &Style) -> Option<u32> {
        let font = self.whole_font(&format.font);
        let places = Places {
            number_format: match format.number_format.as_ref().map(excel_number) {
                None => 0,
                Some(Ok(number)) => number,
                Some(Err(code)) => FIRST_OWN_NUMBER_FORMAT + self.number_formats.find(code)?,
            },
            font: self.fonts.find(|tag| write_font(tag, &font))?,
            fill: self
                .fills
                .find(|tag| write_fill(tag, format.fill.as_ref(), Use::Cell))?,
            border: self
                .borders
                .find(|tag| write_borders(tag, &format.borders))?,
        };
        self.cell_formats
            .find(|tag| write_cell_format(tag, format, &places, Some(0)))
    }

    fn whole_font(&self, font: &Font) -> Font {
        let usual = &self.usual.font;
        Font {
            name: font.name.clone().or_else(|| usual.name.clone()),
            size: font.size.or(usual.size),
            ..font.clone()
        }
    }

    /// The part with all of them.
    pub(crate) fn xml(&self) -> String {
        let mut xml = String::new();
        let mut root = spreadsheet_part(&mut xml, "styleSheet").content();
        if !self.number_formats.is_empty() {
            let list = root.child("numFmts");
            let mut formats = list.attribute("count", self.number_formats.len()).content();
            for (id, code) in (FIRST_OWN_NUMBER_FORMAT..).zip(self.number_formats.iter()) {
                formats
                    .child("numFmt")
                    .attribute("numFmtId", id)
                    .attribute("formatCode", code);
            }
        }

        self.fonts.write_into(root.child("fonts"));
        self.fills.write_into(root.child("fills"));
        self.borders.write_into(root.child("borders"));
        self.named_formats.write_into(root.child("cellStyleXfs"));
        self.cell_formats.write_into(root.child("cellXfs"));
        root.fixed(
            "<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/>\
             </cellStyles>",
        );
        if self.changes.len() > 0 {
            self.changes.write_into(root.child("dxfs"));
        }

        root.end();
        xml
    }
}

/// Excel's own number for a format, or the code that needs one of the workbook's.
fn excel_number(format: &NumberFormat) -> Result<u32, &str> {
    let code = match format {
        NumberFormat::BuiltIn(built_in) => match built_in.code() {
            Some(code) if LOCAL_AMOUNTS.contains(&built_in.get()) => code,
            Some(_) | None => return Ok(u32::from(built_in.get())),
        },
        NumberFormat::Code(own) => own.as_str(),
    };

    let mut built_in = (0..=u8::MAX).map_while(BuiltInFormat::new);
    let same = built_in.find(|known| known.code() == Some(code));
    match same.map(BuiltInFormat::get) {
        Some(number) if !LOCAL_AMOUNTS.contains(&number) => Ok(u32::from(number)),
        Some(_) | None => Err(code),
    }
}

/// `named_format` is the place of the named format that it follows.
fn write_cell_format(tag: OpenTag<'_>, format: &Style, used: &Places, named_format: Option<u32>) {
    let has_alignment = format.alignment != Alignment::default();
    let has_protection = format.protection != CellProtection::default();
    let mut element = tag
        .attribute("numFmtId", used.number_format)
        .attribute("fontId", used.font)
        .attribute("fillId", used.fill)
        .attribute("borderId", used.border)
        .optional_attribute("xfId", named_format)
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
        write_protection(element.child("protection"), &format.protection);
    }
}

fn write_change(tag: OpenTag<'_>, change: &Style, number_format_id: Option<u32>) {
    let mut element = tag.content();

    if change.font != Font::default() {
        write_font(element.child("font"), &change.font);
    }
    if let Some(format) = &change.number_format {
        let code = match format {
            NumberFormat::BuiltIn(built_in) => built_in.code(),
            NumberFormat::Code(own) => Some(own.as_str()),
        };
        element
            .child("numFmt")
            .optional_attribute("numFmtId", number_format_id)
            .optional_attribute("formatCode", code);
    }
    if let Some(fill) = &change.fill {
        write_fill(element.child("fill"), Some(fill), Use::Change);
    }
    if change.alignment != Alignment::default() {
        write_alignment(element.child("alignment"), &change.alignment);
    }
    if change.borders != Borders::default() {
        write_changed_borders(element.child("border"), &change.borders);
    }
    if change.protection != CellProtection::default() {
        write_protection(element.child("protection"), &change.protection);
    }
}

fn write_protection(tag: OpenTag<'_>, protection: &CellProtection) {
    tag.optional_attribute("locked", protection.locked)
        .optional_attribute("hidden", protection.formula_hidden);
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

fn write_fill(tag: OpenTag<'_>, fill: Option<&Fill>, used_by: Use) {
    match fill {
        None | Some(Fill::None) => write_plain_pattern(tag, NO_FILL),
        Some(Fill::Solid(color)) => {
            let mut element = tag.content();
            let pattern = element.child("patternFill");
            let mut colors = pattern.attribute("patternType", "solid").content();
            write_color(colors.child("fgColor"), *color);
            // The colour that Excel shows in a change.
            if used_by == Use::Change {
                write_color(colors.child("bgColor"), *color);
            }
        }
        Some(Fill::Pattern(pattern)) => write_pattern(tag, pattern, used_by),
        Some(Fill::Gradient(gradient)) => write_gradient(tag, gradient),
    }
}

fn write_plain_pattern(fill: OpenTag<'_>, word: &str) {
    let mut element = fill.content();
    element.child("patternFill").attribute("patternType", word);
}

fn write_pattern(tag: OpenTag<'_>, fill: &PatternFill, used_by: Use) {
    // A change without a pattern keeps that of the cell.
    let unset = (used_by == Use::Cell).then_some(NO_FILL);
    let word = fill.pattern().map(FileWord::word).or(unset);
    let mut element = tag.content();
    let pattern = element.child("patternFill");
    let mut colors = pattern.optional_attribute("patternType", word).content();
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
    let mut element = with_diagonals(tag, borders);
    for (name, border) in sides(borders) {
        write_border(element.child(name), border);
    }
}

/// Only the sides that the change sets.
fn write_changed_borders(tag: OpenTag<'_>, borders: &Borders) {
    let between = [
        ("vertical", borders.inner_vertical),
        ("horizontal", borders.inner_horizontal),
    ];
    let mut element = with_diagonals(tag, borders);
    for (name, border) in sides(borders).into_iter().chain(between) {
        if border.is_some() {
            write_border(element.child(name), border);
        }
    }
}

fn with_diagonals<'x>(tag: OpenTag<'x>, borders: &Borders) -> Element<'x> {
    tag.optional_attribute("diagonalUp", borders.diagonal.up)
        .optional_attribute("diagonalDown", borders.diagonal.down)
        .content()
}

/// A side's name in the file and its line.
type Side = (&'static str, Option<Border>);

const fn sides(borders: &Borders) -> [Side; 5] {
    [
        ("left", borders.left),
        ("right", borders.right),
        ("top", borders.top),
        ("bottom", borders.bottom),
        ("diagonal", borders.diagonal.line),
    ]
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
