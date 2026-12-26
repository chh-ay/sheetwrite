//! Brings an older version of a workbook back as one edit, or nothing of it.

use sheetwrite_base::Axis;

use crate::change::edit_part::EditPart;
use crate::change::{Change, ChangeRefusal};
use crate::document::{DocumentChanges, DocumentDifference};
use crate::edits::allowed_change::AllowedUndo;
use crate::edits::apply::{changed_since, OnRefusedCell, Permissions};
use crate::edits::apply_undo::{list_made, reference, UndoOptions};
use crate::edits::closed_cells::{closed_ranges, Asked};
use crate::edits::plan::PlannedList;
use crate::edits::problems::{change_problem, closed_sheet_problem, not_restored_problem};
use crate::edits::result::EditResult;
use crate::edits::workbook::{UndoList, UndoableWorkbook};
use crate::ids::{ObjectScope, SheetId};
use crate::object_type::ObjectType;
use crate::problem::Problem;
use crate::undo_steps::others_cells::OthersCells;

/// Something that differs between two versions and that no edit can bring back yet. A
/// restore that has one is refused, so that nobody takes it for the older version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRestored {
    /// A sheet was added, removed, renamed, moved, hidden or shown.
    Tabs,
    /// Of a sheet: widths, heights, groups, titles, number formats of columns, protection.
    SheetSettings,
    Object(ObjectType),
    /// How cells without a format look.
    PlainStyle,
    /// How circular formulas are calculated.
    CalculationSettings,
    /// The relationships and measures between tables, and tables that only the model holds.
    DataModel,
}

/// What two versions have beside their cells, as a restore sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionDifference {
    pub changes: DocumentChanges,
    pub not_restored: Vec<NotRestored>,
}

impl From<DocumentDifference> for VersionDifference {
    fn from(found: DocumentDifference) -> Self {
        let mut difference = Self::default();
        if found.has_other_tabs {
            difference.add(NotRestored::Tabs);
        }
        if found.has_other_settings {
            difference.add(NotRestored::SheetSettings);
        }
        let kinds = found.objects.iter().map(|(key, _)| key.object_type);
        for kind in kinds.filter(|&kind| !AllowedUndo::brings_back_kind(kind)) {
            difference.add(NotRestored::Object(kind));
        }

        difference.changes = found.objects.into();
        difference
    }
}

impl VersionDifference {
    /// Each kind once.
    pub fn add(&mut self, kind: NotRestored) {
        if !self.not_restored.contains(&kind) {
            self.not_restored.push(kind);
        }
    }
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

    /// Asked once the lines are back, because objects move with them.
    fn difference_from(&self, workbook: &W) -> VersionDifference;

    /// Asked once the objects are back, because some of them fill cells.
    ///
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
        list.refuse(change_problem(ChangeRefusal::NotMadeHere));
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

/// Lines, then objects, then cells: each of them compares what the ones before it left.
fn make_as_before<W: UndoableWorkbook>(
    version: &impl OlderVersion<W>,
    workbook: &mut W,
    permissions: &Permissions,
    list: &mut PlannedList,
) -> Result<(), NotMade> {
    let mut written = OthersCells::default();
    let sheets = version.sheet_ids();
    // First, or a sheet that is gone would be reported as one that nobody knows.
    refuse_what_stays(
        &version.difference_from(workbook),
        &[NotRestored::Tabs],
        list,
    )?;

    for sheet_id in &sheets {
        for axis in [Axis::Row, Axis::Column] {
            for change in version.lines_as_before(workbook, sheet_id, axis)? {
                make_allowed([change], workbook, permissions, list, &mut written)?;
            }
        }
    }

    let difference = version.difference_from(workbook);
    refuse_what_stays(&difference, &difference.not_restored, list)?;
    if !difference.changes.is_empty() {
        let closed = closed_sheets(&difference.changes, workbook, permissions);
        if !closed.is_empty() {
            list.forget_changes();
            list.refuse_all(closed);
            return Err(NotMade::Listed);
        }
        let objects = Change::Document(difference.changes);
        make_allowed([objects], workbook, permissions, list, &mut written)?;
    }

    for sheet_id in &sheets {
        let cells = version.cells_as_before(workbook, sheet_id)?;
        make_allowed(cells, workbook, permissions, list, &mut written)?;
    }

    let areas = written.areas().into_iter();
    list.written_cells = areas.map(|cells| reference(&cells, workbook)).collect();
    Ok(())
}

/// One problem for each of `asked` that differs.
fn refuse_what_stays(
    difference: &VersionDifference,
    asked: &[NotRestored],
    list: &mut PlannedList,
) -> Result<(), NotMade> {
    let stays = asked
        .iter()
        .filter(|kind| difference.not_restored.contains(kind));
    let problems: Vec<_> = stays.map(|&kind| not_restored_problem(kind)).collect();
    if problems.is_empty() {
        return Ok(());
    }

    list.forget_changes();
    list.refuse_all(problems);
    Err(NotMade::Listed)
}

/// Each part is asked when the ones before it are made: their cells can hold what a lock of
/// this one reads.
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

/// Stricter than an edit of one object: whoever lacks a permission on a sheet restores none of
/// its objects. The marks of spills belong to nobody.
fn closed_sheets(
    changes: &DocumentChanges,
    workbook: &impl UndoableWorkbook,
    permissions: &Permissions,
) -> Vec<Problem> {
    let own = changes.objects.iter();
    let mut scopes: Vec<_> = own
        .filter(|(key, _)| key.object_type != ObjectType::SpillHolder)
        .filter_map(|(key, _)| match &key.scope {
            ObjectScope::Sheet(sheet_id) => Some(sheet_id),
            ObjectScope::Workbook => None,
        })
        .collect();
    scopes.dedup();

    let asked = Asked::for_edit(permissions);
    let closed = scopes.into_iter().filter_map(|sheet_id| {
        let sheet = workbook.sheet_with_id(sheet_id)?;
        let is_closed = workbook.sheet_protection(sheet_id).is_some()
            || !closed_ranges(workbook, &asked, sheet_id, &[sheet.whole]).is_empty();
        is_closed.then(|| closed_sheet_problem(&sheet))
    });
    closed.collect()
}
