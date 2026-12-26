//! Changes of tabs and of what sheets have besides their cells and objects.

use super::AllowedChange;
use crate::change::Change;
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{refused_by_ranges, refused_formats, refused_on_sheet};
use crate::edits::problems::locked_sheets_problem;
use crate::edits::target::Target;
use crate::edits::workbook::{EditedSheet, ProtectedWorkbook};
use crate::line_settings::{ColumnPatch, RowPatch};
use crate::problem::Problem;
use crate::sheet_protection::SheetAction;
use crate::sheet_settings::SettingsChange;
use crate::tabs::{Tab, TabChange};
use crate::workbook_settings::{CalculationSettings, WorkbookChange};

impl AllowedChange {
    /// Locked cells are closed for their content and their format. Heights, widths, hidden
    /// and frozen lines change neither, so beside a locked cell they can still change. A
    /// sheet that is protected as a whole says itself what it allows.
    ///
    /// # Errors
    ///
    /// The reasons, when the sheet doesn't allow it, or a line that gets another look has
    /// a closed cell.
    pub(in crate::edits) fn settings(
        sheet: &EditedSheet,
        change: SettingsChange,
        workbook: &dyn ProtectedWorkbook,
        given: &Permissions,
    ) -> Result<Self, Vec<Problem>> {
        let mut problems: Vec<Problem> = actions_of(&change)
            .into_iter()
            .filter_map(|action| refused_on_sheet(sheet, action, workbook))
            .collect();

        for lines in change.restyled_lines() {
            let area = sheet.cells.with_lines(lines);
            let refused = refused_formats(&Target { sheet, area }, workbook, given, false);
            problems.extend(refused.into_iter().map(|cells| cells.problem));
        }
        if !problems.is_empty() {
            return Err(problems);
        }

        Ok(Self::of_this_person(Change::Document(DocumentChanges {
            settings: vec![(sheet.sheet_id.clone(), change)],
            ..DocumentChanges::default()
        })))
    }

    /// `changes` are all of this sheet's tab. As in Excel, a sheet that is protected as a
    /// whole can be removed, though its rows can't: its protection guards what is on it,
    /// and that of the workbook guards the tabs.
    ///
    /// # Errors
    ///
    /// The reasons, when the workbook's structure is protected, or when the sheet is
    /// removed and a protected range closes one of its cells.
    pub(in crate::edits) fn tabs(
        sheet: &EditedSheet,
        changes: Vec<TabChange>,
        workbook: &dyn ProtectedWorkbook,
        given: &Permissions,
    ) -> Result<Self, Vec<Problem>> {
        if workbook.locks_sheets() {
            return Err(vec![locked_sheets_problem()]);
        }

        let removes_cells = changes.iter().any(|change| match change {
            TabChange::Remove { sheet_id } => {
                assert_eq!(sheet_id, &sheet.sheet_id, "the locks of another sheet");
                true
            }
            // They change no cell. A sheet that is added has none yet.
            TabChange::Add { .. }
            | TabChange::Rename { .. }
            | TabChange::Move { .. }
            | TabChange::Show { .. }
            | TabChange::Paint { .. } => false,
        });
        if removes_cells {
            let all_cells = Target {
                sheet,
                area: sheet.cells,
            };
            let closed = refused_by_ranges(&all_cells, workbook, given);
            if !closed.is_empty() {
                return Err(closed.into_iter().map(|cells| cells.problem).collect());
            }
        }

        Ok(Self::of_this_person(Change::Document(DocumentChanges {
            tabs: changes,
            ..DocumentChanges::default()
        })))
    }

    /// As in Excel, no protection closes it.
    pub(in crate::edits) fn calculation(settings: CalculationSettings) -> Self {
        Self::of_this_person(Change::Document(DocumentChanges {
            workbook: vec![WorkbookChange::Calculation(settings)],
            ..DocumentChanges::default()
        }))
    }

    /// Nothing on it can be closed yet.
    ///
    /// # Errors
    ///
    /// The reason, when the workbook's structure is protected.
    pub(in crate::edits) fn new_sheet(
        place: usize,
        tab: Tab,
        settings: Vec<SettingsChange>,
        workbook: &dyn ProtectedWorkbook,
    ) -> Result<Self, Vec<Problem>> {
        if workbook.locks_sheets() {
            return Err(vec![locked_sheets_problem()]);
        }

        let sheet_id = tab.sheet_id.clone();
        let own_settings = settings
            .into_iter()
            .map(|change| (sheet_id.clone(), change));

        Ok(Self::of_this_person(Change::Document(DocumentChanges {
            tabs: vec![TabChange::Add { place, tab }],
            settings: own_settings.collect(),
            ..DocumentChanges::default()
        })))
    }
}

/// What a protected sheet is asked about the change. For the look of columns, see
/// [`refused_formats`].
fn actions_of(change: &SettingsChange) -> Vec<SheetAction> {
    let of_lines = |formats: Option<SheetAction>, groups: bool| {
        let group = groups.then_some(SheetAction::GroupLines);
        formats.into_iter().chain(group).collect()
    };

    match change {
        SettingsChange::Rows(patches) => {
            let formats = patches.iter().any(|(_, patch)| formats_rows(patch));
            let groups = patches.iter().any(|(_, patch)| patch.group_depth.is_some());
            of_lines(formats.then_some(SheetAction::FormatRows), groups)
        }
        SettingsChange::Columns(patches) => {
            let formats = patches.iter().any(|(_, patch)| formats_columns(patch));
            let groups = patches.iter().any(|(_, patch)| patch.group_depth.is_some());
            of_lines(formats.then_some(SheetAction::FormatColumns), groups)
        }

        // No edit sets them yet. One that does has to split this: Excel wants only the
        // permission for columns when the width changes. The height isn't recorded.
        SettingsChange::LineDefaults(_) => {
            vec![SheetAction::FormatRows, SheetAction::FormatColumns]
        }
        SettingsChange::Filter(_) => vec![SheetAction::Filter],
        // Only programs see it.
        SettingsChange::ColumnNames(_)
        // Excel allows the next three on every protected sheet. Whoever may open the
        // workbook can take a protection off.
        | SettingsChange::Frozen(_)
        | SettingsChange::View(_)
        | SettingsChange::PageSetup(_)
        | SettingsChange::Protection(_) => Vec::new(),
    }
}

/// Collapsing a group hides its rows.
const fn formats_rows(patch: &RowPatch) -> bool {
    let RowPatch {
        height,
        is_hidden,
        group_depth: _,
        has_collapsed_group,
        format: _,
    } = patch;

    height.is_some() || is_hidden.is_some() || has_collapsed_group.is_some()
}

const fn formats_columns(patch: &ColumnPatch) -> bool {
    let ColumnPatch {
        width,
        width_fits_numbers,
        is_hidden,
        group_depth: _,
        has_collapsed_group,
        format: _,
        number_locale: _,
    } = patch;

    width.is_some()
        || width_fits_numbers.is_some()
        || is_hidden.is_some()
        || has_collapsed_group.is_some()
}
