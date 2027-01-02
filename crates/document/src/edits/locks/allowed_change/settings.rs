//! Changes of tabs and of what sheets have besides their cells and objects.

use sheetwrite_base::Lines;

use super::AllowedChange;
use crate::change::Change;
use crate::document::DocumentChanges;
use crate::edits::locks::closed_cells::{
    refused_by_ranges, refused_formats, refused_on_sheet, Asked, FormatWish,
};
use crate::edits::problems::{locked_sheets_problem, RefusedCells};
use crate::edits::workbook::{EditedSheet, ProtectedWorkbook};
use crate::line_settings::{ColumnPatch, RowPatch};
use crate::problem::Problem;
use crate::sheet_protection::SheetAction;
use crate::sheet_settings::SettingsChange;
use crate::style::Style;
use crate::tabs::{Tab, TabChange};
use crate::undo_step::already_closed::Closer;
use crate::workbook_settings::{CalculationSettings, WorkbookChange};

impl AllowedChange {
    /// # Errors
    ///
    /// The reasons of [`refused_settings`].
    pub(in crate::edits) fn settings(
        sheet: &EditedSheet,
        change: SettingsChange,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Self, Vec<Problem>> {
        all_open(refused_settings(sheet, &change, workbook, asked))?;

        Ok(Self::of_this_person(Change::Document(DocumentChanges {
            settings: vec![(sheet.sheet_id.clone(), change)],
            ..DocumentChanges::default()
        })))
    }

    /// `changes` are all of this sheet's tab.
    ///
    /// # Errors
    ///
    /// The reasons of [`refused_tabs`].
    pub(in crate::edits) fn tabs(
        sheet: &EditedSheet,
        changes: Vec<TabChange>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Self, Vec<Problem>> {
        all_open(refused_tabs(sheet, &changes, workbook, asked))?;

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
        all_open(refused_structure(workbook).into_iter().collect())?;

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

fn all_open(refused: Vec<RefusedCells>) -> Result<(), Vec<Problem>> {
    if refused.is_empty() {
        return Ok(());
    }
    Err(refused.into_iter().map(|cells| cells.problem).collect())
}

/// Locked cells are closed for their content and their format. Heights, widths, hidden and
/// frozen lines change neither, so beside a locked cell they can still change. A sheet that
/// is protected as a whole says itself what it allows.
pub(super) fn refused_settings(
    sheet: &EditedSheet,
    change: &SettingsChange,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let actions = actions_of(change).into_iter();
    let on_sheet = actions.filter_map(|action| refused_on_sheet(sheet, action, workbook, asked));
    let mut refused: Vec<_> = on_sheet.collect();

    for (lines, wish) in restyled_lines(change) {
        let areas = [sheet.whole.with_lines(lines)];
        refused.extend(refused_formats(sheet, &areas, workbook, asked, wish));
    }
    refused
}

/// As in Excel, a sheet that is protected as a whole can be removed, though its rows can't:
/// its protection guards what is on it, and that of the workbook guards the tabs. A protected
/// range that closes one of its cells keeps the sheet.
pub(super) fn refused_tabs(
    sheet: &EditedSheet,
    changes: &[TabChange],
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    if let Some(locked) = refused_structure(workbook) {
        return vec![locked];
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
    if !removes_cells {
        return Vec::new();
    }
    refused_by_ranges(sheet, &[sheet.whole], workbook, asked)
}

/// A protected workbook keeps its tabs, whatever is on their sheets.
pub(super) fn refused_structure(workbook: &dyn ProtectedWorkbook) -> Option<RefusedCells> {
    workbook.locks_sheets().then(|| RefusedCells {
        problem: locked_sheets_problem(),
        areas: Vec::new(),
        closer: Closer::ProtectedWorkbook,
    })
}

/// The lines whose cells get another look, and what is wanted for it.
fn restyled_lines(change: &SettingsChange) -> Vec<(Lines, FormatWish<'_>)> {
    match change {
        SettingsChange::Rows(patches) => {
            let all = patches.iter();
            all.filter_map(|(lines, patch)| {
                let format = patch.format.as_ref()?;
                Some((lines, format_wish(format.as_deref())))
            })
            .collect()
        }
        SettingsChange::Columns(patches) => {
            let all = patches.iter();
            all.filter_map(|(lines, patch)| {
                let format = patch.format.as_ref();
                let of_format = format.map(|own| format_wish(own.as_deref()));
                let of_locale = patch.number_locale.as_ref().map(|_| FormatWish::KeepsLocks);
                Some((lines, of_format.or(of_locale)?))
            })
            .collect()
        }
        SettingsChange::ColumnNames(_)
        | SettingsChange::LineDefaults(_)
        | SettingsChange::View(_)
        | SettingsChange::Frozen(_)
        | SettingsChange::Filter(_)
        | SettingsChange::Sort(_)
        | SettingsChange::PageSetup(_)
        | SettingsChange::Protection(_) => Vec::new(),
    }
}

fn format_wish(format: Option<&Style>) -> FormatWish<'_> {
    format.map_or(FormatWish::Clear, FormatWish::Change)
}

/// What a protected sheet is asked about the change. For the look of lines, see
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
        SettingsChange::Sort(_) => vec![SheetAction::Sort],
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
