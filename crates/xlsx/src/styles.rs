//! The styles part: the fonts, fills, borders and number formats of a
//! workbook, and the records that put them together. A cell, a row or a column
//! names a [`CellFormat`] of [`Stylesheet::cell_formats`] by its place there.
//!
//! Colours stay as the file gives them, by theme, index or value, so a theme
//! colour is still one after a round trip.

use crate::error::Result;
use crate::io::Input;
use crate::limits::Limits;
use crate::number::NumberText;
use crate::record::{read_root, Namespaces, RawElement, Valued};
use crate::schema::XML_DECLARATION;
use crate::xml::markup::Markup;
use crate::xml::reader::XmlReader;

record! {
    /// A colour: one of `rgb`, `theme`, `indexed` and `auto`, lightened or darkened by `tint`.
    pub struct Color {
        attributes {
            auto: bool = "auto",
            indexed: u32 = "indexed",
            /// Alpha, red, green and blue as eight hexadecimal digits.
            rgb: String = "rgb",
            /// The place of a colour in the theme's scheme.
            theme: u32 = "theme",
            /// -1 for black to 1 for white.
            tint: f64 = "tint",
        }
    }
}

record! {
    /// A number format of the workbook's own; the ids below 164 are built in.
    pub struct NumberFormat {
        attributes {
            id: u32 = "numFmtId",
            code: String = "formatCode",
        }
    }
}

record! {
    /// A font, or the runs' properties of rich text.
    pub struct Font {
        children {
            bold: Option<Valued<bool>> = "b",
            italic: Option<Valued<bool>> = "i",
            strikethrough: Option<Valued<bool>> = "strike",
            condense: Option<Valued<bool>> = "condense",
            extend: Option<Valued<bool>> = "extend",
            outline: Option<Valued<bool>> = "outline",
            shadow: Option<Valued<bool>> = "shadow",
            /// `single` when the element has no value.
            underline: Option<Valued<String>> = "u",
            /// `superscript` or `subscript`.
            vertical_align: Option<Valued<String>> = "vertAlign",
            /// In points.
            size: Option<Valued<f64>> = "sz",
            color: Option<Color> = "color",
            name: Option<Valued<String>> = "name",
            family: Option<Valued<u32>> = "family",
            charset: Option<Valued<u32>> = "charset",
            /// `major` or `minor`: the theme's font this one follows.
            scheme: Option<Valued<String>> = "scheme",
        }
    }
}

record! {
    /// A pattern in one colour over another; a solid fill is all `foreground`.
    pub struct PatternFill {
        attributes {
            kind: String = "patternType",
        }
        children {
            foreground: Option<Color> = "fgColor",
            background: Option<Color> = "bgColor",
        }
    }
}

record! {
    /// One colour of a gradient.
    pub struct GradientStop {
        attributes {
            /// 0 at the gradient's start to 1 at its end.
            position: f64 = "position",
        }
        children {
            color: Option<Color> = "color",
        }
    }
}

record! {
    /// A gradient along a line, or outward from a rectangle when `kind` is `path`.
    pub struct GradientFill {
        attributes {
            kind: String = "type",
            degree: f64 = "degree",
            left: f64 = "left",
            right: f64 = "right",
            top: f64 = "top",
            bottom: f64 = "bottom",
        }
        children {
            stops: Vec<GradientStop> = "stop",
        }
    }
}

record! {
    /// A fill: a pattern or a gradient.
    pub struct Fill {
        children {
            pattern: Option<PatternFill> = "patternFill",
            gradient: Option<GradientFill> = "gradientFill",
        }
    }
}

record! {
    /// One side of a border.
    pub struct BorderLine {
        attributes {
            /// The line, such as `thin` or `mediumDashDot`; none without it.
            style: String = "style",
        }
        children {
            color: Option<Color> = "color",
        }
    }
}

record! {
    /// The lines around a cell and across it.
    pub struct Border {
        attributes {
            diagonal_up: bool = "diagonalUp",
            diagonal_down: bool = "diagonalDown",
            outline: bool = "outline",
        }
        children {
            start: Option<BorderLine> = "start",
            end: Option<BorderLine> = "end",
            left: Option<BorderLine> = "left",
            right: Option<BorderLine> = "right",
            top: Option<BorderLine> = "top",
            bottom: Option<BorderLine> = "bottom",
            diagonal: Option<BorderLine> = "diagonal",
            /// The lines between the cells of a range, in a differential format.
            vertical: Option<BorderLine> = "vertical",
            horizontal: Option<BorderLine> = "horizontal",
        }
    }
}

record! {
    /// How a cell's content sits in the cell.
    pub struct Alignment {
        attributes {
            horizontal: String = "horizontal",
            vertical: String = "vertical",
            /// 0 to 90 degrees up, 91 to 180 for 1 to 90 degrees down, 255 for stacked letters.
            text_rotation: u32 = "textRotation",
            wrap_text: bool = "wrapText",
            indent: u32 = "indent",
            relative_indent: String = "relativeIndent",
            justify_last_line: bool = "justifyLastLine",
            shrink_to_fit: bool = "shrinkToFit",
            /// 0 by context, 1 left to right, 2 right to left.
            reading_order: u32 = "readingOrder",
        }
    }
}

record! {
    /// What a protected sheet does with a cell.
    pub struct CellProtection {
        attributes {
            locked: bool = "locked",
            hidden: bool = "hidden",
        }
    }
}

record! {
    /// A format of a cell, or of a named style: the places of its number
    /// format, font, fill and border in their lists. The `apply` flags say
    /// which of them differ from the named style's on purpose.
    pub struct CellFormat {
        attributes {
            number_format: u32 = "numFmtId",
            font: u32 = "fontId",
            fill: u32 = "fillId",
            border: u32 = "borderId",
            /// The place of the named style's format in [`Stylesheet::style_formats`].
            style_format: u32 = "xfId",
            /// Whether the text was typed after an apostrophe.
            quote_prefix: bool = "quotePrefix",
            pivot_button: bool = "pivotButton",
            apply_number_format: bool = "applyNumberFormat",
            apply_font: bool = "applyFont",
            apply_fill: bool = "applyFill",
            apply_border: bool = "applyBorder",
            apply_alignment: bool = "applyAlignment",
            apply_protection: bool = "applyProtection",
        }
        children {
            alignment: Option<Alignment> = "alignment",
            protection: Option<CellProtection> = "protection",
            extension: Option<RawElement> = "extLst",
        }
    }
}

record! {
    /// A named style, such as Normal, Good or Heading 1.
    pub struct NamedStyle {
        attributes {
            name: String = "name",
            /// The place of the style's format in [`Stylesheet::style_formats`].
            style_format: u32 = "xfId",
            builtin: u32 = "builtinId",
            /// The outline level of a `RowLevel` or `ColLevel` style.
            level: u32 = "iLevel",
            hidden: bool = "hidden",
            /// Whether the user changed a built-in style.
            custom_builtin: bool = "customBuiltin",
        }
        children {
            extension: Option<RawElement> = "extLst",
        }
    }
}

record! {
    /// What a conditional format, a table style or a filter changes of a
    /// cell's format; what is absent stays the cell's.
    pub struct DifferentialFormat {
        children {
            font: Option<Font> = "font",
            number_format: Option<NumberFormat> = "numFmt",
            fill: Option<Fill> = "fill",
            alignment: Option<Alignment> = "alignment",
            border: Option<Border> = "border",
            protection: Option<CellProtection> = "protection",
            extension: Option<RawElement> = "extLst",
        }
    }
}

record! {
    /// The format of one region of a table style.
    pub struct TableStyleElement {
        attributes {
            /// The region, such as `headerRow` or `secondRowStripe`.
            kind: String = "type",
            /// The rows or columns of one stripe.
            size: u32 = "size",
            differential: u32 = "dxfId",
        }
    }
}

record! {
    /// A table or pivot table style of the workbook's own.
    pub struct TableStyle {
        attributes {
            name: String = "name",
            pivot: bool = "pivot",
            table: bool = "table",
            count: u32 = "count",
        }
        children {
            elements: Vec<TableStyleElement> = "tableStyleElement",
        }
    }
}

record! {
    /// The workbook's own table styles and the ones new tables get.
    pub struct TableStyles {
        attributes {
            count: u32 = "count",
            default_table: String = "defaultTableStyle",
            default_pivot: String = "defaultPivotStyle",
        }
        children {
            styles: Vec<TableStyle> = "tableStyle",
        }
    }
}

record! {
    /// The palette `indexed` colours come from, when it is not Excel's, and
    /// the colours the user picked last.
    pub struct Palette {
        children {
            indexed: Vec<Color> = "indexedColors" > "rgbColor",
            recent: Vec<Color> = "mruColors" > "color",
        }
    }
}

record! {
    /// The styles part.
    pub struct Stylesheet {
        children {
            number_formats: Vec<NumberFormat> = "numFmts" > "numFmt",
            fonts: Vec<Font> = "fonts" > "font",
            fills: Vec<Fill> = "fills" > "fill",
            borders: Vec<Border> = "borders" > "border",
            /// The formats of the named styles.
            style_formats: Vec<CellFormat> = "cellStyleXfs" > "xf",
            /// The formats cells, rows and columns name by place.
            cell_formats: Vec<CellFormat> = "cellXfs" > "xf",
            named_styles: Vec<NamedStyle> = "cellStyles" > "cellStyle",
            differentials: Vec<DifferentialFormat> = "dxfs" > "dxf",
            table_styles: Option<TableStyles> = "tableStyles",
            palette: Option<Palette> = "colors",
            extension: Option<RawElement> = "extLst",
        }
    }
}

/// The styles part with the prefixes its extensions use.
#[derive(Debug, Clone, Default)]
pub struct StylesPart {
    pub namespaces: Namespaces,
    pub sheet: Stylesheet,
}

impl StylesPart {
    /// Reads the styles part `input` holds; `part` names it in errors.
    pub fn read<I: Input>(input: I, part: &str, limits: &Limits) -> Result<Self> {
        let mut xml = XmlReader::new(input, part, limits);
        let mut sheet = Stylesheet::default();
        let namespaces =
            read_root("styleSheet", &mut sheet, &mut xml).map_err(|error| xml.locate(error))?;
        Ok(Self { namespaces, sheet })
    }

    /// The part's XML.
    pub(crate) fn write(&self, number_text: NumberText) -> Result<Vec<u8>> {
        let mut markup = Markup::new(XML_DECLARATION, number_text);
        self.namespaces.push_root("styleSheet", &mut markup)?;
        self.sheet.push_fields(&mut markup)?;
        markup.end("styleSheet");
        Ok(markup.finish())
    }
}
