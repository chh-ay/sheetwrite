use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::workbook::EditedSheet;
use crate::sheet_area::SheetArea;

/// The cells of one edit in one area.
pub(super) struct Target<'s> {
    pub(super) sheet: &'s EditedSheet,
    pub(super) area: Area,
}

impl Target<'_> {
    pub(super) fn reference(&self, area: Area) -> A1Reference {
        A1Reference::new(Some(&self.sheet.name), area)
    }

    pub(super) fn sheet_area(&self, area: Area) -> SheetArea {
        SheetArea {
            sheet_id: self.sheet.sheet_id.clone(),
            area,
        }
    }
}
