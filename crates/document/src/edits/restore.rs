//! Brings an older version of a workbook back as one edit, or nothing of it.

use sheetwrite_base::Axis;

use crate::change::edit_part::EditPart;
use crate::change::{Change, ChangeRefusal};
use crate::document::{DocumentChanges, DocumentDifference};
use crate::edits::allowed_change::AllowedUndo;
use crate::edits::apply::{changed_since, OnRefusedCell, Permissions};
use crate::edits::apply_undo::{list_made, reference, UndoOptions};
use crate::edits::closed_cells::Asked;
use crate::edits::plan::PlannedList;
use crate::edits::problems::{change_problem, not_restored_problem, only_whole_restore_problem};
use crate::edits::result::EditResult;
use crate::edits::workbook::{UndoList, UndoableWorkbook};
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::object_type::ObjectType;
use crate::undo_steps::others_cells::OthersCells;

/// Something that differs between two versions and that a restore can't bring back yet. A
/// restore that has one is refused, so that nobody takes it for the older version. Each of them
/// goes when an edit can bring it back and its undo gives back everything that changed along
/// with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRestored {
    /// A sheet was added, removed, renamed, moved, hidden or shown.
    Tabs,
    /// Of a sheet: widths, heights, groups, titles, number formats of columns, protection.
    SheetSettings,
    Object(ObjectType),
    /// Rows that are hidden by hand or that a filter leaves out.
    HiddenRows,
    /// How cells without a format look.
    PlainStyle,
    /// How circular formulas are calculated.
    CalculationSettings,
    /// The relationships and measures between tables, and tables that only the model holds.
    DataModel,
    /// The saved values of linked workbooks.
    LinkedValues,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedDifferences {
    All,
    /// After a step that moved lines, which can't change the rest.
    WhatMovesWithLines,
}

/// An older version, beside the workbook `W` that is to be like it again.
pub trait OlderVersion<W> {
    fn sheet_ids(&self) -> Vec<SheetId>;

    /// What puts the rows or columns back that came, went or moved since.
    ///
    /// # Errors
    ///
    /// Why they can't be compared.
    fn lines_as_before(
        &self,
        workbook: &W,
        sheet_id: &SheetId,
        axis: Axis,
    ) -> Result<Vec<Change>, ChangeRefusal>;

    fn document_difference(&self, workbook: &W) -> DocumentDifference;

    /// Of everything that the workbook holds beside its document and its cells.
    fn other_differences(&self, workbook: &W, asked: AskedDifferences) -> Vec<NotRestored>;

    /// # Errors
    ///
    /// Why the cells can't be compared.
    fn cells_as_before(
        &self,
        workbook: &mut W,
        sheet_id: &SheetId,
    ) -> Result<Vec<Change>, ChangeRefusal>;
}

/// Why nothing is restored.
enum NotMade {
    Refused(ChangeRefusal),
    /// The list has the problems already.
    Listed,
}

impl From<ChangeRefusal> for NotMade {
    fn from(refusal: ChangeRefusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Of `options`, a restore can't leave out refused cells: what is left would be no version
/// that ever was.
pub fn apply_restore<W: UndoableWorkbook>(
    version: &impl OlderVersion<W>,
    mut workbook: W,
    options: &UndoOptions,
) -> EditResult {
    let revision_before = workbook.local_revision();
    let mut list = PlannedList::default();
    if let Some(problem) = changed_since(options.expected_local_revision, &workbook) {
        list.refuse(problem);
    } else if options.on_refused_cell == OnRefusedCell::Skip {
        list.refuse(only_whole_restore_problem());
    }
    if list.is_refused {
        workbook.take_back();
        return EditResult::new(list, revision_before);
    }

    let made = make_as_before(version, &mut workbook, &options.permissions, &mut list);
    let finished = match made {
        Ok(()) if list.has_changes() => workbook.finish(UndoList::Added),
        Ok(()) | Err(NotMade::Listed) => {
            workbook.take_back();
            Ok(revision_before)
        }
        Err(NotMade::Refused(refusal)) => {
            workbook.take_back();
            Err(refusal)
        }
    };

    match finished {
        Ok(revision) => EditResult::new(list, revision),
        Err(refusal) => {
            list.refuse(change_problem(refusal));
            EditResult::new(list, revision_before)
        }
    }
}

/// Lines, then the marks of spills, then cells: each compares what the ones before it left.
fn make_as_before<W: UndoableWorkbook>(
    version: &impl OlderVersion<W>,
    workbook: &mut W,
    permissions: &Permissions,
    list: &mut PlannedList,
) -> Result<(), NotMade> {
    let mut written = OthersCells::default();
    let sheets = version.sheet_ids();
    if version.document_difference(workbook).has_other_tabs {
        return refuse(&[NotRestored::Tabs], list);
    }
    // Asked before the first step and after each one that moves lines. The undo wouldn't give
    // back what a step changed of it, also when a later one changes it back.
    let differences = version.other_differences(workbook, AskedDifferences::All);
    refuse(&differences, list)?;

    for sheet_id in &sheets {
        for axis in [Axis::Row, Axis::Column] {
            for change in version.lines_as_before(workbook, sheet_id, axis)? {
                make_allowed([change], workbook, permissions, list, &mut written)?;
                let moved = AskedDifferences::WhatMovesWithLines;
                refuse(&version.other_differences(workbook, moved), list)?;
            }
        }
    }

    let difference = version.document_difference(workbook);
    refuse(&not_restored_of(&difference), list)?;
    if !difference.objects.is_empty() {
        let marks = Change::Document(DocumentChanges::from(difference.objects));
        make_allowed([marks], workbook, permissions, list, &mut written)?;
    }

    // Those of all sheets are asked together. Otherwise a cell of the first sheet that closes
    // cells of the second would be back before they are asked.
    let mut cells = Vec::new();
    for sheet_id in &sheets {
        cells.extend(version.cells_as_before(workbook, sheet_id)?);
    }
    make_allowed(cells, workbook, permissions, list, &mut written)?;

    let areas = written.areas().into_iter();
    list.written_cells = areas.map(|cells| reference(&cells, workbook)).collect();
    Ok(())
}

/// Each kind once.
fn not_restored_of(difference: &DocumentDifference) -> Vec<NotRestored> {
    let mut found = Vec::new();
    if difference.has_other_settings {
        found.push(NotRestored::SheetSettings);
    }
    for kind in refused_kinds(&difference.objects) {
        let object = NotRestored::Object(kind);
        if !found.contains(&object) {
            found.push(object);
        }
    }
    found
}

fn refused_kinds(objects: &ObjectChanges) -> impl Iterator<Item = ObjectType> + '_ {
    let kinds = objects.iter().map(|(key, _)| key.object_type);
    kinds.filter(|kind| match kind {
        // They say what the cells show already.
        ObjectType::SpillHolder => false,
        ObjectType::Table
        | ObjectType::Note
        | ObjectType::Link
        | ObjectType::Merge
        | ObjectType::ProtectedRange
        | ObjectType::ValidationRule
        | ObjectType::ConditionalFormat
        | ObjectType::DefinedName
        | ObjectType::NamedView
        | ObjectType::Picture
        | ObjectType::SparklineGroup
        | ObjectType::Chart
        | ObjectType::Slicer
        | ObjectType::Timeline
        | ObjectType::DashboardItem
        | ObjectType::Relationship
        | ObjectType::Measure
        | ObjectType::CalculatedColumn
        | ObjectType::DateTable
        | ObjectType::Hierarchy
        | ObjectType::StoredTable
        | ObjectType::SavedQuery
        | ObjectType::Pivot => true,
    })
}

/// With one problem for each of `kinds`. Without any, everything goes on.
fn refuse(kinds: &[NotRestored], list: &mut PlannedList) -> Result<(), NotMade> {
    if kinds.is_empty() {
        return Ok(());
    }

    list.forget_changes();
    list.refuse_all(kinds.iter().copied().map(not_restored_problem).collect());
    Err(NotMade::Listed)
}

/// Lines are asked one after the other, each when the ones before it are made. Changes that
/// stay in place are asked together, before the first of them is made.
fn make_allowed(
    changes: impl IntoIterator<Item = Change>,
    workbook: &mut impl UndoableWorkbook,
    permissions: &Permissions,
    list: &mut PlannedList,
    written: &mut OthersCells,
) -> Result<(), NotMade> {
    for part in EditPart::of_edit(changes) {
        let answer = AllowedUndo::ask(part, workbook, &Asked::for_edit(permissions))?;
        if !answer.problems.is_empty() {
            list.forget_changes();
            list.refuse_all(answer.problems);
            return Err(NotMade::Listed);
        }
        if let Some(allowed) = answer.allowed {
            list_made(&allowed, workbook, list, written);
            workbook.make_undo(allowed)?;
        }
    }
    Ok(())
}
