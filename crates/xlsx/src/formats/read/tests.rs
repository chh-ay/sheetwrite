use std::io::Cursor;

use sheetwrite_document::problem::ProblemCode;
use sheetwrite_document::record::FiniteNumber;
use sheetwrite_document::style::Alignment;
use sheetwrite_document::style::Border;
use sheetwrite_document::style::Borders;
use sheetwrite_document::style::BuiltInFormat;
use sheetwrite_document::style::CellProtection;
use sheetwrite_document::style::Color;
use sheetwrite_document::style::DiagonalBorder;
use sheetwrite_document::style::Fill;
use sheetwrite_document::style::Font;
use sheetwrite_document::style::FontFamily;
use sheetwrite_document::style::FontName;
use sheetwrite_document::style::FontSize;
use sheetwrite_document::style::FormatCode;
use sheetwrite_document::style::Fraction;
use sheetwrite_document::style::Gradient;
use sheetwrite_document::style::GradientShape;
use sheetwrite_document::style::GradientStop;
use sheetwrite_document::style::GradientStops;
use sheetwrite_document::style::HorizontalAlignment;
use sheetwrite_document::style::Indent;
use sheetwrite_document::style::InnerRectangle;
use sheetwrite_document::style::LineStyle;
use sheetwrite_document::style::NumberFormat;
use sheetwrite_document::style::PaletteIndex;
use sheetwrite_document::style::Pattern;
use sheetwrite_document::style::PatternFill;
use sheetwrite_document::style::RelativeIndent;
use sheetwrite_document::style::Rgb;
use sheetwrite_document::style::RotationDegrees;
use sheetwrite_document::style::Style;
use sheetwrite_document::style::TextPosition;
use sheetwrite_document::style::TextRotation;
use sheetwrite_document::style::ThemeColor;
use sheetwrite_document::style::ThemeFont;
use sheetwrite_document::style::Tint;
use sheetwrite_document::style::Underline;
use sheetwrite_document::style::VerticalAlignment;

use crate::error::ErrorKind;
use crate::error::Limits;
use crate::error::Result;
use crate::error::SheetFault;
use crate::workbook::tests::kept_differently;
use crate::workbook::tests::write_styled_workbook;
use crate::workbook::tests::ONE_SHEET;
use crate::workbook::WorkbookReader;

const RED: Rgb = Rgb {
    red: 255,
    green: 0,
    blue: 0,
};
const BLUE: Rgb = Rgb {
    red: 0,
    green: 0,
    blue: 255,
};

type MemoryWorkbook = WorkbookReader<Cursor<Vec<u8>>>;

fn open(styles: &str) -> Result<MemoryWorkbook> {
    let file = write_styled_workbook(ONE_SHEET, "", styles, "");
    WorkbookReader::open(Cursor::new(file), &Limits::default())
}

fn problems(workbook: &MemoryWorkbook) -> Vec<ProblemCode> {
    kept_differently(workbook.problems())
}

const fn plain(color: Rgb) -> Color {
    Color::Rgb {
        color,
        tint: Tint::NONE,
    }
}

const fn theme(color: ThemeColor) -> Color {
    Color::Theme {
        color,
        tint: Tint::NONE,
    }
}

/// The format of a cell whose font has this colour, and no problem.
fn font_color(color: &str, rest: &str) -> Option<Color> {
    let styles = format!("<fonts><font>{color}</font></fonts><cellXfs><xf/></cellXfs>{rest}");
    open(&styles).unwrap().cell_format(0).unwrap().font.color
}

fn full_format() -> Style {
    let font = Font {
        name: FontName::new("A & B"),
        size: FontSize::from_points(10.5),
        color: Some(Color::Theme {
            color: ThemeColor::Accent1,
            tint: Tint::from_fraction(-0.25).unwrap(),
        }),
        bold: Some(true),
        italic: Some(false),
        underline: Some(Underline::Single),
        strikethrough: Some(true),
        position: Some(TextPosition::Subscript),
        theme_font: Some(ThemeFont::Body),
        family: Some(FontFamily::Swiss),
        character_set: Some(161),
        ..Font::default()
    };

    let palette_red = Color::Indexed {
        color: PaletteIndex::new(10).unwrap(),
        tint: Tint::NONE,
    };

    let line = |style, color| Some(Border::Line { style, color });
    let borders = Borders {
        left: line(LineStyle::Thin, Color::Automatic),
        diagonal: DiagonalBorder {
            line: line(LineStyle::Double, plain(RED)),
            up: Some(true),
            down: None,
        },
        ..Borders::default()
    };

    Style {
        number_format: FormatCode::new("0.0\" kg\"").map(NumberFormat::Code),
        font,
        fill: PatternFill::new(Some(Pattern::DarkUp), None, Some(palette_red)).map(Fill::Pattern),
        borders,
        alignment: Alignment {
            horizontal: Some(HorizontalAlignment::CenterAcrossSelection),
            vertical: Some(VerticalAlignment::Top),
            rotation: RotationDegrees::new(-45).map(TextRotation::Degrees),
            wrap_text: Some(true),
            indent: Indent::new(3),
            ..Alignment::default()
        },
        protection: CellProtection {
            locked: Some(false),
            formula_hidden: Some(true),
        },
    }
}

#[test]
fn reads_every_part_of_a_format() {
    let workbook = open(
        "<numFmts><numFmt numFmtId=\"164\" formatCode=\"0.0&quot; kg&quot;\"/></numFmts>\
         <fonts><font/><font><b/><i val=\"0\"/><strike val=\"true\"/><u/><vertAlign val=\"subscript\"/>\
         <sz val=\"10.5\"/><color theme=\"4\" tint=\"-0.25\"/><name val=\"A &amp; B\"/><family val=\"2\"/>\
         <charset val=\"161\"/><scheme val=\"minor\"/></font></fonts>\
         <fills><fill><patternFill patternType=\"none\"/></fill>\
         <fill/><fill><patternFill patternType=\"darkUp\"><bgColor indexed=\"10\"/></patternFill></fill></fills>\
         <borders><border><left/></border><border diagonalUp=\"1\"><left style=\"thin\"/>\
         <right style=\"none\"/><diagonal style=\"double\"><color rgb=\"FFFF0000\"/></diagonal></border></borders>\
         <cellStyleXfs><xf fontId=\"1\"/></cellStyleXfs>\
         <cellXfs><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
         <xf numFmtId=\"164\" fontId=\"1\" fillId=\"2\" borderId=\"1\" applyFont=\"0\" applyFill=\"0\">\
         <alignment horizontal=\"centerContinuous\" vertical=\"top\" textRotation=\"135\" wrapText=\"1\" indent=\"3\"/>\
         <protection locked=\"0\" hidden=\"1\"/></xf><xf numFmtId=\"14\"/><xf numFmtId=\"999\"/></cellXfs>",
    )
    .unwrap();

    assert_eq!(workbook.cell_format_count(), 4);
    assert_eq!(workbook.cell_format(0), Some(Style::default()));

    assert_eq!(workbook.cell_format(1), Some(full_format()));

    let date = workbook.cell_format(2).unwrap().number_format;
    assert_eq!(date, BuiltInFormat::new(14).map(NumberFormat::BuiltIn));
    assert_eq!(workbook.cell_format(3), Some(Style::default()));
    assert_eq!(workbook.cell_format(4), None);
    // The file has no number format 999.
    assert_eq!(problems(&workbook), [ProblemCode::UnknownFormat]);
}

/// What Excel 16 kept of each.
#[test]
fn takes_the_colour_that_excel_takes() {
    for (written, color) in [
        (
            "<color rgb=\"FFFF0000\" theme=\"4\"/>",
            theme(ThemeColor::Accent1),
        ),
        (
            "<color theme=\"4\" indexed=\"12\"/>",
            theme(ThemeColor::Accent1),
        ),
        ("<color rgb=\"FFFF0000\" indexed=\"12\"/>", plain(RED)),
        ("<color auto=\"1\" rgb=\"FFFF0000\"/>", plain(RED)),
        ("<color rgb=\"00FF0000\"/>", plain(RED)),
        ("<color theme=\"0\"/>", theme(ThemeColor::Background1)),
        ("<color theme=\"1\"/>", theme(ThemeColor::Text1)),
        ("<color auto=\"1\"/>", Color::Automatic),
    ] {
        assert_eq!(font_color(written, ""), Some(color), "{written}");
    }
}

#[test]
fn a_workbook_can_have_its_own_palette() {
    let palette = "<colors><indexedColors><rgbColor rgb=\"00000000\"/><rgbColor rgb=\"000000FF\"/>\
                   </indexedColors></colors>";

    assert_eq!(
        font_color("<color indexed=\"1\"/>", palette),
        Some(plain(BLUE))
    );

    let beyond = Color::Indexed {
        color: PaletteIndex::new(64).unwrap(),
        tint: Tint::NONE,
    };
    assert_eq!(font_color("<color indexed=\"64\"/>", palette), Some(beyond));
}

/// A format of the file goes before Excel's own with the same number. Some programs list General
/// there.
#[test]
fn a_file_can_redefine_a_built_in_number_format() {
    let workbook = open(
        "<numFmts><numFmt numFmtId=\"14\" formatCode=\"0.0000\"/>\
         <numFmt numFmtId=\"164\" formatCode=\"General\"/></numFmts>\
         <cellXfs><xf numFmtId=\"14\"/><xf numFmtId=\"164\"/></cellXfs>\
         <dxfs><dxf><numFmt numFmtId=\"164\" formatCode=\"General\"/></dxf></dxfs>",
    )
    .unwrap();

    let format = workbook.cell_format(0).unwrap().number_format;
    assert_eq!(format, FormatCode::new("0.0000").map(NumberFormat::Code));
    assert_eq!(workbook.cell_format(1), Some(Style::default()));

    let change = workbook.format_changes()[0].number_format.clone();
    assert_eq!(change, Some(NumberFormat::BuiltIn(BuiltInFormat::GENERAL)));
}

/// Excel shows `bgColor` for a solid fill here, and `fgColor` in a cell.
#[test]
fn a_change_reads_its_fill_differently_from_a_cell() {
    let red_on_blue = "<fgColor rgb=\"FFFF0000\"/><bgColor rgb=\"FF0000FF\"/>";
    let only_red = "<fgColor rgb=\"FFFF0000\"/>";
    let only_blue = "<bgColor rgb=\"FF0000FF\"/>";

    for (pattern, colors, in_cell, in_change) in [
        (
            " patternType=\"solid\"",
            red_on_blue,
            Some(Fill::Solid(plain(RED))),
            Some(Fill::Solid(plain(BLUE))),
        ),
        (
            " patternType=\"solid\"",
            only_red,
            Some(Fill::Solid(plain(RED))),
            Some(Fill::Solid(Color::Automatic)),
        ),
        (
            "",
            only_blue,
            None,
            PatternFill::new(None, None, Some(plain(BLUE))).map(Fill::Pattern),
        ),
        (" patternType=\"none\"", only_blue, None, Some(Fill::None)),
    ] {
        let fill = format!("<fill><patternFill{pattern}>{colors}</patternFill></fill>");
        let workbook = open(&format!(
            "<fills><fill/><fill/>{fill}</fills><cellXfs><xf fillId=\"2\"/></cellXfs>\
             <dxfs><dxf>{fill}</dxf></dxfs>"
        ))
        .unwrap();

        assert_eq!(workbook.cell_format(0).unwrap().fill, in_cell, "{fill}");
        assert_eq!(workbook.format_changes()[0].fill, in_change, "{fill}");
    }
}

#[test]
fn a_change_can_turn_things_off() {
    let workbook = open(
        "<dxfs><dxf><font><b val=\"0\"/></font><numFmt numFmtId=\"14\" formatCode=\"0.00\"/>\
         <alignment relativeIndent=\"-2\"/><border><left/><vertical style=\"hair\"/></border>\
         <protection locked=\"1\"/></dxf><dxf/></dxfs>",
    )
    .unwrap();

    let change = Style {
        number_format: FormatCode::new("0.00").map(NumberFormat::Code),
        font: Font {
            bold: Some(false),
            ..Font::default()
        },
        borders: Borders {
            left: Some(Border::None),
            inner_vertical: Some(Border::Line {
                style: LineStyle::Hair,
                color: Color::Automatic,
            }),
            ..Borders::default()
        },
        alignment: Alignment {
            relative_indent: RelativeIndent::new(-2),
            ..Alignment::default()
        },
        protection: CellProtection {
            locked: Some(true),
            formula_hidden: None,
        },
        ..Style::default()
    };
    assert_eq!(workbook.format_changes(), [change, Style::default()]);
}

/// `Border::None` would take the cell's own line away.
#[test]
fn a_line_of_an_unknown_style_changes_nothing() {
    let workbook = open(
        "<dxfs><dxf><border><left style=\"wavy\"/><right style=\"none\"/></border></dxf></dxfs>",
    )
    .unwrap();

    let borders = Borders {
        right: Some(Border::None),
        ..Borders::default()
    };
    assert_eq!(workbook.format_changes()[0].borders, borders);
    assert_eq!(problems(&workbook), [ProblemCode::UnknownFormat]);
}

/// Recorded in Excel with red fills there.
#[test]
fn the_first_two_fills_of_a_file_are_nothing_and_gray_dots() {
    let red =
        "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFFF0000\"/></patternFill></fill>";
    let workbook = open(&format!(
        "<fills>{red}{red}{red}</fills>\
         <cellXfs><xf fillId=\"1\"/><xf fillId=\"2\"/><xf fillId=\"0\"/></cellXfs>"
    ))
    .unwrap();

    let gray = PatternFill::new(Some(Pattern::Gray125), None, None).map(Fill::Pattern);
    assert_eq!(workbook.cell_format(0).unwrap().fill, gray);
    let solid = Some(Fill::Solid(plain(RED)));
    assert_eq!(workbook.cell_format(1).unwrap().fill, solid);
    assert_eq!(workbook.cell_format(2).unwrap().fill, None);
}

#[test]
fn reads_gradients() {
    let workbook = open(
        "<fills><fill/><fill/><fill><gradientFill degree=\"45\"><stop position=\"0\"><color theme=\"0\"/></stop>\
         <stop position=\"1\"><color rgb=\"FFFF0000\"/></stop></gradientFill></fill>\
         <fill><gradientFill type=\"path\" left=\"0.5\" right=\"0.5\"><stop position=\"0.25\">\
         <color auto=\"1\"/></stop></gradientFill></fill></fills>\
         <cellXfs><xf fillId=\"2\"/><xf fillId=\"3\"/></cellXfs>",
    )
    .unwrap();

    let at = |position| Fraction::new(position).unwrap();
    let stop = |position, color| GradientStop {
        position: at(position),
        color,
    };
    let gradient = |shape, colors| {
        let stops = GradientStops::new(colors).unwrap();
        Some(Fill::Gradient(Box::new(Gradient { shape, stops })))
    };

    let linear = gradient(
        GradientShape::Linear(FiniteNumber::new(45.0).unwrap()),
        vec![
            stop(0.0, theme(ThemeColor::Background1)),
            stop(1.0, plain(RED)),
        ],
    );
    let path = gradient(
        GradientShape::Path(Box::new(InnerRectangle {
            left: at(0.5),
            right: at(0.5),
            top: at(0.0),
            bottom: at(0.0),
        })),
        vec![stop(0.25, Color::Automatic)],
    );

    assert_eq!(workbook.cell_format(0).unwrap().fill, linear);
    assert_eq!(workbook.cell_format(1).unwrap().fill, path);
}

#[test]
fn reports_what_a_format_cannot_keep() {
    let cases = [
        (
            "<fonts><font><sz val=\"0.5\"/></font></fonts>",
            ProblemCode::UnknownFormat,
        ),
        (
            "<fonts><font><color theme=\"12\"/></font></fonts>",
            ProblemCode::UnknownFormat,
        ),
        (
            "<fills><fill><patternFill patternType=\"plaid\"/></fill></fills>",
            ProblemCode::UnknownFormat,
        ),
        (
            "<cellXfs><xf xfId=\"3\"/></cellXfs>",
            ProblemCode::NamedStyle,
        ),
        (
            "<cellXfs><xf quotePrefix=\"1\"/></cellXfs>",
            ProblemCode::Apostrophe,
        ),
    ];

    for (styles, problem) in cases {
        assert_eq!(problems(&open(styles).unwrap()), [problem], "{styles}");
    }
}

/// Excel doesn't open the first of these.
#[test]
fn refuses_formats_that_lead_nowhere_or_never_end() {
    let too_many = format!("<fonts>{}</fonts>", "<font/>".repeat(65_537));

    for (styles, fault) in [
        ("<cellXfs><xf fontId=\"9\"/></cellXfs>", SheetFault::Style),
        ("<cellXfs><xf fillId=\"x\"/></cellXfs>", SheetFault::Style),
        (too_many.as_str(), SheetFault::TooManyStyles),
    ] {
        let error = open(styles).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Sheet(fault));
        assert_eq!(error.part(), Some("xl/styles.xml"));
    }
}
