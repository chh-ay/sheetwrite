use crate::anchor::Anchor;
use crate::contents::ContentId;
use crate::ids::{ObjectId, ObjectScope};
use crate::kept_frame::{Original, SealedFrame};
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
        image_id: ContentId = "imageId",
        anchor: Anchor = "anchor",
        layer: Layer = "layer",
        /// As in Excel's Selection Pane, such as "Picture 1".
        name: Option<ShortText> = "name",
        alt_text: Option<AltText> = "altText",
        /// Screen readers skip it.
        is_decorative: bool = "decorative",
        is_aspect_ratio_free: bool = "freeAspectRatio",
        /// On a protected sheet that doesn't allow editing objects, anybody can change it.
        is_unlocked: bool = "unlocked",
        is_left_out_of_print: bool = "leftOutOfPrint",
        /// Only a file brings one.
        original: Option<Box<Original>> = "original",
    }
}

impl Picture {
    /// The frame as the file had it, for as long as the picture says the same.
    #[must_use]
    pub fn unchanged_frame(&self) -> Option<&SealedFrame> {
        self.original.as_ref()?.frame_of(self)
    }

    #[must_use]
    pub fn with_original(self, frame: SealedFrame) -> Self {
        let original = Original::new(frame, &self);
        Self {
            original: Some(Box::new(original)),
            ..self
        }
    }
}

impl FollowsCells for Picture {
    const PLACE_FIELDS: &'static [&'static str] = &["anchor"];

    fn anchor(&self) -> Option<&Anchor> {
        Some(&self.anchor)
    }

    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        match &self.original {
            Some(original) if original.names_missing_sheet(tabs) => {
                WithoutMissingSheets::Changed(Self {
                    original: None,
                    ..self.clone()
                })
            }
            Some(_) | None => WithoutMissingSheets::Same,
        }
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let mut original = self.original.clone();
        original.take_if(|frame| frame.is_outdated_by(moved));
        let followed = Self {
            original,
            ..self.clone()
        };

        match moved.follow_anchor(scope, &self.anchor) {
            AfterMove::Same if followed == *self => AfterMove::Same,
            AfterMove::Same => AfterMove::on_own_sheet(Some(followed)),
            changed @ (AfterMove::Changed { .. } | AfterMove::Refused(_)) => {
                changed.map(|anchor| Self {
                    anchor,
                    ..followed.clone()
                })
            }
        }
    }
}
