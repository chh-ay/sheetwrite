use crate::record::{choice, record, whole_number, Fields, Input, ObjectWriter, Record};
use crate::style::line_width::LineWidth;
use crate::style::{Color, FontSize};

/// Of a fill or a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartPaint {
    None,
    Solid(Color),
}

impl Record for ChartPaint {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["none", "solid"]);
        let is_none: bool = fields.field("none");
        let solid: Option<Color> = fields.field("solid");

        let paint = match (is_none, solid) {
            (true, None) => Some(Self::None),
            (false, Some(color)) => Some(Self::Solid(color)),
            _ => None,
        };

        input.checked(paint, || Self::None)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::None => object.field("none", &true),
            Self::Solid(color) => object.field("solid", color),
        }

        object.close();
    }
}

choice! {
    LineDash {
        Solid = "solid",
        RoundDot = "roundDot",
        SquareDot = "squareDot",
        Dash = "dash",
        DashDot = "dashDot",
        LongDash = "longDash",
        LongDashDot = "longDashDot",
        LongDashDotDot = "longDashDotDot",
    }
}

choice! {
    LineCap {
        Flat = "flat",
        Square = "square",
        Round = "round",
    }
}

choice! {
    LineJoin {
        Round = "round",
        Bevel = "bevel",
        Miter = "miter",
    }
}

choice! {
    LineCompound {
        Single = "single",
        Double = "double",
        ThickThin = "thickThin",
        ThinThick = "thinThick",
        Triple = "triple",
    }
}

record! {
    ChartLine {
        paint: Option<ChartPaint> = "paint",
        width: Option<LineWidth> = "widthInPoints",
        dash: Option<LineDash> = "dash",
        cap: Option<LineCap> = "cap",
        join: Option<LineJoin> = "join",
        compound: Option<LineCompound> = "compound",
    }
}

record! {
    ChartShape {
        fill: Option<ChartPaint> = "fill",
        line: ChartLine = "line",
    }
}

record! {
    ChartText {
        size: Option<FontSize> = "sizeInPoints",
        color: Option<Color> = "color",
        is_bold: Option<bool> = "bold",
        is_italic: Option<bool> = "italic",
    }
}

choice! {
    MarkerSymbol {
        None = "none",
        Circle = "circle",
        Square = "square",
        Diamond = "diamond",
        Triangle = "triangle",
        Cross = "x",
        Star = "star",
        Dash = "dash",
        Dot = "dot",
        Plus = "plus",
    }
}

whole_number! {
    /// In points.
    MarkerSize(u8), 2..=72
}

record! {
    Marker {
        symbol: Option<MarkerSymbol> = "symbol",
        size: Option<MarkerSize> = "sizeInPoints",
        shape: ChartShape = "shape",
    }
}

choice! {
    /// Of the series that have no colour of their own. Without one, the colours
    /// of the theme in their order.
    ChartPalette {
        Colorful2 = "colorful2",
        Colorful3 = "colorful3",
        Colorful4 = "colorful4",
        Monochromatic1 = "monochromatic1",
        Monochromatic2 = "monochromatic2",
        Monochromatic3 = "monochromatic3",
        Monochromatic4 = "monochromatic4",
        Monochromatic5 = "monochromatic5",
        Monochromatic6 = "monochromatic6",
        Monochromatic7 = "monochromatic7",
        Monochromatic8 = "monochromatic8",
        Monochromatic9 = "monochromatic9",
        Monochromatic10 = "monochromatic10",
        Monochromatic11 = "monochromatic11",
        Monochromatic12 = "monochromatic12",
        Monochromatic13 = "monochromatic13",
    }
}
