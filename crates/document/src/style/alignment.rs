use crate::record::{choice, record, whole_number, Fields, Input, ObjectWriter, Record};

record! {
    #[derive(Default)]
    Alignment {
        horizontal: Option<HorizontalAlignment> = "horizontal",
        vertical: Option<VerticalAlignment> = "vertical",
        rotation: Option<TextRotation> = "rotation",
        wrap_text: Option<bool> = "wrapText",
        shrink_to_fit: Option<bool> = "shrinkToFit",
        indent: Option<Indent> = "indent",
        /// What a conditional format adds to the cell's own indent.
        relative_indent: Option<RelativeIndent> = "relativeIndent",
        justify_last_line: Option<bool> = "justifyLastLine",
        reading_order: Option<ReadingOrder> = "readingOrder",
    }
}

choice! {
    HorizontalAlignment {
        /// Text left, numbers right, `TRUE` and errors in the middle.
        General = "general",
        Left = "left",
        Center = "center",
        Right = "right",
        /// The content repeated across the cell.
        Fill = "fill",
        Justify = "justify",
        CenterAcrossSelection = "centerAcrossSelection",
        Distributed = "distributed",
    }
}

choice! {
    VerticalAlignment {
        Top = "top",
        Center = "center",
        Bottom = "bottom",
        Justify = "justify",
        Distributed = "distributed",
    }
}

choice! {
    ReadingOrder {
        ByContext = "byContext",
        LeftToRight = "leftToRight",
        RightToLeft = "rightToLeft",
    }
}

whole_number! {
    Indent(u8), 0..=250
}

whole_number! {
    RelativeIndent(i8), -15..=15
}

whole_number! {
    /// Counterclockwise.
    RotationDegrees(i8), -90..=90
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRotation {
    Degrees(RotationDegrees),
    /// Upright letters, one below the other.
    Stacked,
    ByContext,
}

impl Record for TextRotation {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["degrees", "stacked", "byContext"]);
        let degrees: Option<RotationDegrees> = fields.field("degrees");
        let is_stacked: bool = fields.field("stacked");
        let is_by_context: bool = fields.field("byContext");

        let rotation = match (degrees, is_stacked, is_by_context) {
            (Some(angle), false, false) => Some(Self::Degrees(angle)),
            (None, true, false) => Some(Self::Stacked),
            (None, false, true) => Some(Self::ByContext),
            _ => None,
        };

        input.checked(rotation, || Self::Stacked)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Degrees(degrees) => object.field("degrees", degrees),
            Self::Stacked => object.field("stacked", &true),
            Self::ByContext => object.field("byContext", &true),
        }

        object.close();
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.union("TextRotation", |own| {
            vec![
                format!(
                    "{{ readonly degrees: {} }}",
                    RotationDegrees::typescript(own)
                ),
                "{ readonly stacked: true }".to_owned(),
                "{ readonly byContext: true }".to_owned(),
            ]
        })
    }
}
