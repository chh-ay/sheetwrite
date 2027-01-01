//! A style as the painters read it.

use crate::record::{write_number, ObjectWriter};
use crate::style::{
    Border, BuiltInFormat, Color, DiagonalBorder, Fill, Font, Gradient, GradientShape,
    HorizontalAlignment, NumberFormat, PaintedDash, Rgb, Style, TextRotation, ThemeColor,
    ThemePalette, Tint, Underline, VerticalAlignment,
};

/// On a screen of 96 dots per inch, as Excel and browsers count.
pub(crate) const POINTS_PER_PIXEL: f64 = 0.75;

impl Style {
    /// One flat object with colors as `#rrggbb` and sizes in CSS pixels. What is left
    /// out has the painter's default, except that a text without a vertical alignment
    /// stands at the bottom, as in Excel.
    #[must_use]
    pub fn painted_as_json(&self, theme: &ThemePalette) -> String {
        let mut out = String::new();
        let mut painted = ObjectWriter::open(&mut out);

        write_font(&mut painted, &self.font);
        if !self.has_ordinary_text(theme) {
            write_color(&mut painted, "color", self.font.color, theme);
        }
        if let Some(fill) = &self.fill {
            write_fill(&mut painted, fill, theme);
        }
        self.write_alignment(&mut painted);
        if let Some(code) = self
            .number_format
            .as_ref()
            .and_then(NumberFormat::shown_code)
        {
            painted.string("numberFormat", code);
        }
        if let Some(borders) = self.painted_borders(theme) {
            painted.json("border", &borders);
        }

        painted.close();
        out
    }

    /// Excel gives most text the theme's black by name. Without a fill of its own such a
    /// text takes the grid's color, or a dark grid would show black on black.
    fn has_ordinary_text(&self, theme: &ThemePalette) -> bool {
        self.fill.is_none()
            && matches!(
                self.font.color,
                Some(Color::Theme {
                    color: ThemeColor::Text1,
                    tint: Tint::NONE,
                })
            )
            && theme.color(ThemeColor::Text1) == Rgb::BLACK
    }

    fn write_alignment(&self, painted: &mut ObjectWriter<'_>) {
        let alignment = &self.alignment;
        // Without one the painter goes by the value, which is what "general" means.
        if let Some(horizontal) = alignment.horizontal {
            if horizontal != HorizontalAlignment::General {
                painted.field("align", &horizontal);
            }
        }

        match alignment.vertical.unwrap_or(VerticalAlignment::Bottom) {
            // The painter's word for it.
            VerticalAlignment::Center => painted.string("verticalAlign", "middle"),
            other @ (VerticalAlignment::Top
            | VerticalAlignment::Bottom
            | VerticalAlignment::Justify
            | VerticalAlignment::Distributed) => painted.field("verticalAlign", &other),
        }

        painted.field("indent", &alignment.indent);
        painted.field("shrinkToFit", &alignment.shrink_to_fit);
        painted.field("wrap", &alignment.wrap_text);
        match alignment.rotation {
            Some(TextRotation::Degrees(degrees)) => painted.field("textRotation", &degrees),
            Some(TextRotation::Stacked) => painted.string("textRotation", "vertical"),
            Some(TextRotation::ByContext) | None => (),
        }
    }

    fn painted_borders(&self, theme: &ThemePalette) -> Option<String> {
        let borders = &self.borders;
        let sides = [
            ("top", &borders.top),
            ("right", &borders.right),
            ("bottom", &borders.bottom),
            ("left", &borders.left),
        ];

        let mut out = String::new();
        let mut painted = ObjectWriter::open(&mut out);
        let mut has_line = false;
        for (name, side) in sides {
            if let Some(line) = side.as_ref().and_then(|own| painted_line(own, None, theme)) {
                painted.json(name, &line);
                has_line = true;
            }
        }

        let diagonal = &borders.diagonal;
        let across = diagonal.line.as_ref();
        if let Some(line) = across.and_then(|own| painted_line(own, Some(diagonal), theme)) {
            painted.json("diagonal", &line);
            has_line = true;
        }

        painted.close();
        has_line.then_some(out)
    }
}

fn write_font(painted: &mut ObjectWriter<'_>, font: &Font) {
    painted.field("bold", &font.bold);
    painted.field("italic", &font.italic);
    match font.underline {
        Some(Underline::Single) => painted.field_always("underline", &true),
        Some(Underline::None) => painted.field_always("underline", &false),
        Some(
            named @ (Underline::Double | Underline::SingleAccounting | Underline::DoubleAccounting),
        ) => painted.field("underline", &named),
        None => (),
    }
    painted.field("strikethrough", &font.strikethrough);
    if let Some(size) = font.size {
        painted.json("fontSize", &number(size.points() / POINTS_PER_PIXEL));
    }
    if let Some(name) = &font.name {
        painted.string("fontFamily", name.as_str());
    }
}

fn write_fill(painted: &mut ObjectWriter<'_>, fill: &Fill, theme: &ThemePalette) {
    match fill {
        Fill::None => (),
        Fill::Solid(color) => write_color(painted, "backgroundColor", Some(*color), theme),
        Fill::Pattern(pattern) => {
            painted.field("patternStyle", &pattern.pattern());
            write_color(painted, "patternColor", pattern.line_color(), theme);
            write_color(
                painted,
                "backgroundColor",
                pattern.background_color(),
                theme,
            );
        }
        Fill::Gradient(gradient) => {
            if let Some(colors) = painted_gradient(gradient, theme) {
                painted.json("gradientFill", &colors);
            }
        }
    }
}

/// `None` when a stop has the automatic color, which a gradient can't show.
fn painted_gradient(gradient: &Gradient, theme: &ThemePalette) -> Option<String> {
    let stops: Vec<String> = gradient
        .stops
        .as_slice()
        .iter()
        .map(|stop| {
            let color = stop.color.painted(theme)?;
            let mut out = String::new();
            let mut painted = ObjectWriter::open(&mut out);
            painted.field_always("position", &stop.position);
            painted.field("color", &color);
            painted.close();
            Some(out)
        })
        .collect::<Option<_>>()?;

    let mut out = String::new();
    let mut painted = ObjectWriter::open(&mut out);
    match &gradient.shape {
        GradientShape::Linear(angle) => painted.field("degree", angle),
        GradientShape::Path(inner) => {
            painted.string("type", "path");
            painted.field_always("left", &inner.left);
            painted.field_always("right", &inner.right);
            painted.field_always("top", &inner.top);
            painted.field_always("bottom", &inner.bottom);
        }
    }
    painted.json("stops", &format!("[{}]", stops.join(",")));
    painted.close();
    Some(out)
}

/// `None` where no line is. A diagonal line also says between which corners it goes.
fn painted_line(
    border: &Border,
    diagonal: Option<&DiagonalBorder>,
    theme: &ThemePalette,
) -> Option<String> {
    let Border::Line { style, color } = border else {
        return None;
    };
    let line = style.painted();
    let dash = match line.dash {
        PaintedDash::Solid => "solid",
        PaintedDash::Dashed => "dashed",
        PaintedDash::Dotted => "dotted",
    };

    let mut out = String::new();
    let mut painted = ObjectWriter::open(&mut out);
    write_color(&mut painted, "color", Some(*color), theme);
    painted.json("width", &line.width_in_pixels.to_string());
    painted.string("style", dash);
    if let Some(ends) = diagonal {
        painted.field("up", &ends.up);
        painted.field("down", &ends.down);
    }
    painted.close();
    Some(out)
}

fn write_color(
    painted: &mut ObjectWriter<'_>,
    name: &str,
    color: Option<Color>,
    theme: &ThemePalette,
) {
    let shown: Option<Rgb> = color.and_then(|own| own.painted(theme));
    painted.field(name, &shown);
}

fn number(value: f64) -> String {
    let mut out = String::new();
    write_number(&mut out, value);
    out
}

impl NumberFormat {
    /// `None` for General, which shows a number without a format.
    #[must_use]
    pub fn shown_code(&self) -> Option<&str> {
        let code = match self {
            Self::BuiltIn(format) => format.code()?,
            Self::Code(code) => code.as_str(),
        };
        (!code.eq_ignore_ascii_case("General")).then_some(code)
    }
}

impl BuiltInFormat {
    /// As Excel shows it in English (US), recorded there. The file format's standard names other
    /// codes for some. `None` for a number without a format, which Excel shows as General.
    #[must_use]
    pub const fn code(self) -> Option<&'static str> {
        Some(match self.get() {
            0 => "General",
            1 => "0",
            2 => "0.00",
            3 => "#,##0",
            4 => "#,##0.00",
            5 => "$#,##0_);($#,##0)",
            6 => "$#,##0_);[Red]($#,##0)",
            7 => "$#,##0.00_);($#,##0.00)",
            8 => "$#,##0.00_);[Red]($#,##0.00)",
            9 => "0%",
            10 => "0.00%",
            11 => "0.00E+00",
            12 => "# ?/?",
            13 => "# ??/??",
            // From 27 on, those of the East Asian versions, where the code depends on the language.
            14 | 27..=31 | 36 | 50..=58 => "m/d/yyyy",
            15 => "d-mmm-yy",
            16 => "d-mmm",
            17 => "mmm-yy",
            18 => "h:mm AM/PM",
            19 => "h:mm:ss AM/PM",
            20 => "h:mm",
            21 | 32..=35 => "h:mm:ss",
            22 => "m/d/yyyy h:mm",
            37 => "#,##0_);(#,##0)",
            38 => "#,##0_);[Red](#,##0)",
            39 => "#,##0.00_);(#,##0.00)",
            40 => "#,##0.00_);[Red](#,##0.00)",
            41 => r#"_(* #,##0_);_(* (#,##0);_(* "-"_);_(@_)"#,
            42 => r#"_($* #,##0_);_($* (#,##0);_($* "-"_);_(@_)"#,
            43 => r#"_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)"#,
            44 => r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#,
            45 => "mm:ss",
            46 => "[h]:mm:ss",
            47 => "mm:ss.0",
            48 => "##0.0E+0",
            49 => "@",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
