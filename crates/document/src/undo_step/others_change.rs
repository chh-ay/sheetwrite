//! What somebody else did, as far as a step that waits has to know it.

use std::rc::Rc;

use sheetwrite_base::{LineShift, Shift};

use super::tabs::MadeTabChange;
use crate::cell_block::builder::BlockParts;
use crate::change::{CellChange, Change, MoveChange};
use crate::document::DocumentChanges;
use crate::ids::SheetId;
use crate::object::change::ObjectKey;
use crate::record::ChangedFields;
use crate::sheet_area::SheetArea;
use crate::sheet_settings::SettingsChange;
use crate::tabs::Tabs;
use crate::undo_steps::others_cells::OthersCells;
use crate::workbook_settings::WorkbookChange;

/// Somebody else's change as a step sees it. Of cells and objects it's only where they are.
#[derive(Clone, Debug)]
pub enum OthersChange {
    Lines {
        sheet: SheetId,
        edit: LineShift,
    },
    /// Cells that were cut, pushed or sorted. Saved formulas follow them.
    Moved(MoveChange),
    /// Cells that were moved, but it can't be told where from without a newer edit of mine. A
    /// saved formula that reads them stays out.
    Untraced(Rc<OthersCells>),
    Cells {
        cells: Rc<OthersCells>,
        written: BlockParts,
    },
    Object {
        key: ObjectKey,
        /// `None` when it was added, replaced or removed.
        fields: Option<ChangedFields>,
        /// Whether it can be on other cells now.
        has_new_place: bool,
    },
    Settings {
        sheet: SheetId,
        change: SettingsChange,
    },
    Workbook(WorkbookChange),
    Tab(MadeTabChange),
}

impl OthersChange {
    #[must_use]
    pub fn cells(areas: impl IntoIterator<Item = SheetArea>) -> Self {
        Self::written(areas, BlockParts::ContentAndStyles)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Cells { cells, .. } if cells.is_empty())
    }

    pub(super) fn written(areas: impl IntoIterator<Item = SheetArea>, written: BlockParts) -> Self {
        Self::Cells {
            cells: Rc::new(areas.into_iter().collect()),
            written,
        }
    }

    /// Those of changes that were made to a workbook with these tabs.
    #[must_use]
    pub fn of_all(changes: &[Change], tabs: &Tabs) -> Vec<Self> {
        let mut tabs_then = tabs.clone();
        let parts = changes.iter();
        parts
            .flat_map(|change| Self::of(change, &mut tabs_then))
            .collect()
    }

    /// A cut or a sort counts as written cells: a step aims at rows and columns, not at
    /// what is in them. `tabs` are those from before the change, and then those after it.
    pub(super) fn of(change: &Change, tabs: &mut Tabs) -> Vec<Self> {
        match change {
            Change::Move(MoveChange::Shift {
                sheet,
                shift: Shift::Lines(edit),
            }) => vec![Self::Lines {
                sheet: sheet.clone(),
                edit: *edit,
            }],
            Change::Move(moved) => vec![Self::Moved(moved.clone())],
            Change::Cells(CellChange::FollowedFormulas { .. }) => Vec::new(),
            Change::Cells(cells) => vec![Self::written(change.touched_areas(), cells.parts())],
            Change::Document(changes) => Self::of_document(changes, tabs),
        }
    }

    fn of_document(changes: &DocumentChanges, tabs: &mut Tabs) -> Vec<Self> {
        let DocumentChanges {
            workbook,
            tabs: tab_changes,
            settings,
            objects,
            patches,
        } = changes;
        let whole = objects.iter().map(|(key, _)| Self::Object {
            key: key.clone(),
            fields: None,
            has_new_place: true,
        });
        let changed = patches.iter().map(|patch| Self::Object {
            key: patch.key(),
            fields: Some(patch.fields().clone()),
            has_new_place: patch.has_its_place(),
        });
        let of_sheets = settings.iter().map(|(sheet, own)| Self::Settings {
            sheet: sheet.clone(),
            change: own.clone(),
        });

        let of_workbook = workbook.iter().cloned().map(Self::Workbook);
        let of_tabs = MadeTabChange::all(tab_changes, tabs).into_iter();
        of_workbook
            .chain(of_tabs.map(Self::Tab))
            .chain(of_sheets)
            .chain(whole)
            .chain(changed)
            .collect()
    }
}
