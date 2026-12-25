use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::{
    Alignment, Border, Borders, BuiltInFormat, CellProtection, Color, DiagonalBorder, Fill,
    FiniteNumber, Font, FontFamily, FontName, FontSize, FormatCode, Fraction, Gradient,
    GradientShape, GradientStop, GradientStops, HorizontalAlignment, Indent, InnerRectangle,
    LineStyle, NumberFormat, PaletteIndex, Pattern, PatternFill, ReadingOrder, RelativeIndent, Rgb,
    RotationDegrees, Style, TextPosition, TextRotation, ThemeColor, ThemeFont, Tint, Underline,
    VerticalAlignment,
};

use crate::workbook_tests::kept_differently;
use crate::workbook_writer::tests::{cell, inside, open, part, plain_sheet, write};
use crate::{CellFormats, ErrorKind, NewWorkbook, Result, SheetFault, WrittenCell, WrittenValue};

const RED: Color = Color::Rgb {
    color: Rgb {
        red: 255,
        green: 0,
        blue: 10,
    },
    tint: Tint::NONE,
};

fn write_formats(cell_formats: &[Style], used: u32) -> Result<Vec<u8>> {
    let workbook = NewWorkbook {
        sheets: vec![plain_sheet()],
        cell_formats: CellFormats::Listed(cell_formats.to_vec()),
        ..NewWorkbook::default()
    };
    let styled = WrittenCell {
        style: used,
        ..cell("A1", WrittenValue::Number(1.0))
    };
    write(workbook, &[&[styled]])
}

fn assert_read_back(formats: &[Style]) {
    let read = open(write_formats(formats, 0).unwrap());
    assert_eq!(usize_from_u32(read.cell_format_count()), formats.len());
    for (index, format) in (0..).zip(formats) {
        assert_eq!(read.cell_format(index).as_ref(), Some(format), "{index}");
    }
    assert_eq!(kept_differently(read.problems()), []);
}

fn with_font(font: Font) -> Style {
    Style {
        font,
        ..Style::default()
    }
}

fn with_fill(fill: Fill) -> Style {
    Style {
        fill: Some(fill),
        ..Style::default()
    }
}

fn with_alignment(alignment: Alignment) -> Style {
    Style {
        alignment,
        ..Style::default()
    }
}

#[test]
fn every_font_reads_back() {
    let mut fonts = vec![
        Font::default(),
        Font {
            name: FontName::new("A & \"B\""),
            size: FontSize::from_points(10.55),
            color: Some(RED),
            character_set: Some(161),
            ..Font::default()
        },
    ];
    for switch in [Some(true), Some(false)] {
        fonts.push(Font {
            bold: switch,
            outline: switch,
            condense: switch,
            ..Font::default()
        });
        fonts.push(Font {
            italic: switch,
            strikethrough: switch,
            shadow: switch,
            extend: switch,
            ..Font::default()
        });
    }

    let underlines = [
        Underline::None,
        Underline::Single,
        Underline::Double,
        Underline::SingleAccounting,
        Underline::DoubleAccounting,
    ];
    fonts.extend(underlines.map(|underline| Font {
        underline: Some(underline),
        ..Font::default()
    }));
    let positions = [
        TextPosition::Baseline,
        TextPosition::Superscript,
        TextPosition::Subscript,
    ];
    fonts.extend(positions.map(|position| Font {
        position: Some(position),
        ..Font::default()
    }));
    let families = [
        FontFamily::NotApplicable,
        FontFamily::Roman,
        FontFamily::Swiss,
        FontFamily::Modern,
        FontFamily::Script,
        FontFamily::Decorative,
    ];
    fonts.extend(families.map(|family| Font {
        family: Some(family),
        ..Font::default()
    }));
    let theme_fonts = [ThemeFont::None, ThemeFont::Headings, ThemeFont::Body];
    fonts.extend(theme_fonts.map(|theme_font| Font {
        theme_font: Some(theme_font),
        ..Font::default()
    }));

    let formats: Vec<_> = fonts.into_iter().map(with_font).collect();
    assert_read_back(&formats);
}

#[test]
fn every_color_and_tint_reads_back() {
    let theme_colors = [
        ThemeColor::Background1,
        ThemeColor::Text1,
        ThemeColor::Background2,
        ThemeColor::Text2,
        ThemeColor::Accent1,
        ThemeColor::Accent2,
        ThemeColor::Accent3,
        ThemeColor::Accent4,
        ThemeColor::Accent5,
        ThemeColor::Accent6,
        ThemeColor::Hyperlink,
        ThemeColor::FollowedHyperlink,
    ];
    let tint = Tint::from_fraction(-0.25).unwrap();
    let mut colors = vec![Color::Automatic, RED];
    colors.extend(theme_colors.map(|color| Color::Theme { color, tint }));
    colors.push(Color::Indexed {
        color: PaletteIndex::new(64).unwrap(),
        tint,
    });
    colors.extend((-32_767..=32_767).step_by(97).map(|step| Color::Theme {
        color: ThemeColor::Accent1,
        tint: Tint::from_fraction(f64::from(step) / 32_767.0).unwrap(),
    }));

    let formats: Vec<_> = colors
        .into_iter()
        .map(|color| with_fill(Fill::Solid(color)))
        .collect();
    assert_read_back(&formats);
}

#[test]
fn every_pattern_and_gradient_reads_back() {
    let patterns = [
        Pattern::DarkGray,
        Pattern::MediumGray,
        Pattern::LightGray,
        Pattern::Gray125,
        Pattern::Gray0625,
        Pattern::DarkHorizontal,
        Pattern::DarkVertical,
        Pattern::DarkDown,
        Pattern::DarkUp,
        Pattern::DarkGrid,
        Pattern::DarkTrellis,
        Pattern::LightHorizontal,
        Pattern::LightVertical,
        Pattern::LightDown,
        Pattern::LightUp,
        Pattern::LightGrid,
        Pattern::LightTrellis,
    ];
    let mut formats: Vec<_> = patterns
        .into_iter()
        .flat_map(|pattern| {
            let colors = [(None, None), (Some(RED), None), (None, Some(RED))];
            colors.map(|(line, background)| {
                let fill = PatternFill::new(Some(pattern), line, background).unwrap();
                with_fill(Fill::Pattern(fill))
            })
        })
        .collect();

    let fraction = |number| Fraction::new(number).unwrap();
    let stop = |position, color| GradientStop {
        position: fraction(position),
        color,
    };
    let shapes = [
        GradientShape::Linear(FiniteNumber::new(400.5).unwrap()),
        GradientShape::Path(Box::new(InnerRectangle {
            left: fraction(0.25),
            right: fraction(0.75),
            top: fraction(0.0),
            bottom: fraction(1.0),
        })),
    ];
    formats.extend(shapes.map(|shape| {
        let stops = vec![stop(0.0, RED), stop(0.1, Color::Automatic), stop(1.0, RED)];
        with_fill(Fill::Gradient(Box::new(Gradient {
            shape,
            stops: GradientStops::new(stops).unwrap(),
        })))
    }));
    assert_read_back(&formats);
}

#[test]
fn every_border_reads_back() {
    let styles = [
        LineStyle::Hair,
        LineStyle::Thin,
        LineStyle::Medium,
        LineStyle::Thick,
        LineStyle::Double,
        LineStyle::Dotted,
        LineStyle::Dashed,
        LineStyle::DashDot,
        LineStyle::DashDotDot,
        LineStyle::MediumDashed,
        LineStyle::MediumDashDot,
        LineStyle::MediumDashDotDot,
        LineStyle::SlantDashDot,
    ];
    let line = |style, color| Some(Border::Line { style, color });
    let formats = styles.map(|style| Style {
        borders: Borders {
            left: line(style, RED),
            right: line(LineStyle::Thin, Color::Automatic),
            top: None,
            bottom: line(style, RED),
            diagonal: DiagonalBorder {
                line: line(style, RED),
                up: Some(true),
                down: Some(false),
            },
            inner_vertical: line(style, RED),
            inner_horizontal: line(style, Color::Automatic),
        },
        ..Style::default()
    });
    assert_read_back(&formats);
}

#[test]
fn every_alignment_number_format_and_protection_reads_back() {
    let horizontal = [
        HorizontalAlignment::General,
        HorizontalAlignment::Left,
        HorizontalAlignment::Center,
        HorizontalAlignment::Right,
        HorizontalAlignment::Fill,
        HorizontalAlignment::Justify,
        HorizontalAlignment::CenterAcrossSelection,
        HorizontalAlignment::Distributed,
    ];
    let vertical = [
        VerticalAlignment::Top,
        VerticalAlignment::Center,
        VerticalAlignment::Bottom,
        VerticalAlignment::Justify,
        VerticalAlignment::Distributed,
    ];
    let orders = [
        ReadingOrder::ByContext,
        ReadingOrder::LeftToRight,
        ReadingOrder::RightToLeft,
    ];
    let mut alignments = Vec::new();
    alignments.extend(horizontal.map(|word| Alignment {
        horizontal: Some(word),
        indent: Indent::new(250),
        ..Alignment::default()
    }));
    alignments.extend(vertical.map(|word| Alignment {
        vertical: Some(word),
        wrap_text: Some(true),
        shrink_to_fit: Some(false),
        ..Alignment::default()
    }));
    alignments.extend(orders.map(|order| Alignment {
        reading_order: Some(order),
        relative_indent: RelativeIndent::new(-15),
        justify_last_line: Some(true),
        ..Alignment::default()
    }));
    let degrees =
        (-90..=90).map(|angle| TextRotation::Degrees(RotationDegrees::new(angle).unwrap()));
    let rotations = degrees.chain([TextRotation::Stacked, TextRotation::ByContext]);
    alignments.extend(rotations.map(|rotation| Alignment {
        rotation: Some(rotation),
        ..Alignment::default()
    }));

    let mut formats: Vec<_> = alignments.into_iter().map(with_alignment).collect();
    let codes = ["0.0\" kg\"", "[<1]\"<\"0;0", "0\n0"]
        .map(|code| NumberFormat::Code(FormatCode::new(code).unwrap()));
    let built_in = NumberFormat::BuiltIn(BuiltInFormat::new(14).unwrap());
    formats.extend(codes.into_iter().chain([built_in]).map(|format| Style {
        number_format: Some(format),
        protection: CellProtection {
            locked: Some(false),
            formula_hidden: Some(true),
        },
        ..Style::default()
    }));
    assert_read_back(&formats);
}

#[test]
fn equal_parts_are_written_once() {
    let bold = with_font(Font {
        bold: Some(true),
        ..Font::default()
    });
    let formats = [Style::default(), bold.clone(), Style::default(), bold];

    let xml = part(&write_formats(&formats, 3).unwrap(), "xl/styles.xml");

    assert_eq!(
        inside(&xml, "fonts"),
        "<fonts count=\"2\"><font/><font><b/></font></fonts>"
    );
    assert!(xml.contains("<cellXfs count=\"4\">"));
}

/// Excel opens no such workbook.
#[test]
fn a_format_that_is_not_in_the_list_is_refused() {
    for (formats, used) in [(&[][..], 1), (&[Style::default(), Style::default()][..], 2)] {
        let fault = write_formats(formats, used).unwrap_err();
        assert_eq!(fault.kind(), ErrorKind::Sheet(SheetFault::Style));
    }

    let too_many = vec![Style::default(); 65_491];
    let fault = write_formats(&too_many, 0).unwrap_err();
    assert_eq!(fault.kind(), ErrorKind::Sheet(SheetFault::TooManyStyles));
}
