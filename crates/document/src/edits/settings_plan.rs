//! Edits of what rows and sheets have besides their cells.

use sheetwrite_base::{Axis, Lines};

use crate::address::A1Reference;
use crate::column_width::DigitWidth;
use crate::edits::allowed_change::AllowedChange;
use crate::edits::edit::NewWidth;
use crate::edits::plan::Planner;
use crate::edits::target::{sheet_of, Refusal};
use crate::edits::workbook::EditedSheet;
use crate::line_runs::LineRuns;
use crate::line_settings::{ColumnPatch, RowPatch};
use crate::problem::{Problem, ProblemCode};
use crate::sheet_settings::SettingsChange;

impl Planner<'_> {
    pub(super) fn add_row_layout(
        &mut self,
        address: &A1Reference,
        patch: RowPatch,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let rows = lines_named_by(address, Axis::Row)?;
        let change = SettingsChange::Rows(LineRuns::alike(rows, patch));

        let is_there = !self.add_settings(&sheet, change);
        self.report_unchanged(address, is_there);
        Ok(())
    }

    pub(super) fn add_column_layout(
        &mut self,
        address: &A1Reference,
        width: Option<NewWidth>,
        mut patch: ColumnPatch,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let columns = lines_named_by(address, Axis::Column)?;
        if let Some(new_width) = width {
            patch.width = Some(match new_width {
                NewWidth::Usual => None,
                NewWidth::Pixels(pixels) => {
                    let digit = DigitWidth::of(&self.workbook.plain_font());
                    let digits = digit.digits(pixels);
                    Some(digits.ok_or_else(|| Box::new(too_wide(address)))?)
                }
            });
            // Whoever sets a width wants to keep it.
            patch.width_fits_numbers = Some(false);
        }

        let change = SettingsChange::Columns(LineRuns::alike(columns, patch));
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

fn too_wide(columns: &A1Reference) -> Problem {
    let message = "The width is more than Excel's widest column has, 256 digits.";
    Problem::new(ProblemCode::InvalidEdit, message).at(columns.clone())
}

fn lines_named_by(address: &A1Reference, axis: Axis) -> Result<Vec<Lines>, Refusal> {
    let lines = address.areas().iter().map(|area| {
        let is_whole = area.lines(axis.other()).is_whole_sheet();
        is_whole.then(|| area.lines(axis))
    });

    lines.collect::<Option<_>>().ok_or_else(|| {
        let (name, hint) = match axis {
            Axis::Row => ("rows", "Name rows by their numbers, as in Data!3:5."),
            Axis::Column => ("columns", "Name columns by their letters, as in Data!B:D."),
        };
        Box::new(
            Problem::new(
                ProblemCode::InvalidEdit,
                format!("{address} isn't whole {name}."),
            )
            .with_hint(hint)
            .at(address.clone()),
        )
    })
}
