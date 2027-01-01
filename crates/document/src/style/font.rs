use sheetwrite_base::number_conversion::excel_integer;

use super::color::Color;
use crate::record::{choice, record, write_number, write_string, Input, Record};
use crate::text_rules::is_within;

record! {
    #[derive(Default)]
    Font {
        name: Option<FontName> = "name",
        size: Option<FontSize> = "size",
        color: Option<Color> = "color",
        bold: Option<bool> = "bold",
        italic: Option<bool> = "italic",
        underline: Option<Underline> = "underline",
        strikethrough: Option<bool> = "strikethrough",
        position: Option<TextPosition> = "position",
        outline: Option<bool> = "outline",
        shadow: Option<bool> = "shadow",
        condense: Option<bool> = "condense",
        extend: Option<bool> = "extend",
        /// The font of the theme that this one follows.
        theme_font: Option<ThemeFont> = "themeFont",
        family: Option<FontFamily> = "family",
        /// Windows' number for it, such as 161 for Greek.
        character_set: Option<u8> = "characterSet",
    }
}

const NAME_UNITS_MAX: usize = 31;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontName(Box<str>);

impl FontName {
    /// `None` for a name that is empty, longer than Excel stores or holds a
    /// control character.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let is_valid =
            !name.is_empty() && is_within(name, NAME_UNITS_MAX) && !name.contains(char::is_control);

        is_valid.then(|| Self(Box::from(name)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for FontName {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let name = input.string();
        input.checked(Self::new(&name), || Self(Box::from("refused")))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
}

/// In twentieths of a point, the steps Excel stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontSize(u16);

impl FontSize {
    const STEPS_PER_POINT: f64 = 20.0;
    const LEAST: Self = Self(20);
    const MOST: Self = Self(8_191);

    /// The step at or below `points`, as Excel does it. `None` below 1 and
    /// above 409.55.
    #[must_use]
    pub fn from_points(points: f64) -> Option<Self> {
        let steps = excel_integer(points * Self::STEPS_PER_POINT).ok()?;

        u16::try_from(steps)
            .ok()
            .filter(|size| (Self::LEAST.0..=Self::MOST.0).contains(size))
            .map(Self)
    }

    #[must_use]
    pub fn points(self) -> f64 {
        f64::from(self.0) / Self::STEPS_PER_POINT
    }
}

impl Record for FontSize {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let points = input.number();
        input.checked(Self::from_points(points), || Self::LEAST)
    }

    fn write(&self, out: &mut String) {
        write_number(out, self.points());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "number".to_owned()
    }
}

choice! {
    Underline {
        None = "none",
        Single = "single",
        Double = "double",
        SingleAccounting = "singleAccounting",
        DoubleAccounting = "doubleAccounting",
    }
}

choice! {
    TextPosition {
        Baseline = "baseline",
        Superscript = "superscript",
        Subscript = "subscript",
    }
}

choice! {
    ThemeFont {
        None = "none",
        Headings = "headings",
        Body = "body",
    }
}

choice! {
    FontFamily {
        NotApplicable = "notApplicable",
        Roman = "roman",
        Swiss = "swiss",
        Modern = "modern",
        Script = "script",
        Decorative = "decorative",
    }
}
