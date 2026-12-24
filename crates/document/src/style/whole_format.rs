//! A cell's format is whole: it says everything about the look of the cell. There,
//! "off" and "not set" are the same. In a change, "off" is what turns something off.

use crate::style::{
    Alignment, Border, Borders, BuiltInFormat, CellProtection, Color, DiagonalBorder, Fill, Font,
    HorizontalAlignment, NumberFormat, ReadingOrder, Style, TextPosition, TextRotation, ThemeFont,
    Underline, VerticalAlignment,
};

impl Style {
    /// This style with everything that `change` sets.
    #[must_use]
    pub fn with(&self, change: &Self) -> Self {
        let Self {
            number_format,
            font,
            fill,
            borders,
            alignment,
            protection,
        } = change;

        Self {
            number_format: either(number_format.as_ref(), self.number_format.as_ref()),
            font: self.font.with(font),
            fill: either(fill.as_ref(), self.fill.as_ref()),
            borders: self.borders.with(borders),
            alignment: self.alignment.with(alignment),
            protection: self.protection.with(protection),
        }
    }

    /// The same look, without what is only said to be off, so that two formats with one
    /// look are equal.
    #[must_use]
    pub(crate) fn as_whole_format(self) -> Self {
        let general = NumberFormat::BuiltIn(BuiltInFormat::GENERAL);

        Self {
            number_format: unless(self.number_format, &general),
            font: self.font.without_off(),
            fill: unless(self.fill, &Fill::None),
            borders: self.borders.without_off(),
            alignment: self.alignment.without_off(),
            protection: self.protection.without_off(),
        }
    }
}

fn either<T: Clone>(change: Option<&T>, own: Option<&T>) -> Option<T> {
    change.or(own).cloned()
}

fn unless<T: PartialEq>(set: Option<T>, off: &T) -> Option<T> {
    set.filter(|value| value != off)
}

impl Font {
    fn with(&self, change: &Self) -> Self {
        let Self {
            name,
            size,
            color,
            bold,
            italic,
            underline,
            strikethrough,
            position,
            outline,
            shadow,
            condense,
            extend,
            theme_font,
            family,
            character_set,
        } = change;

        Self {
            name: either(name.as_ref(), self.name.as_ref()),
            size: size.or(self.size),
            color: color.or(self.color),
            bold: bold.or(self.bold),
            italic: italic.or(self.italic),
            underline: underline.or(self.underline),
            strikethrough: strikethrough.or(self.strikethrough),
            position: position.or(self.position),
            outline: outline.or(self.outline),
            shadow: shadow.or(self.shadow),
            condense: condense.or(self.condense),
            extend: extend.or(self.extend),
            theme_font: theme_font.or(self.theme_font),
            family: family.or(self.family),
            character_set: character_set.or(self.character_set),
        }
    }

    fn without_off(self) -> Self {
        Self {
            // Without them it is the workbook's own font, which isn't known here.
            name: self.name,
            size: self.size,
            color: unless(self.color, &Color::Automatic),
            bold: unless(self.bold, &false),
            italic: unless(self.italic, &false),
            underline: unless(self.underline, &Underline::None),
            strikethrough: unless(self.strikethrough, &false),
            position: unless(self.position, &TextPosition::Baseline),
            outline: unless(self.outline, &false),
            shadow: unless(self.shadow, &false),
            condense: unless(self.condense, &false),
            extend: unless(self.extend, &false),
            theme_font: unless(self.theme_font, &ThemeFont::None),
            family: self.family,
            character_set: self.character_set,
        }
    }
}

impl Borders {
    fn with(&self, change: &Self) -> Self {
        let Self {
            left,
            right,
            top,
            bottom,
            diagonal,
            inner_vertical,
            inner_horizontal,
        } = change;

        Self {
            left: either(left.as_ref(), self.left.as_ref()),
            right: either(right.as_ref(), self.right.as_ref()),
            top: either(top.as_ref(), self.top.as_ref()),
            bottom: either(bottom.as_ref(), self.bottom.as_ref()),
            diagonal: DiagonalBorder {
                line: either(diagonal.line.as_ref(), self.diagonal.line.as_ref()),
                up: diagonal.up.or(self.diagonal.up),
                down: diagonal.down.or(self.diagonal.down),
            },
            inner_vertical: either(inner_vertical.as_ref(), self.inner_vertical.as_ref()),
            inner_horizontal: either(inner_horizontal.as_ref(), self.inner_horizontal.as_ref()),
        }
    }

    fn without_off(self) -> Self {
        Self {
            left: unless(self.left, &Border::None),
            right: unless(self.right, &Border::None),
            top: unless(self.top, &Border::None),
            bottom: unless(self.bottom, &Border::None),
            diagonal: DiagonalBorder {
                line: unless(self.diagonal.line, &Border::None),
                up: unless(self.diagonal.up, &false),
                down: unless(self.diagonal.down, &false),
            },
            // The lines between cells. One cell has none.
            inner_vertical: None,
            inner_horizontal: None,
        }
    }
}

impl Alignment {
    fn with(&self, change: &Self) -> Self {
        let Self {
            horizontal,
            vertical,
            rotation,
            wrap_text,
            shrink_to_fit,
            indent,
            relative_indent,
            justify_last_line,
            reading_order,
        } = change;

        Self {
            horizontal: horizontal.or(self.horizontal),
            vertical: vertical.or(self.vertical),
            rotation: rotation.or(self.rotation),
            wrap_text: wrap_text.or(self.wrap_text),
            shrink_to_fit: shrink_to_fit.or(self.shrink_to_fit),
            indent: indent.or(self.indent),
            relative_indent: relative_indent.or(self.relative_indent),
            justify_last_line: justify_last_line.or(self.justify_last_line),
            reading_order: reading_order.or(self.reading_order),
        }
    }

    fn without_off(self) -> Self {
        Self {
            horizontal: unless(self.horizontal, &HorizontalAlignment::General),
            vertical: unless(self.vertical, &VerticalAlignment::Bottom),
            rotation: self.rotation.filter(|turned| !turned.is_level()),
            wrap_text: unless(self.wrap_text, &false),
            shrink_to_fit: unless(self.shrink_to_fit, &false),
            indent: self.indent.filter(|indent| indent.get() > 0),
            relative_indent: self.relative_indent,
            justify_last_line: unless(self.justify_last_line, &false),
            reading_order: unless(self.reading_order, &ReadingOrder::ByContext),
        }
    }
}

impl TextRotation {
    const fn is_level(self) -> bool {
        matches!(self, Self::Degrees(degrees) if degrees.get() == 0)
    }
}

impl CellProtection {
    fn with(&self, change: &Self) -> Self {
        Self {
            locked: change.locked.or(self.locked),
            formula_hidden: change.formula_hidden.or(self.formula_hidden),
        }
    }

    /// A cell is locked unless its format says otherwise.
    fn without_off(self) -> Self {
        Self {
            locked: unless(self.locked, &true),
            formula_hidden: unless(self.formula_hidden, &false),
        }
    }
}
