use super::color::Color;
use crate::finite_number::FiniteNumber;
#[cfg(test)]
use crate::record::Field;
use crate::record::{choice, decimal_number, record};
use crate::record::{write_list, Fields, Input, ObjectWriter, Record};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fill {
    /// No fill, also over a filled column.
    None,
    Solid(Color),
    Pattern(PatternFill),
    Gradient(Box<Gradient>),
}

impl Record for Fill {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["none", "solid", "pattern", "gradient"]);
        let is_none: bool = fields.field("none");
        let solid: Option<Color> = fields.field("solid");
        let pattern: Option<PatternFill> = fields.field("pattern");
        let gradient: Option<Gradient> = fields.field("gradient");

        let fill = match (is_none, solid, pattern, gradient) {
            (true, None, None, None) => Some(Self::None),
            (false, Some(color), None, None) => Some(Self::Solid(color)),
            (false, None, Some(fill), None) => Some(Self::Pattern(fill)),
            (false, None, None, Some(colors)) => Some(Self::Gradient(Box::new(colors))),
            _ => None,
        };

        input.checked(fill, || Self::None)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::None => object.field("none", &true),
            Self::Solid(color) => object.field("solid", color),
            Self::Pattern(pattern) => object.field("pattern", pattern),
            Self::Gradient(gradient) => object.field("gradient", &**gradient),
        }

        object.close();
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.union("Fill", |own| {
            vec![
                "{ readonly none: true }".to_owned(),
                format!("{{ readonly solid: {} }}", Color::typescript(own)),
                format!("{{ readonly pattern: {} }}", PatternFill::typescript(own)),
                format!("{{ readonly gradient: {} }}", Gradient::typescript(own)),
            ]
        })
    }
}

/// At least one of the three is set. A conditional format can change the
/// colours of a pattern and leave the pattern as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternFill {
    pattern: Option<Pattern>,
    line_color: Option<Color>,
    background_color: Option<Color>,
}

impl PatternFill {
    #[must_use]
    pub const fn new(
        pattern: Option<Pattern>,
        line_color: Option<Color>,
        background_color: Option<Color>,
    ) -> Option<Self> {
        if pattern.is_none() && line_color.is_none() && background_color.is_none() {
            return None;
        }

        Some(Self {
            pattern,
            line_color,
            background_color,
        })
    }

    #[must_use]
    pub const fn pattern(&self) -> Option<Pattern> {
        self.pattern
    }

    #[must_use]
    pub const fn line_color(&self) -> Option<Color> {
        self.line_color
    }

    #[must_use]
    pub const fn background_color(&self) -> Option<Color> {
        self.background_color
    }
}

impl Record for PatternFill {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["style", "lineColor", "backgroundColor"]);
        let fill = Self::new(
            fields.field("style"),
            fields.field("lineColor"),
            fields.field("backgroundColor"),
        );

        input.checked(fill, || Self {
            pattern: None,
            line_color: None,
            background_color: None,
        })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("style", &self.pattern);
        object.field("lineColor", &self.line_color);
        object.field("backgroundColor", &self.background_color);
        object.close();
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.interface("PatternFill", |own| {
            vec![
                Field::of::<Option<Pattern>>("style", own),
                Field::of::<Option<Color>>("lineColor", own),
                Field::of::<Option<Color>>("backgroundColor", own),
            ]
        })
    }
}

choice! {
    Pattern {
        /// Three quarters of the cell in the lines' colour.
        DarkGray = "darkGray",
        /// Half.
        MediumGray = "mediumGray",
        /// A quarter.
        LightGray = "lightGray",
        /// An eighth.
        Gray125 = "gray125",
        /// A sixteenth.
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

record! {
    Gradient {
        shape: GradientShape = "shape",
        stops: GradientStops = "stops",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GradientShape {
    /// Along a line at this many degrees, clockwise from left to right. Excel
    /// keeps any number, also 400.
    Linear(FiniteNumber),
    /// From an inner rectangle out to the cell's edges.
    Path(Box<InnerRectangle>),
}

impl Record for GradientShape {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["angle", "from"]);
        let angle: Option<FiniteNumber> = fields.field("angle");
        let from: Option<InnerRectangle> = fields.field("from");

        let shape = match (angle, from) {
            (Some(degrees), None) => Some(Self::Linear(degrees)),
            (None, Some(rectangle)) => Some(Self::Path(Box::new(rectangle))),
            _ => None,
        };

        input.checked(shape, || Self::Linear(FiniteNumber::ZERO))
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Linear(angle) => object.field("angle", angle),
            Self::Path(rectangle) => object.field("from", &**rectangle),
        }

        object.close();
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.union("GradientShape", |own| {
            vec![
                format!("{{ readonly angle: {} }}", FiniteNumber::typescript(own)),
                format!("{{ readonly from: {} }}", InnerRectangle::typescript(own)),
            ]
        })
    }
}

record! {
    /// Its edges, as fractions of the cell from its left and top edge.
    InnerRectangle {
        left: Fraction = "left",
        right: Fraction = "right",
        top: Fraction = "top",
        bottom: Fraction = "bottom",
    }
}

record! {
    #[derive(Copy)]
    GradientStop {
        position: Fraction = "position",
        color: Color = "color",
    }
}

const STOPS_MAX: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GradientStops(Box<[GradientStop]>);

impl GradientStops {
    /// `None` for no stop, or more than Excel stores.
    #[must_use]
    pub fn new(stops: Vec<GradientStop>) -> Option<Self> {
        (1..=STOPS_MAX)
            .contains(&stops.len())
            .then(|| Self(stops.into_boxed_slice()))
    }

    #[must_use]
    pub const fn as_slice(&self) -> &[GradientStop] {
        &self.0
    }
}

impl Record for GradientStops {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let stops = input.list(STOPS_MAX);
        input.checked(Self::new(stops), || Self(Box::default()))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        format!("readonly {}[]", GradientStop::typescript(types))
    }
}

decimal_number! {
    /// 0 to 1.
    Fraction, 0.0..=1.0
}
