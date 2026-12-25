//! The settings of columns alone, while the host holds the other settings of its sheets.
//! The code for all of them would be a large part of the first download.

use sheetwrite_base::{Axis, Shift};

use crate::document::Document;
use crate::ids::SheetId;
use crate::line_runs::LineRuns;
use crate::line_settings::{ColumnPatch, ColumnSettings};
use crate::moved_cells::MovedCells;
use crate::sheet_settings::SettingsChange;

impl Document {
    pub fn columns_by_sheet(&self) -> impl Iterator<Item = (&SheetId, &LineRuns<ColumnSettings>)> {
        self.settings
            .iter()
            .map(|(sheet_id, settings)| (sheet_id, &settings.columns))
    }

    /// Not a change: another instance of the document had them.
    pub fn set_columns(&mut self, sheet_id: &SheetId, columns: LineRuns<ColumnSettings>) {
        self.with_settings_of(sheet_id, |settings| settings.columns = columns);
    }

    pub fn change_columns(&mut self, sheet_id: &SheetId, patches: &LineRuns<ColumnPatch>) {
        self.with_settings_of(sheet_id, |settings| settings.columns.change(patches));
    }

    /// Returns what an undo has to change after it has moved the cells back.
    pub fn columns_follow(&mut self, moved: &MovedCells<'_>) -> Option<(SheetId, SettingsChange)> {
        let (source_id, target_id, cut) = match (moved.shift_on_sheet(), moved.cut_between_sheets())
        {
            (Some((sheet_id, Shift::Lines(lines))), _) if lines.axis() == Axis::Column => {
                let lost =
                    self.with_settings_of(sheet_id, |settings| settings.columns.shift(lines));
                let undo = (sheet_id.clone(), SettingsChange::Columns(lost));
                return Some(undo);
            }
            (Some((sheet_id, Shift::Cut(cut))), _) => (sheet_id, sheet_id, cut),
            (None, Some(between)) => (between.source_id, between.target_id, between.cut),
            _ => return None,
        };
        if !cut.source().lines(Axis::Row).is_whole_sheet() {
            return None;
        }

        let from = cut.source().lines(Axis::Column);
        let landing = cut.target().lines(Axis::Column);
        let taken = self.with_settings_of(source_id, |settings| settings.columns.cut(from));
        let lost = self.with_settings_of(target_id, |settings| {
            settings.columns.paste(taken, from, landing)
        });
        Some((target_id.clone(), SettingsChange::Columns(lost)))
    }
}
