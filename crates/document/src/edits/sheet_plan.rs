//! Edits that add, remove, rename, move, show and hide sheets.

use sheetwrite_base::number_conversion::usize_from_u32;

use crate::document::DocumentChanges;
use crate::edits::allowed_change::AllowedChange;
use crate::edits::edit::{NewSheet, SheetSettingsUpdate, TabColor, TabIndex};
use crate::edits::plan::Planner;
use crate::edits::problems::tab_problem;
use crate::edits::target::{sheet_called, Refusal};
use crate::edits::workbook::EditedSheet;
use crate::frozen_panes::{FrozenColumnCount, FrozenPanes, FrozenRowCount};
use crate::problem::{Problem, ProblemCode};
use crate::sheet_name::{SheetName, SheetNameFault};
use crate::sheet_settings::SettingsChange;
use crate::tabs::{SheetKind, SheetVisibility, Tab, TabChange};

impl Planner<'_> {
    pub(super) fn add_sheet(&mut self, new: &NewSheet) -> Result<(), Refusal> {
        let sheet_id = self.workbook.new_sheet_id();
        let settings = new.settings;
        let frozen = frozen_after(FrozenPanes::default(), settings);
        if new.kind == SheetKind::Dashboard && frozen != FrozenPanes::default() {
            let message = "A dashboard has no rows or columns to freeze.";
            return Err(Box::new(Problem::new(
                ProblemCode::SheetWithoutCells,
                message,
            )));
        }

        let mut tabs = self.workbook.tabs();
        let place = settings.tab_index.map_or(tabs.as_slice().len(), place_of);
        let added = vec![TabChange::Add {
            place,
            tab: Tab {
                sheet_id: sheet_id.clone(),
                name: accepted_name(&new.name)?,
                visibility: settings.visibility.unwrap_or(SheetVisibility::Visible),
                kind: new.kind,
                color: settings.color.and_then(TabColor::color),
            },
        }];
        tabs.change(added.clone()).map_err(tab_problem)?;

        let mut changes = DocumentChanges {
            tabs: added,
            ..DocumentChanges::default()
        };
        if frozen != FrozenPanes::default() {
            changes
                .settings
                .push((sheet_id, SettingsChange::Frozen(frozen)));
        }
        self.list
            .changes
            .push(AllowedChange::without_locks(changes));
        Ok(())
    }

    pub(super) fn remove_sheet(&mut self, sheet_name: &str) -> Result<(), Refusal> {
        let sheet = sheet_called(self.workbook, sheet_name)?;
        let removed = TabChange::Remove {
            sheet_id: sheet.sheet_id.clone(),
        };
        self.workbook
            .tabs()
            .change(vec![removed])
            .map_err(tab_problem)?;

        let given = &self.options.permissions;
        match AllowedChange::remove_sheet(&sheet, self.workbook, given) {
            Ok(allowed) => self.list.changes.push(allowed),
            Err(problems) => self.refuse(problems),
        }
        Ok(())
    }

    pub(super) fn update_sheet(
        &mut self,
        sheet_name: &str,
        name: Option<&str>,
        settings: SheetSettingsUpdate,
    ) -> Result<(), Refusal> {
        let sheet = sheet_called(self.workbook, sheet_name)?;
        let before = self.workbook.tabs();
        let mut after = before.clone();
        let changes = tab_changes(&sheet, name, settings)?;
        after.change(changes.clone()).map_err(tab_problem)?;

        let changes_tabs = after != before;
        if changes_tabs {
            let of_tabs = DocumentChanges {
                tabs: changes,
                ..DocumentChanges::default()
            };
            self.list
                .changes
                .push(AllowedChange::without_locks(of_tabs));
        }

        let frozen = frozen_after(self.workbook.frozen_panes(&sheet.sheet_id), settings);
        let changes_settings = self.add_settings(&sheet, SettingsChange::Frozen(frozen));
        if !changes_tabs && !changes_settings {
            let message = format!("The sheet {} already has these settings.", sheet.name);
            self.report(Problem::new(ProblemCode::NoChange, message));
        }
        Ok(())
    }
}

fn tab_changes(
    sheet: &EditedSheet,
    name: Option<&str>,
    settings: SheetSettingsUpdate,
) -> Result<Vec<TabChange>, Refusal> {
    let sheet_id = &sheet.sheet_id;
    let renamed = name.map(accepted_name).transpose()?;

    let mut changes = Vec::new();
    changes.extend(renamed.map(|new_name| TabChange::Rename {
        sheet_id: sheet_id.clone(),
        name: new_name,
    }));
    changes.extend(settings.tab_index.map(|index| TabChange::Move {
        sheet_id: sheet_id.clone(),
        place: place_of(index),
    }));
    changes.extend(settings.visibility.map(|visibility| TabChange::Show {
        sheet_id: sheet_id.clone(),
        visibility,
    }));
    changes.extend(settings.color.map(|color| TabChange::Paint {
        sheet_id: sheet_id.clone(),
        color: color.color(),
    }));

    Ok(changes)
}

const fn place_of(index: TabIndex) -> usize {
    usize_from_u32(index.get())
}

fn frozen_after(now: FrozenPanes, settings: SheetSettingsUpdate) -> FrozenPanes {
    let rows = settings.frozen_rows;
    let columns = settings.frozen_columns;

    FrozenPanes {
        rows: rows.map_or(now.rows, |count| FrozenRowCount::new(count.get())),
        columns: columns.map_or(now.columns, |count| FrozenColumnCount::new(count.get())),
    }
}

fn accepted_name(name: &str) -> Result<SheetName, Refusal> {
    SheetName::new(name).map_err(|fault| {
        let message = match fault {
            SheetNameFault::Blank => "A sheet needs a name.",
            SheetNameFault::TooLong => "A sheet's name has at most 31 characters.",
            SheetNameFault::ApostropheAtAnEnd => {
                "A sheet's name can't begin or end with an apostrophe."
            }
            SheetNameFault::ForbiddenCharacter => {
                "A sheet's name can't contain any of : \\ / ? * [ ]."
            }
        };
        let hint = "Choose a name that Excel accepts.";
        Box::new(Problem::new(ProblemCode::InvalidEdit, message).with_hint(hint))
    })
}
