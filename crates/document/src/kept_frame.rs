//! What a drawing of a file has that nobody reads.

use crate::anchor::Anchor;
use crate::contents::ContentId;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::kept_part::SealedPiece;
use crate::layer::Layer;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, record, ChangedByField, FieldSet};
use crate::tabs::Tabs;

/// More of them count as all.
const NAMED_SHEETS_MAX: usize = 100;

checked_list! {
    #[derive(Default)]
    NamedSheets of SheetId, up to NAMED_SHEETS_MAX
}

record! {
    /// The XML inside a frame, one element that stands alone. Its formulas can't follow their
    /// cells, so it is out of date as soon as cells of a named sheet move.
    SealedFrame {
        piece: SealedPiece = "piece",
        /// Sheets with cells that a formula in the frame or its parts names.
        named_sheets: NamedSheets = "namedSheets",
        /// As a defined name can.
        may_name_any_sheet: bool = "mayNameAnySheet",
    }
}

impl SealedFrame {
    fn names(&self, sheet_id: &SheetId) -> bool {
        self.may_name_any_sheet || self.named_sheets.as_slice().contains(sheet_id)
    }

    fn is_outdated_by(&self, moved: &MovedCells<'_>) -> bool {
        moved
            .sheet_ids()
            .iter()
            .any(|sheet_id| self.names(sheet_id))
    }

    fn missing_sheet(&self, tabs: &Tabs) -> Option<&SheetId> {
        let mut named = self.named_sheets.as_slice().iter();
        named.find(|sheet_id| tabs.tab(sheet_id).is_none())
    }
}

record! {
    /// The frame of an object as the file had it, with what the object doesn't say, such as a
    /// macro. It is saved in place of the object for as long as that says the same.
    Original {
        frame: SealedFrame = "frame",
        /// Of the object as JSON when it was read. Fields with their default aren't in there, so
        /// a field that a later version adds changes nothing.
        digest: ContentId = "digest",
    }
}

impl Original {
    /// What the drawing writes around a frame, so an object can change it and keep its original.
    const OF_DRAWING: [&str; 6] = [
        "id",
        "anchor",
        "layer",
        "unlocked",
        "leftOutOfPrint",
        "original",
    ];

    pub(crate) fn new(frame: SealedFrame, object: &impl ChangedByField) -> Self {
        Self {
            frame,
            digest: Self::digest_of(object),
        }
    }

    /// `None` when the object says something else by now.
    pub(crate) fn frame_of(&self, object: &impl ChangedByField) -> Option<&SealedFrame> {
        (self.digest == Self::digest_of(object)).then_some(&self.frame)
    }

    fn digest_of<T: ChangedByField>(object: &T) -> ContentId {
        let said = FieldSet::named(T::FIELDS, |name| !Self::OF_DRAWING.contains(&name));
        let mut json = String::new();
        object.write_fields(said, &mut json);
        ContentId::of(json.as_bytes())
    }

    pub(crate) fn is_outdated_by(&self, moved: &MovedCells<'_>) -> bool {
        self.frame.is_outdated_by(moved)
    }

    pub(crate) fn names_missing_sheet(&self, tabs: &Tabs) -> bool {
        self.frame.missing_sheet(tabs).is_some()
    }
}

record! {
    /// A shape, a diagram or anything else in a drawing that the workbook has no type for. Only a
    /// file brings one; it can be moved and removed.
    KeptFrame changed by field {
        id: ObjectId = "id",
        anchor: Anchor = "anchor",
        layer: Layer = "layer",
        is_unlocked: bool = "unlocked",
        is_left_out_of_print: bool = "leftOutOfPrint",
        frame: SealedFrame = "frame",
    }
}

impl FollowsCells for KeptFrame {
    const PLACE_FIELDS: &'static [&'static str] = &["anchor"];

    fn anchor(&self) -> Option<&Anchor> {
        Some(&self.anchor)
    }

    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        self.frame
            .missing_sheet(tabs)
            .map_or(WithoutMissingSheets::Same, |missing| {
                WithoutMissingSheets::OnMissingSheet {
                    sheet_id: missing.clone(),
                    left: None,
                }
            })
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        if self.frame.is_outdated_by(moved) {
            return AfterMove::on_own_sheet(None);
        }

        moved.follow_anchor(scope, &self.anchor).map(|anchor| Self {
            anchor,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests;
