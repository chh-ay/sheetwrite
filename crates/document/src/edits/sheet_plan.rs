//! Edits that add, remove, rename, move, show and hide sheets, and those of the workbook's
//! own settings.

use crate::edits::edit::{NewSheet, SheetSettingsUpdate, TabColor, WorkbookSettingsUpdate};
use crate::edits::locks::allowed_change::AllowedChange;
use crate::edits::locks::closed_cells::Asked;
use crate::edits::plan::Planner;
use crate::edits::problems::tab_problem;
use crate::edits::target::{sheet_called, Refusal};
use crate::edits::workbook::EditedSheet;
use crate::frozen_panes::{FrozenColumnCount, FrozenPanes, FrozenRowCount};
use crate::problem::{Problem, ProblemCode};
use crate::sheet_name::{SheetName, SheetNameFault};
use crate::sheet_settings::SettingsChange;
use crate::tabs::{SheetKind, SheetVisibility, Tab, TabChange, TabIndex};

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
        let place = settings
            .tab_index
            .map_or(tabs.as_slice().len(), TabIndex::place);
        let tab = Tab {
            sheet_id,
            name: accepted_name(&new.name)?,
            visibility: settings.visibility.unwrap_or(SheetVisibility::Visible),
            kind: new.kind,
            color: settings.color.and_then(TabColor::color),
        };
        let added = TabChange::Add {
            place,
            tab: tab.clone(),
        };
        tabs.change(vec![added]).map_err(tab_problem)?;

        let freezes = frozen != FrozenPanes::default();
        let own_settings = freezes.then_some(SettingsChange::Frozen(frozen));
        let changes = own_settings.into_iter().collect();
        match AllowedChange::new_sheet(place, tab, changes, self.workbook) {
            Ok(allowed) => self.list.changes.push(allowed),
            Err(problems) => self.refuse(problems),
        }
        Ok(())
    }

    pub(super) fn remove_sheet(&mut self, sheet_name: &str) -> Result<(), Refusal> {
        let sheet = sheet_called(self.workbook, sheet_name)?;
        let removed = vec![TabChange::Remove {
            sheet_id: sheet.sheet_id.clone(),
        }];
        self.workbook
            .tabs()
            .change(removed.clone())
            .map_err(tab_problem)?;

        self.keep_tabs(&sheet, removed);
        Ok(())
    }

    fn keep_tabs(&mut self, sheet: &EditedSheet, changes: Vec<TabChange>) {
        let asked = Asked::for_edit(&self.options.permissions);
        match AllowedChange::tabs(sheet, changes, self.workbook, &asked) {
            Ok(allowed) => self.list.changes.push(allowed),
            Err(problems) => self.refuse(problems),
        }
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
            self.keep_tabs(&sheet, changes);
        }

        let frozen = frozen_after(self.workbook.frozen_panes(&sheet.sheet_id), settings);
        let changes_settings = self.add_settings(&sheet, SettingsChange::Frozen(frozen));
        if !changes_tabs && !changes_settings {
            let message = format!("The sheet {} already has these settings.", sheet.name);
            self.report(Problem::new(ProblemCode::NoChange, message));
        }
        Ok(())
    }

    pub(super) fn update_workbook(&mut self, settings: WorkbookSettingsUpdate) {
        let now = self.workbook.calculation();
        let after = settings.applied_to(now);
        if after == now {
            let message = "The workbook already has these settings.";
            self.report(Problem::new(ProblemCode::NoChange, message));
            return;
        }

        self.list.changes.push(AllowedChange::calculation(after));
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
        place: index.place(),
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
