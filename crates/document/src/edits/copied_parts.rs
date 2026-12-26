use crate::record::{choice, Choice, Input, Record};

choice! {
    /// The words for [`CopiedParts`] in JSON.
    CopiedPart {
        Content = "content",
        Values = "values",
        Styles = "styles",
        StylesWithoutBorders = "stylesWithoutBorders",
        NumberFormats = "numberFormats",
    }
}

choice! {
    /// Calculates with the target's numbers in place of overwriting them, as in Excel's
    /// Paste Special.
    CopyOperation {
        Add = "add",
        Subtract = "subtract",
        Multiply = "multiply",
        Divide = "divide",
    }
}

/// The choices of Excel's Paste Special.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyOptions {
    /// Everything without it.
    pub parts: Option<CopiedParts>,
    pub operation: Option<CopyOperation>,
    /// A blank cell of the source leaves its target as it is, with its style.
    pub skips_blanks: bool,
    /// Rows become columns.
    pub is_transposed: bool,
}

/// What a paste takes over, as in Excel's Paste Special.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopiedParts {
    pub content: Option<CopiedContent>,
    pub styles: Option<CopiedStyles>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopiedContent {
    /// Values, and formulas that follow their cells.
    AsTyped,
    /// The results in place of the formulas.
    Values,
}

/// The other parts of a cell's style stay as the cell shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopiedStyles {
    Whole,
    WithoutBorders,
    OnlyNumberFormats,
}

impl CopiedParts {
    pub(super) const ALL: Self = Self {
        content: Some(CopiedContent::AsTyped),
        styles: Some(CopiedStyles::Whole),
    };

    /// `None` for `null`, which counts as left out.
    pub(super) fn read(input: &mut Input<'_, '_>) -> Option<Self> {
        if input.is_null() {
            return None;
        }

        let mut parts = Self::default();
        let mut is_twice = false;
        input.each_entry(CopiedPart::ALL.len(), |word| {
            let mut content = |new| parts.content.replace(new).is_some();
            is_twice |= match CopiedPart::read(word) {
                CopiedPart::Content => content(CopiedContent::AsTyped),
                CopiedPart::Values => content(CopiedContent::Values),
                CopiedPart::Styles => parts.styles.replace(CopiedStyles::Whole).is_some(),
                CopiedPart::StylesWithoutBorders => {
                    parts.styles.replace(CopiedStyles::WithoutBorders).is_some()
                }
                CopiedPart::NumberFormats => parts
                    .styles
                    .replace(CopiedStyles::OnlyNumberFormats)
                    .is_some(),
            };
        });

        if is_twice || parts == Self::default() {
            input.explain(|| {
                "takes one of content and values, and one of styles, stylesWithoutBorders and \
                 numberFormats"
                    .to_owned()
            });
        }
        Some(parts)
    }
}
