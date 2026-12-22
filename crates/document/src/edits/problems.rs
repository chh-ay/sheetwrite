//! What the planner tells people about cells it can't change.

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::target::Target;
use crate::edits::workbook::{CalculatedCells, EditedSheet, NoRoom};
use crate::object::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;

/// A protected range with more refused places than this gives one problem that
/// counts them.
const PLACES_LISTED_MAX: usize = 64;

pub(super) fn protected_problems(
    range: &ProtectedRange,
    target: &Target<'_>,
    places: &[Area],
    is_skipped: bool,
) -> Vec<Problem> {
    let label = range.label.as_ref().map(|label| label.as_str());
    let problem_at = |place: Area| {
        let reference = target.reference(place);
        let message = match label {
            Some(name) => format!("{reference} is in the protected range {name}."),
            None => format!("{reference} is in a protected range."),
        };
        let hint = match &range.permission {
            Some(permission) => format!(
                "Write outside {reference}, or add \"{}\" to the workbook's permissions.",
                permission.as_str()
            ),
            None => format!(
                "Write outside {reference}. The range has no permission, so nobody can change it."
            ),
        };

        let problem = Problem::new(ProblemCode::Protected, message)
            .with_hint(hint)
            .at(reference)
            .about(ProblemObject {
                object_type: ObjectType::ProtectedRange,
                id: range.id.clone(),
                name: label.map(str::to_owned),
            });

        // What is left out doesn't stop the rest.
        if is_skipped {
            problem.as_warning()
        } else {
            problem
        }
    };

    match places {
        [first, ..] if places.len() > PLACES_LISTED_MAX => {
            vec![problem_at(*first).in_places(u32_from_usize(places.len()))]
        }
        _ => places.iter().copied().map(problem_at).collect(),
    }
}

pub(super) fn fixed_problem(cells: CalculatedCells, sheet: &EditedSheet) -> Problem {
    match cells {
        CalculatedCells::Pivot { id, area } => {
            let reference = A1Reference::new(Some(&sheet.name), area);
            let message = format!("{reference} shows a pivot table.");
            Problem::new(ProblemCode::PivotOutput, message)
                .at(reference)
                .about(ProblemObject {
                    object_type: ObjectType::Pivot,
                    id,
                    name: None,
                })
        }
        CalculatedCells::Spill { area } => {
            let reference = A1Reference::new(Some(&sheet.name), area);
            let message = format!("One formula fills all of {reference}.");
            Problem::new(ProblemCode::SplitsSpill, message).at(reference)
        }
        CalculatedCells::Array { area } => {
            let reference = A1Reference::new(Some(&sheet.name), area);
            let message = "You can't change part of an array.".to_owned();
            Problem::new(ProblemCode::PartOfArray, message).at(reference)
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
