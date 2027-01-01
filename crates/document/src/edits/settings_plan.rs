//! Edits of what rows and sheets have besides their cells.

use sheetwrite_base::{Axis, Col, Lines};

use crate::address::A1Reference;
use crate::column_names::{ColumnNameChange, ColumnNamePatch, NamedColumn};
use crate::column_width::DigitWidth;
use crate::edits::edit::{NewColumnName, NewWidth};
use crate::edits::locks::allowed_change::AllowedChange;
use crate::edits::locks::closed_cells::Asked;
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
        name: Option<NewColumnName>,
        width: Option<NewWidth>,
        mut patch: ColumnPatch,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let columns = lines_named_by(address, Axis::Column)?;
        let names = name.map(|new_name| {
            let column =
                only_column(&columns).ok_or_else(|| Box::new(too_many_to_name(address)))?;
            Ok::<_, Refusal>(self.new_names(&sheet, column, new_name))
        });
        let new_names = names.transpose()?.flatten();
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
        let changes_layout = self.add_settings(&sheet, change);
        let changes_name = new_names
            .is_some_and(|own| self.add_settings(&sheet, SettingsChange::ColumnNames(own)));
        self.report_unchanged(address, !changes_layout && !changes_name);
        Ok(())
    }

    /// `None` when there is no name to take away.
    fn new_names(
        &self,
        sheet: &EditedSheet,
        column: Col,
        new_name: NewColumnName,
    ) -> Option<ColumnNamePatch> {
        let before = self.workbook.column_name(&sheet.sheet_id, column);
        let changes = match new_name {
            NewColumnName::Nothing => vec![ColumnNameChange::Remove(before?)],
            NewColumnName::Name(name) => {
                let replaced = before.filter(|old| *old != name);
                let put = ColumnNameChange::Put(NamedColumn { name, column });
                replaced
                    .map(ColumnNameChange::Remove)
                    .into_iter()
                    .chain([put])
                    .collect()
            }
        };

        ColumnNamePatch::new(changes)
    }

    /// Returns `false` for a change that would change nothing.
    pub(super) fn add_settings(&mut self, sheet: &EditedSheet, change: SettingsChange) -> bool {
        if self.workbook.has_settings(&sheet.sheet_id, &change) {
            return false;
        }

        let asked = Asked::for_edit(&self.options.permissions);
        match AllowedChange::settings(sheet, change, self.workbook, &asked) {
            Ok(allowed) => self.list.changes.push(allowed),
            Err(problems) => self.refuse(problems),
        }
        true
    }
}

const fn only_column(columns: &[Lines]) -> Option<Col> {
    match columns {
        [only] if only.count() == 1 => Col::new(only.first()),
        _ => None,
    }
}

fn too_many_to_name(columns: &A1Reference) -> Problem {
    let message = "A name is for one column, so the target must be one, as in Data!B:B.";
    Problem::new(ProblemCode::InvalidEdit, message).at(columns.clone())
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
