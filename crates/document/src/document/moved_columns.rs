//! The settings of columns that the host still changes by itself.

use crate::document::Document;
use crate::ids::SheetId;
use crate::line_runs::LineRuns;
use crate::line_settings::ColumnPatch;

impl Document {
    pub fn change_columns(&mut self, sheet_id: &SheetId, patches: &LineRuns<ColumnPatch>) {
        self.with_settings_of(sheet_id, |settings| settings.columns.change(patches));
    }
}
