//! The formats of cells: `xl/styles.xml`.

mod read;
mod write;

use sheetwrite_document::{
    FontFamily, HorizontalAlignment, LineStyle, Pattern, ReadingOrder, RotationDegrees,
    TextPosition, TextRotation, ThemeColor, ThemeFont, Underline, VerticalAlignment,
};

pub(crate) use self::read::{Palette, Styles};
pub(crate) use self::write::formats_xml;
use crate::file_words::file_words;

/// Excel opens a workbook with 64,003 cell formats. With 65,490 it wants to repair the file and
/// takes all of them out.
pub(crate) const CELL_FORMATS_MAX: usize = 64_000;

/// Up to here `textRotation` counts upwards from level, and after it downwards.
const UPRIGHT_DEGREES: u8 = 90;
const ROTATION_BY_CONTEXT: u8 = 254;
const ROTATION_STACKED: u8 = 255;

fn rotation_from_number(number: u8) -> Option<TextRotation> {
    let degrees = match number {
        ROTATION_BY_CONTEXT => return Some(TextRotation::ByContext),
        ROTATION_STACKED => return Some(TextRotation::Stacked),
        up @ 0..=UPRIGHT_DEGREES => i8::try_from(up).ok()?,
        down => -i8::try_from(down - UPRIGHT_DEGREES).ok()?,
    };

    RotationDegrees::new(degrees).map(TextRotation::Degrees)
}

const fn number_of_rotation(rotation: TextRotation) -> u8 {
    match rotation {
        TextRotation::Degrees(degrees) => {
            let angle = degrees.get();
            if angle < 0 {
                UPRIGHT_DEGREES + angle.unsigned_abs()
            } else {
                angle.unsigned_abs()
            }
        }
        TextRotation::ByContext => ROTATION_BY_CONTEXT,
        TextRotation::Stacked => ROTATION_STACKED,
    }
}

file_words! {
    HorizontalAlignment {
        General = "general",
        Left = "left",
        Center = "center",
        Right = "right",
        Fill = "fill",
        Justify = "justify",
        CenterAcrossSelection = "centerContinuous",
        Distributed = "distributed",
    }

    VerticalAlignment {
        Top = "top",
        Center = "center",
        Bottom = "bottom",
        Justify = "justify",
        Distributed = "distributed",
    }

    ReadingOrder {
        ByContext = "0",
        LeftToRight = "1",
        RightToLeft = "2",
    }

    Underline {
        None = "none",
        Single = "single",
        Double = "double",
        SingleAccounting = "singleAccounting",
        DoubleAccounting = "doubleAccounting",
    }

    TextPosition {
        Baseline = "baseline",
        Superscript = "superscript",
        Subscript = "subscript",
    }

    FontFamily {
        NotApplicable = "0",
        Roman = "1",
        Swiss = "2",
        Modern = "3",
        Script = "4",
        Decorative = "5",
    }

    ThemeFont {
        None = "none",
        Headings = "major",
        Body = "minor",
    }

    // The theme part itself has the first four in another order.
    ThemeColor {
        Background1 = "0",
        Text1 = "1",
        Background2 = "2",
        Text2 = "3",
        Accent1 = "4",
        Accent2 = "5",
        Accent3 = "6",
        Accent4 = "7",
        Accent5 = "8",
        Accent6 = "9",
        Hyperlink = "10",
        FollowedHyperlink = "11",
    }

    LineStyle {
        Hair = "hair",
        Thin = "thin",
        Medium = "medium",
        Thick = "thick",
        Double = "double",
        Dotted = "dotted",
        Dashed = "dashed",
        DashDot = "dashDot",
        DashDotDot = "dashDotDot",
        MediumDashed = "mediumDashed",
        MediumDashDot = "mediumDashDot",
        MediumDashDotDot = "mediumDashDotDot",
        SlantDashDot = "slantDashDot",
    }

    Pattern {
        DarkGray = "darkGray",
        MediumGray = "mediumGray",
        LightGray = "lightGray",
        Gray125 = "gray125",
        Gray0625 = "gray0625",
        DarkHorizontal = "darkHorizontal",
        DarkVertical = "darkVertical",
        DarkDown = "darkDown",
        DarkUp = "darkUp",
        DarkGrid = "darkGrid",
        DarkTrellis = "darkTrellis",
        LightHorizontal = "lightHorizontal",
        LightVertical = "lightVertical",
        LightDown = "lightDown",
        LightUp = "lightUp",
        LightGrid = "lightGrid",
        LightTrellis = "lightTrellis",
    }
}
