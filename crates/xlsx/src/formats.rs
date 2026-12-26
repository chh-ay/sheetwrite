//! The formats of cells: `xl/styles.xml`.

mod read;
mod write;

use sheetwrite_document::style::FontFamily;
use sheetwrite_document::style::HorizontalAlignment;
use sheetwrite_document::style::LineStyle;
use sheetwrite_document::style::Pattern;
use sheetwrite_document::style::ReadingOrder;
use sheetwrite_document::style::RotationDegrees;
use sheetwrite_document::style::TextPosition;
use sheetwrite_document::style::TextRotation;
use sheetwrite_document::style::ThemeColor;
use sheetwrite_document::style::ThemeFont;
use sheetwrite_document::style::Underline;
use sheetwrite_document::style::VerticalAlignment;

pub(crate) use self::read::{Palette, Styles};
pub use self::write::NewFormats;
use crate::xml::file_words::file_words;

/// Excel shows nothing for the first fill and gray dots for the second, whatever the file has
/// there.
const NO_FILL_PLACE: usize = 0;
const GRAY_FILL_PLACE: usize = 1;

/// Who uses a format. The same XML means something else in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    /// A cell, a row or a column: what is left out is off.
    Cell,
    /// A conditional format or a table style: what is left out stays as the cell has it.
    Change,
}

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
