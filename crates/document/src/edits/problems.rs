//! What the planner tells people about cells it can't change.

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::closed_cells::{ClosedBy, ClosedCells};
use crate::edits::workbook::{CalculatedCells, EditedSheet, LockState, NoRoom};
use crate::formula::FormulaReferences;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;

/// A protected range or a rule with more refused places than this gives one problem that
/// counts them.
pub(super) const PLACES_LISTED_MAX: usize = 1_000;

pub(super) fn closed_problems(
    range: &ProtectedRange,
    sheet: &EditedSheet,
    places: &[ClosedCells],
    formulas: &dyn FormulaReferences,
) -> Vec<Problem> {
    let problem_at = |place: &ClosedCells| closed_problem(range, sheet, place, formulas);

    match places {
        [first, ..] if places.len() > PLACES_LISTED_MAX => {
            vec![problem_at(first).in_places(u32_from_usize(places.len()))]
        }
        _ => places.iter().map(problem_at).collect(),
    }
}

/// Cells that an edit may not change for one reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedCells {
    /// Names the first of the areas and counts them.
    pub problem: Problem,
    pub areas: Vec<Area>,
}

/// One entry for each code, however many places there are.
pub(super) fn refused_cells(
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
            }),
        }
    }

    for RefusedCells { problem, areas } in &mut refused {
        problem.count = (areas.len() > 1).then_some(u32_from_usize(areas.len()));
    }

    refused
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
                "Write outside {reference}. The range has no permission, so nobody can change it."
            ),
            }),
        ClosedBy::Lock(LockState::Open | LockState::Locked) => locked("is true"),
        ClosedBy::Lock(LockState::Text) => locked("gives a text and not TRUE or FALSE"),
        ClosedBy::Lock(LockState::Error(error)) => locked(&format!("gives {}", error.shown_text())),
        ClosedBy::Lock(LockState::NotLoaded) => Problem::new(
            place.reason.code(),
            format!("Whether {named} locks {reference} depends on cells that aren't loaded yet."),
        ),
        ClosedBy::LockChangedBefore => Problem::new(
            place.reason.code(),
            format!(
                "Whether {named} locks {reference} depends on an earlier edit of the same list."
            ),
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

pub(super) fn no_room_problem(no_room: NoRoom) -> Problem {
    let problem = |message: String| Problem::new(ProblemCode::NoRoom, message);

    match no_room {
        NoRoom::UnsavedCells { count_max } => problem(format!(
            "The sheet can hold only {count_max} changed cells until they are saved."
        )),
        NoRoom::Formulas => problem("The workbook can't hold more formulas.".to_owned())
            .with_hint("Write values in place of some formulas."),
        NoRoom::Memory => problem("There isn't enough memory for the edits.".to_owned())
            .with_hint("Edit fewer cells, or close other workbooks."),
    }
}
