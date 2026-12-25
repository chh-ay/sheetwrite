//! Settings that the host still holds and undoes itself. This goes with the last of them.

use crate::document::Document;
use crate::ids::SheetId;
use crate::line_runs::LineRuns;
use crate::line_settings::ColumnPatch;
use crate::sheet_settings::SettingsChange;

impl Document {
    /// A setting that the host keeps itself, with its undo. It names a sheet that exists.
    pub fn change_setting(&mut self, sheet_id: &SheetId, change: SettingsChange) {
        self.with_settings_of(sheet_id, |settings| settings.change(change));
    }

    pub fn change_columns(&mut self, sheet_id: &SheetId, patches: &LineRuns<ColumnPatch>) {
        self.with_settings_of(sheet_id, |settings| settings.columns.change(patches));
    }
}
