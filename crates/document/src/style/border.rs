use super::color::Color;
use crate::record::{choice, record, Choice, Fields, Input, ObjectWriter, Record};

record! {
    #[derive(Default)]
    Borders {
        left: Option<Border> = "left",
        right: Option<Border> = "right",
        top: Option<Border> = "top",
        bottom: Option<Border> = "bottom",
        diagonal: DiagonalBorder = "diagonal",
        /// Between the columns of a range that a conditional format or a table
        /// covers.
        inner_vertical: Option<Border> = "innerVertical",
        inner_horizontal: Option<Border> = "innerHorizontal",
    }
}

record! {
    /// One line for both directions, as in Excel.
    #[derive(Default)]
    DiagonalBorder {
        line: Option<Border> = "line",
        /// From the bottom left corner to the top right one.
        up: Option<bool> = "up",
        down: Option<bool> = "down",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Border {
    /// No line, also over a column that has one.
    None,
    Line {
        style: LineStyle,
        color: Color,
    },
}

impl Border {
    const NONE_WORD: &'static str = "none";
}

impl Record for Border {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["style", "color"]);
        let word: String = fields.field("style");
        let color: Option<Color> = fields.field("color");

        if word == Self::NONE_WORD && color.is_none() {
            return Self::None;
        }

        let line = LineStyle::from_word(&word).map(|style| Self::Line {
            style,
            color: color.unwrap_or(Color::Automatic),
        });
        input.checked(line, || Self::None)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::None => object.string("style", Self::NONE_WORD),
            Self::Line { style, color } => {
                object.field("style", style);
                if *color != Color::Automatic {
                    object.field("color", color);
                }
            }
        }

        object.close();
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.union("Border", |own| {
            let style = LineStyle::typescript(own);
            let color = Color::typescript(own);
            vec![
                format!("{{ readonly style: \"{}\" }}", Self::NONE_WORD),
                format!("{{ readonly style: {style}; readonly color?: {color} }}"),
            ]
        })
    }
}

choice! {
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
}
