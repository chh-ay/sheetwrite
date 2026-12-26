use crate::anchor::Anchor;
use crate::ids::{ObjectId, ObjectScope};
use crate::images::ImageId;
use crate::layer::Layer;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_text, record};
use crate::short_text::ShortText;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

const ALT_TEXT_UNITS_MAX: usize = 4_096;

checked_text! {
    /// What a screen reader says for a picture or a chart. It can have several
    /// lines.
    AltText: |text: &str| is_within(text, ALT_TEXT_UNITS_MAX) && !text.contains('\0')
}

record! {
    Picture changed by field {
        id: ObjectId = "id",
        image_id: ImageId = "imageId",
        anchor: Anchor = "anchor",
        layer: Layer = "layer",
        /// As in Excel's Selection Pane, such as "Picture 1".
        name: Option<ShortText> = "name",
        alt_text: Option<AltText> = "altText",
        /// Screen readers skip it.
        is_decorative: bool = "decorative",
        is_aspect_ratio_free: bool = "freeAspectRatio",
    }
}

impl FollowsCells for Picture {
    const PLACE_FIELDS: &'static [&'static str] = &["anchor"];

    fn anchor(&self) -> Option<&Anchor> {
        Some(&self.anchor)
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved.follow_anchor(scope, &self.anchor).map(|anchor| Self {
            anchor,
            ..self.clone()
        })
    }
}
