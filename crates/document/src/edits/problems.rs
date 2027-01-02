//! What the planner tells people about cells it can't change.

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::change::{ChangeRefusal, NoRoom};
use crate::document::DocumentRefusal;
use crate::edits::edit::EditAction;
use crate::edits::locks::closed_cells::{ClosedBy, ClosedCells};
use crate::edits::target::Refusal;
use crate::edits::workbook::{
    CalculatedCells, EditedSheet, EntryNote, LockState, NoOrder, NoTyping, UndoableWorkbook,
};
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::problem::{Places, Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;
use crate::sheet_protection::SheetAction;
use crate::tabs::{TabRefusal, Tabs};
use crate::undo_step::already_closed::Closer;
use crate::undo_step::BesideOthers;

/// A rule with more refused places than this gives one problem that counts them.
pub(super) const PLACES_LISTED_MAX: usize = 1_000;

/// Cells that an edit may not change for one reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RefusedCells {
    /// Names the first of the areas and counts them.
    pub(super) problem: Problem,
    pub(super) areas: Vec<Area>,
    pub(super) closer: Closer,
}

pub(super) fn not_possible_problem(action: EditAction) -> Problem {
    Problem::new(
        ProblemCode::EditNotSupported,
        format!("The edit {} isn't possible here yet.", action.word()),
    )
}

/// Why the workbook doesn't answer what the plan of an edit asks.
pub(super) fn no_answer_problem(action: EditAction, refusal: ChangeRefusal) -> Problem {
    if refusal == ChangeRefusal::NotMadeHere {
        not_possible_problem(action)
    } else {
        change_problem(refusal)
    }
}

pub(super) fn no_typing_problem(
    action: EditAction,
    reason: NoTyping,
    cells: A1Reference,
) -> Problem {
    let problem = match reason {
        NoTyping::Refused(refusal) => no_answer_problem(action, refusal),
        NoTyping::UnknownLocale(locale) => Problem::new(
            ProblemCode::EditNotSupported,
            format!("How numbers are typed in the number locale \"{locale}\" isn't known here."),
        )
        .with_hint(
            "Write the value itself with writeCells, or give the column another number locale.",
        ),
    };

    problem.at(cells)
}

/// One entry for each code, however many places there are.
pub(super) fn refused_by_reason(
    range: &ProtectedRange,
    sheet: &EditedSheet,
    places: &[ClosedCells],
    formulas: &dyn FormulaReferences,
) -> Vec<RefusedCells> {
    let mut refused: Vec<RefusedCells> = Vec::new();
    for place in places {
        let code = place.reason.code();
        match refused.iter_mut().find(|same| same.problem.code == code) {
            Some(same) => same.areas.push(place.area),
            None => refused.push(RefusedCells {
                problem: closed_problem(range, sheet, place, formulas),
                areas: vec![place.area],
                closer: Closer::Range(range.id.clone()),
            }),
        }
    }

    for RefusedCells { problem, areas, .. } in &mut refused {
        count_places(problem, sheet, areas);
    }

    refused
}

/// `None` without such cells.
pub(super) fn entry_problem(
    note: EntryNote,
    sheet: &EditedSheet,
    areas: &[Area],
) -> Option<Problem> {
    let first = A1Reference::new(Some(&sheet.name), *areas.first()?);
    let (code, message) = match note {
        EntryNote::LostDigits => (
            ProblemCode::LostDigits,
            "A number holds 15 digits, so the digits after those became 0.",
        ),
        EntryNote::LikeASum => (
            ProblemCode::CalculatedLikeASum,
            "This was calculated like a sum.",
        ),
    };
    let mut problem = Problem::new(code, message).at(first);
    count_places(&mut problem, sheet, areas);
    Some(problem)
}

fn count_places(problem: &mut Problem, sheet: &EditedSheet, areas: &[Area]) {
    if areas.len() > 1 {
        problem.count = u32_from_usize(areas.len());
        problem.places = Some(Places::on_sheet(&sheet.name, areas));
    }
}

/// `None` without such cells.
pub(super) fn locked_by_format_problem(
    sheet: &EditedSheet,
    areas: Vec<Area>,
) -> Option<RefusedCells> {
    let reference = A1Reference::new(Some(&sheet.name), *areas.first()?);
    let message = format!(
        "{reference} is locked, and the sheet {} is protected.",
        sheet.name
    );
    let mut problem = Problem::new(ProblemCode::ProtectedSheet, message)
        .with_hint("Take the protection off the sheet, or write to cells that aren't locked.")
        .at(reference);

    count_places(&mut problem, sheet, &areas);
    Some(RefusedCells {
        problem,
        areas,
        closer: Closer::ProtectedSheet,
    })
}

/// `None` without an area.
pub(super) fn opened_cells_problem(sheet: &EditedSheet, areas: &[Area]) -> Option<Problem> {
    let reference = A1Reference::new(Some(&sheet.name), *areas.first()?);
    let message = format!(
        "This would open {reference}: a lock reads cells that are closed themselves, and it would \
         find something else there."
    );
    let mut problem = Problem::new(ProblemCode::Locked, message)
        .with_hint(
            "Leave the closed cells, names and tables that it reads as they are, or ask who \
             protected them.",
        )
        .at(reference);

    count_places(&mut problem, sheet, areas);
    Some(problem)
}

/// `None` without such cells.
pub(super) fn changed_locks_problem(sheet: &EditedSheet, areas: Vec<Area>) -> Option<RefusedCells> {
    let reference = A1Reference::new(Some(&sheet.name), *areas.first()?);
    let message = format!(
        "The sheet {} is protected, so nobody can change whether {reference} is locked or hides \
         its formula.",
        sheet.name
    );
    let mut problem = Problem::new(ProblemCode::ProtectedSheet, message)
        .with_hint("Take the protection off the sheet, or leave protection out of the style.")
        .at(reference);

    count_places(&mut problem, sheet, &areas);
    Some(RefusedCells {
        problem,
        areas,
        closer: Closer::ProtectedSheet,
    })
}

pub(super) fn sheet_problem(sheet: &EditedSheet, action: SheetAction) -> Problem {
    let what = match action {
        SheetAction::FormatCells => "formatting cells",
        SheetAction::FormatRows => "formatting rows",
        SheetAction::FormatColumns => "formatting columns",
        SheetAction::InsertRows => "inserting rows",
        SheetAction::InsertColumns => "inserting columns",
        SheetAction::DeleteRows => "deleting rows",
        SheetAction::DeleteColumns => "deleting columns",
        SheetAction::MoveLines => "moving rows or columns",
        SheetAction::PushCells => "inserting or deleting single cells",
        SheetAction::Sort => "sorting",
        SheetAction::Filter => "filtering",
        SheetAction::MergeCells => "merging cells",
        SheetAction::SetValidationRules => "setting validation rules",
        SheetAction::ChangeTables => "changing tables",
        SheetAction::InsertLinks => "inserting links",
        SheetAction::GroupLines => "grouping rows and columns",
        SheetAction::EditObjects => "changing notes, charts and pictures",
        SheetAction::ChangePivots => "changing pivot tables",
    };

    let message = format!(
        "The sheet {} is protected and doesn't allow {what}.",
        sheet.name
    );
    Problem::new(ProblemCode::ProtectedSheet, message)
        .with_hint("Take the protection off the sheet first.")
}

fn closed_problem(
    range: &ProtectedRange,
    sheet: &EditedSheet,
    place: &ClosedCells,
    formulas: &dyn FormulaReferences,
) -> Problem {
    let reference = A1Reference::new(Some(&sheet.name), place.area);
    let label = range.label.as_ref().map(|label| label.as_str());
    let named = label.map_or_else(
        || "a protected range".to_owned(),
        |name| format!("the protected range {name}"),
    );
    let permission = range.permission.as_ref().map(|needed| needed.as_str());
    let or_permission = permission.map_or_else(String::new, |needed| {
        format!(", or add \"{needed}\" to the workbook's permissions")
    });

    let locked = |says: &str| {
        // As the first of these cells reads it.
        let formula = range.locked_when.as_ref().map_or_else(String::new, |lock| {
            formulas.formula_in(lock, range.areas.first_cell(), place.area.first())
        });
        Problem::new(
            place.reason.code(),
            format!("{reference} is locked by {named}, because {formula} {says}."),
        )
        .with_hint(format!("Write to other cells{or_permission}."))
    };
    let problem = match place.reason {
        ClosedBy::Range => Problem::new(place.reason.code(), format!("{reference} is in {named}."))
            .with_hint(match permission {
                Some(_) => format!("Write outside {reference}{or_permission}."),
                None => format!(
                    "Write outside {reference}, or remove the range first. Everyone can, because it has no permission."
                ),
            }),
        ClosedBy::Lock(LockState::Open | LockState::Locked) => locked("is true"),
        ClosedBy::Lock(LockState::Text) => locked("gives a text and not TRUE or FALSE"),
        ClosedBy::Lock(LockState::Error(error)) => locked(&format!("gives {}", error.shown_text())),
        ClosedBy::Lock(LockState::NotLoaded) => Problem::new(
            place.reason.code(),
            format!("Whether {named} locks {reference} depends on cells that aren't loaded yet."),
        ),
        ClosedBy::LockOfUnknownCells => locked("doesn't name each cell that it reads").with_hint(
            "Write the cells in the formula, as in =$H2=\"Done\", without a table, a name or \
                 a function such as INDIRECT or ROW.",
        ),
        ClosedBy::LockOfOtherLines => locked("reads another row or column than that of the cell")
            .with_hint("Write a $ before the column that all cells of a row read, as in $H2."),
    };

    problem.at(reference).about(ProblemObject {
        object_type: ObjectType::ProtectedRange,
        id: range.id.clone(),
        name: label.map(str::to_owned),
    })
}

pub(super) fn fixed_problem(cells: CalculatedCells, sheet: &EditedSheet) -> Problem {
    match cells {
        CalculatedCells::Pivot { id, area } => {
            let reference = A1Reference::new(Some(&sheet.name), area);
            let message = format!("{reference} shows a pivot table.");
            let object = id.map(|pivot_id| ProblemObject {
                object_type: ObjectType::Pivot,
                id: pivot_id,
                name: None,
            });
            Problem {
                object,
                ..Problem::new(ProblemCode::PivotOutput, message).at(reference)
            }
        }
        CalculatedCells::Spill { area } => {
            let reference = A1Reference::new(Some(&sheet.name), area);
            let message = format!("One formula fills all of {reference}.");
            Problem::new(ProblemCode::SplitsSpill, message).at(reference)
        }
    }
}

/// Cells that an undo leaves as they are: somebody else wrote them since, or an undo of a newer
/// edit had to leave them out.
pub(super) fn changed_by_other(sheet: &EditedSheet, areas: &[Area]) -> Option<Problem> {
    changed_by_other_as(sheet, areas, |reference| {
        format!("{reference} stays as it is, because a newer change is in it or beside it.")
    })
}

/// Somebody else has removed or changed everything that a step was about.
#[must_use]
pub fn nothing_left_to_undo() -> Problem {
    Problem::new(
        ProblemCode::ChangedByOther,
        "Nothing of this edit is left to undo: somebody else has deleted its cells or changed \
         what it changed."
            .to_owned(),
    )
}

/// The rest of the step is still made. What is gone has no address any more.
pub(super) fn partly_gone() -> Problem {
    Problem::new(
        ProblemCode::ChangedByOther,
        "A part of this edit doesn't come back: somebody else has deleted it since.".to_owned(),
    )
}

/// Cells that an undo can't move back.
pub(super) fn torn_by_other(sheet: &EditedSheet, areas: &[Area]) -> Option<Problem> {
    changed_by_other_as(sheet, areas, |reference| {
        format!(
            "The cells of {reference} were moved, and somebody else has changed rows or columns \
             among them since. So they stay as they are."
        )
    })
}

/// Cells of somebody else that read a sheet which an undo would remove.
pub(super) fn read_by_other(sheet: &EditedSheet, areas: &[Area], removed: &str) -> Option<Problem> {
    changed_by_other_as(sheet, areas, |reference| {
        format!(
            "{reference} reads the sheet {removed}, which this would remove. Somebody else has \
             written it since, so the sheet stays."
        )
    })
}

/// The same for what stands on no cells, such as a name.
pub(super) fn object_read_by_other(removed: &str) -> Problem {
    Problem::new(
        ProblemCode::ChangedByOther,
        format!(
            "Somebody else has made something that reads the sheet {removed}, such as a name or \
             a chart. This would remove the sheet, so it stays."
        ),
    )
}

fn changed_by_other_as(
    sheet: &EditedSheet,
    areas: &[Area],
    message: impl FnOnce(&A1Reference) -> String,
) -> Option<Problem> {
    let first = *areas.first()?;
    let reference = A1Reference::new(Some(&sheet.name), first);
    let mut problem = Problem::new(ProblemCode::ChangedByOther, message(&reference)).at(reference);
    if areas.len() > 1 {
        problem.count = u32_from_usize(areas.len());
        problem.places = Some(Places::on_sheet(&sheet.name, areas));
    }

    Some(problem)
}

/// What an undo does otherwise because of somebody else's tabs and settings. `None` when the
/// sheet is gone.
pub(super) fn beside_others(
    what: &BesideOthers,
    workbook: &impl UndoableWorkbook,
) -> Option<Problem> {
    let name_of = |sheet_id: &SheetId| Some(workbook.sheet_with_id(sheet_id)?.name);

    let message = match what {
        BesideOthers::KeepsSettings(sheet_id) => format!(
            "Somebody else has changed rows, columns or settings of {} since. Those stay as \
             they are.",
            name_of(sheet_id)?
        ),
        BesideOthers::KeepsTab(sheet_id) => format!(
            "Somebody else has changed the tab of {} since. That stays as it is.",
            name_of(sheet_id)?
        ),
        BesideOthers::KeepsWorkbook => {
            "Somebody else has changed settings of the workbook since. Those stay as they are."
                .to_owned()
        }
        BesideOthers::GivesUpName { earlier, now } => {
            let message = format!(
                "{} comes back as {}. Another sheet has its name now.",
                earlier.as_str(),
                now.as_str()
            );
            return Some(Problem::new(ProblemCode::NameTaken, message));
        }
    };

    Some(Problem::new(ProblemCode::ChangedByOther, message))
}

/// Steps that can't follow a change are gone. They would write to the wrong cells.
#[must_use]
pub fn steps_lost(reason: ChangeRefusal) -> Problem {
    let message = "Some earlier edits can't be undone or redone any more, because they can't \
                   follow this change.";
    Problem::new(change_problem(reason).code, message).as_warning()
}

/// See [`crate::undo_step::UndoStep::is_outdated_redo`].
pub(super) fn redo_is_outdated() -> Problem {
    Problem::new(
        ProblemCode::ChangedByOther,
        "This can't be done again, because somebody else has changed the workbook since you \
         made this edit."
            .to_owned(),
    )
}

/// Each step to redo builds on the one before it.
#[must_use]
pub fn later_redos_gone() -> Problem {
    Problem::new(
        ProblemCode::ChangedByOther,
        "The later steps to redo are gone, too, because they build on this one.".to_owned(),
    )
    .as_warning()
}

/// Why the workbook can't make changes that a plan gave.
#[must_use]
pub fn change_problem(refusal: ChangeRefusal) -> Problem {
    match refusal {
        ChangeRefusal::NoRoom(no_room) => no_room_problem(no_room),
        ChangeRefusal::NotLoaded(cells) => {
            let place = A1Reference::new(None, cells.area);

            Problem::new(
                ProblemCode::NotLoaded,
                format!("{place} isn't loaded yet, and its style can't be saved alone."),
            )
        }
        ChangeRefusal::NoSuchSheet(_)
        | ChangeRefusal::Document(DocumentRefusal::NoSuchSheet(_)) => Problem::new(
            ProblemCode::SheetNotFound,
            "The sheet of an edit is gone or has no rows.",
        ),
        ChangeRefusal::OutsideSheet(cells) => {
            let place = A1Reference::new(None, cells.area);

            Problem::new(
                ProblemCode::OutsideSheet,
                format!("{place} is outside the sheet."),
            )
        }
        ChangeRefusal::Document(DocumentRefusal::Object(object)) => object_problem(&object),
        ChangeRefusal::Document(DocumentRefusal::SheetWithoutCells(_)) => Problem::new(
            ProblemCode::SheetWithoutCells,
            "A dashboard has no cells, rows or columns.",
        ),
        ChangeRefusal::Document(DocumentRefusal::Tab(reason)) => *tab_problem(reason),
        ChangeRefusal::NotMadeHere => Problem::new(
            ProblemCode::EditNotSupported,
            "The workbook can't move cells or change its document here yet.",
        ),
        ChangeRefusal::Fault(subject) => Problem::new(
            ProblemCode::InternalFault,
            format!("Sheetwrite made a mistake with {subject}. Nothing was changed."),
        ),
    }
}

pub(super) fn locked_sheets_problem() -> Problem {
    let message = "The workbook is protected, so its sheets can't be added, copied, removed, \
                   renamed, moved, hidden, shown or colored.";
    Problem::new(ProblemCode::ProtectedWorkbook, message)
}

/// Why the tabs can't change like this.
pub(super) fn tab_problem(refusal: TabRefusal) -> Refusal {
    Box::new(match refusal {
        TabRefusal::NotFound(_) => {
            Problem::new(ProblemCode::SheetNotFound, "The sheet of an edit is gone.")
        }
        TabRefusal::IdInUse(_) => Problem::new(
            ProblemCode::NameTaken,
            "Another sheet has the id of the new one.",
        ),
        TabRefusal::NameInUse(_) => {
            Problem::new(ProblemCode::NameTaken, "Another sheet has this name.")
        }
        TabRefusal::NoSuchPlace(place) => {
            let message = format!("There is no place {place} among the tabs.");
            Problem::new(ProblemCode::InvalidEdit, message)
                .with_hint("Count the tabs from 0, hidden ones too.")
        }
        TabRefusal::NoVisibleSheet => Problem::new(
            ProblemCode::LastVisibleSheet,
            "The workbook has to show at least one sheet.",
        ),
        TabRefusal::TooManySheets => Problem::new(
            ProblemCode::TooManySheets,
            format!("A workbook has at most {} sheets.", Tabs::COUNT_MAX),
        ),
    })
}

/// Why the objects of the workbook don't allow a change.
pub(super) fn object_problem(refusal: &ObjectRefusal) -> Problem {
    let object = refusal.object().map(|key| ProblemObject {
        object_type: key.object_type,
        id: key.id.clone(),
        name: None,
    });

    Problem {
        object,
        ..Problem::new(refusal.code(), refusal.message())
    }
}

/// `place` are the rows that should be sorted.
pub(super) fn no_order_problem(reason: NoOrder, place: A1Reference) -> Problem {
    match reason {
        NoOrder::MergedCells => {
            let message = "To sort these rows, all merged cells need to have the same size.";
            Problem::new(ProblemCode::SplitsMerge, message)
                .with_hint("Unmerge them first.")
                .at(place)
        }
        NoOrder::Refused(refusal) => no_answer_problem(EditAction::SortRows, refusal),
    }
}

pub(super) fn not_loaded_problem(cells: A1Reference) -> Problem {
    let message = format!("{cells} isn't loaded yet.");
    Problem::new(ProblemCode::NotLoaded, message).at(cells)
}

pub(super) fn no_room_problem(no_room: NoRoom) -> Problem {
    let problem = |message: String| Problem::new(ProblemCode::NoRoom, message);

    match no_room {
        NoRoom::UnsavedCells { count_max } => problem(format!(
            "The sheet can hold only {count_max} changed cells until they are saved."
        )),
        NoRoom::Formulas => problem("The workbook can't hold more formulas.".to_owned())
            .with_hint("Write values in place of some formulas."),
        NoRoom::FarCell => {
            problem("The sheet can't store a cell so far to the right and so far down.".to_owned())
                .with_hint("Write closer to the first row or to the first column.")
        }
        NoRoom::Memory => problem("There isn't enough memory for the edits.".to_owned())
            .with_hint("Edit fewer cells, or close other workbooks."),
    }
}
