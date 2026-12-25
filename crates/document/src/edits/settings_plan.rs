//! Edits of what rows and sheets have besides their cells.

use sheetwrite_base::{Axis, Lines};

use crate::address::A1Reference;
use crate::edits::allowed_change::AllowedChange;
use crate::edits::plan::Planner;
use crate::edits::target::{sheet_of, Refusal};
use crate::edits::workbook::EditedSheet;
use crate::line_runs::LineRuns;
use crate::line_settings::RowPatch;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_settings::SettingsChange;

impl Planner<'_> {
    pub(super) fn add_row_layout(
        &mut self,
        address: &A1Reference,
        patch: RowPatch,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let change = SettingsChange::Rows(LineRuns::alike(rows_named_by(address)?, patch));

        let is_there = !self.add_settings(&sheet, change);
        self.report_unchanged(address, is_there);
        Ok(())
    }

    /// Returns `false` for a change that would change nothing.
    pub(super) fn add_settings(&mut self, sheet: &EditedSheet, change: SettingsChange) -> bool {
        if self.workbook.has_settings(&sheet.sheet_id, &change) {
            return false;
        }

        let given = &self.options.permissions;
        match AllowedChange::settings(sheet, change, self.workbook, given) {
            Ok(allowed) => self.list.changes.push(allowed),
            Err(problems) => self.refuse(problems),
        }
        true
    }
}

fn rows_named_by(address: &A1Reference) -> Result<Vec<Lines>, Refusal> {
    let rows = address.areas().iter().map(|area| {
        let is_whole = area.lines(Axis::Column).is_whole_sheet();
        is_whole.then(|| area.lines(Axis::Row))
    });

    rows.collect::<Option<_>>().ok_or_else(|| {
        let message = format!("{address} isn't whole rows.");
        Box::new(
            Problem::new(ProblemCode::InvalidEdit, message)
                .with_hint("Name rows by their numbers, as in Data!3:5.")
                .at(address.clone()),
        )
    })
}
