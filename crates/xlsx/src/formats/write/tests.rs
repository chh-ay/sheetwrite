use sheetwrite_base::number::number_conversion::usize_from_u32;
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
use sheetwrite_document::style::ReadingOrder;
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
use crate::error::Result;
use crate::error::SheetFault;
use crate::formats::NewFormats;
use crate::sheet::WrittenCell;
use crate::sheet::WrittenValue;
use crate::workbook::tests::kept_differently;
use crate::workbook::workbook_writer::tests::cell;
use crate::workbook::workbook_writer::tests::inside;
use crate::workbook::workbook_writer::tests::open;
use crate::workbook::workbook_writer::tests::part;
use crate::workbook::workbook_writer::tests::plain_sheet;
use crate::workbook::workbook_writer::tests::shown;
use crate::workbook::workbook_writer::tests::write;
use crate::workbook::NewWorkbook;

const RED: Color = Color::Rgb {
    color: Rgb {
        red: 255,
        green: 0,
        blue: 10,
    },
    tint: Tint::NONE,
};

fn write_formats(formats: NewFormats, used: u32) -> Result<Vec<u8>> {
    let workbook = NewWorkbook {
        sheets: vec![plain_sheet()],
        formats,
        ..NewWorkbook::default()
    };
    let styled = WrittenCell {
        style: used,
        ..cell("A1", WrittenValue::Number(1.0))
    };
    write(workbook, &[&[styled]])
}

/// Each as the format of a cell, and as a change of one.
fn assert_read_back(formats: &[Style]) {
    let mut new = NewFormats::default();
    let placed: Vec<_> = formats
        .iter()
        .map(|format| (new.place_of(format.clone()), new.place_of_change(format)))
        .collect();

    let read = open(write_formats(new, 0).unwrap());
    for ((place, change), format) in placed.into_iter().zip(formats) {
        assert_eq!(
            read.cell_format(place),
            Some(shown(format, &Style::default()))
        );
        assert_eq!(&read.format_changes()[usize_from_u32(change)], format);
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
    formats.extend(codes.into_iter().map(|format| Style {
        number_format: Some(format),
        protection: CellProtection {
            locked: Some(false),
            formula_hidden: Some(true),
        },
        ..Style::default()
    }));
    assert_read_back(&formats);
}

/// The number of a built-in format, unless Excel would take its currency from the computer.
#[test]
fn a_number_format_has_excels_number_if_there_is_one() {
    let mut formats = NewFormats::default();
    let mut id_of = |format| formats.number_format_id(&format);
    let built_in = |number| NumberFormat::BuiltIn(BuiltInFormat::new(number).unwrap());
    let code = |text| NumberFormat::Code(FormatCode::new(text).unwrap());

    assert_eq!(id_of(built_in(14)), 14);
    assert_eq!(id_of(code("0.00")), 2);
    assert_eq!(id_of(code("0.000")), 164);
    assert_eq!(id_of(built_in(44)), 165);
    assert_eq!(id_of(code("0.000")), 164);
}

/// Recorded: with 207, Excel doesn't open the file.
#[test]
fn past_excels_206_number_formats_a_value_gets_a_similar_one() {
    let own = |code: &str| FormatCode::new(code).map(NumberFormat::Code).unwrap();
    let mut formats = NewFormats::default();
    for number in 0..206 {
        let id = formats.number_format_id(&own(&format!("0\"{number}\"")));
        assert_eq!(id, 164 + number);
    }

    let more = ["yyyy", "h:mm\"!\"", "0.0%\"!\"", "0.0\"!\"", "yyyy"];
    let ids = more.map(|code| formats.number_format_id(&own(code)));
    assert_eq!(ids, [14, 21, 10, 4, 14]);
    assert_eq!(formats.number_format_id(&own("0\"205\"")), 369);
    let [problem] = formats.problems().as_slice() else {
        panic!("one problem for all of them")
    };
    assert_eq!(
        (problem.code, problem.count),
        (ProblemCode::SimplifiedFormat, 4)
    );
    assert!(problem.message.contains("from yyyy on"));

    let change = Style {
        number_format: Some(own("mmmm")),
        ..Style::default()
    };
    formats.place_of_change(&change);
    let xml = part(&write_formats(formats, 0).unwrap(), "xl/styles.xml");
    assert!(xml.contains("<numFmts count=\"206\">"));
    assert!(inside(&xml, "dxfs").contains("<numFmt numFmtId=\"14\""));
}

#[test]
fn a_change_can_turn_something_off() {
    let changes = [
        with_fill(Fill::None),
        with_fill(Fill::Pattern(
            PatternFill::new(None, None, Some(RED)).unwrap(),
        )),
        Style {
            borders: Borders {
                top: Some(Border::None),
                ..Borders::default()
            },
            protection: CellProtection {
                locked: Some(true),
                formula_hidden: Some(false),
            },
            ..Style::default()
        },
    ];
    let mut formats = NewFormats::default();
    assert_eq!(
        [0, 1, 2],
        changes
            .each_ref()
            .map(|change| formats.place_of_change(change))
    );

    let read = open(write_formats(formats, 0).unwrap());
    assert_eq!(read.format_changes(), changes);
}

#[test]
fn equal_parts_are_written_once() {
    let bold = with_font(Font {
        bold: Some(true),
        ..Font::default()
    });
    let mut formats = NewFormats::default();
    let places = [Style::default(), bold.clone(), Style::default(), bold]
        .map(|format| formats.place_of(format));
    assert_eq!(places, [0, 1, 0, 1]);

    let xml = part(&write_formats(formats, 1).unwrap(), "xl/styles.xml");

    let font = "<sz val=\"11\"/><name val=\"Calibri\"/></font>";
    assert_eq!(
        inside(&xml, "fonts"),
        format!("<fonts count=\"2\"><font>{font}<font><b/>{font}</fonts>")
    );
    assert!(xml.contains("<cellXfs count=\"2\">"));
}

/// Excel opens no such workbook.
#[test]
fn a_format_that_is_not_in_the_list_is_refused() {
    let fault = write_formats(NewFormats::default(), 1).unwrap_err();
    assert_eq!(fault.kind(), ErrorKind::Sheet(SheetFault::Style));
}

/// With more, Excel wants to repair the file and takes all formats out.
#[test]
fn past_excels_limit_a_cell_keeps_its_number_format_and_protection() {
    let colored = |number: u32| {
        let [_, red, green, blue] = number.to_be_bytes();
        let color = Rgb { red, green, blue };
        with_fill(Fill::Solid(Color::Rgb {
            color,
            tint: Tint::NONE,
        }))
    };
    let mut formats = NewFormats::default();
    for number in 1..70_000 {
        formats.place_of(colored(number));
    }
    let simplified = Style {
        number_format: FormatCode::new("0.000").map(NumberFormat::Code),
        protection: CellProtection {
            locked: Some(false),
            ..CellProtection::default()
        },
        ..Style::default()
    };
    let place = formats.place_of(Style {
        fill: colored(70_000).fill,
        ..simplified.clone()
    });

    // Recorded in Excel: 65,430 formats open, 65,431 don't.
    let codes = (0..300).filter_map(|number| FormatCode::new(&format!("0\"{number}\"")));
    let built_in = (0..=163).filter_map(BuiltInFormat::new);
    let number_formats = codes
        .map(NumberFormat::Code)
        .chain(built_in.map(NumberFormat::BuiltIn));
    for number_format in number_formats {
        for (locked, hidden) in [(true, false), (true, true), (false, false), (false, true)] {
            formats.place_of(Style {
                number_format: Some(number_format.clone()),
                protection: CellProtection {
                    locked: Some(locked),
                    formula_hidden: Some(hidden),
                },
                ..colored(70_000)
            });
        }
    }
    assert!((65_000..=65_430).contains(&formats.count()));
    assert_eq!(formats.place_of(colored(63_949)), 63_949);
    let problems = formats.problems().as_slice();
    // One says that cells lost their look, the other that they show a similar number format.
    assert_eq!(
        kept_differently(problems),
        [ProblemCode::SimplifiedFormat, ProblemCode::SimplifiedFormat]
    );

    let read = open(write_formats(formats, place).unwrap());
    assert_eq!(
        read.cell_format(place),
        Some(shown(&simplified, &Style::default()))
    );
}
