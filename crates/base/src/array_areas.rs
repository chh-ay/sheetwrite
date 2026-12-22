use crate::Area;

/// The first of `arrays` that an edit of the areas `edited` would change only
/// in part, which Excel refuses with "You can't change part of an array."
///
/// `arrays` are the areas filled by array formulas that were entered with
/// Ctrl+Shift+Enter. Several edited areas can cover an array together. An
/// array of one cell has no parts.
#[must_use]
pub fn partly_edited_array(
    arrays: impl IntoIterator<Item = Area>,
    edited: &[Area],
) -> Option<Area> {
    arrays
        .into_iter()
        .find(|&array| edited.iter().any(|area| area.intersects(array)) && !covered(array, edited))
}

/// Whether the areas of `edited` cover every cell of `array`.
fn covered(array: Area, edited: &[Area]) -> bool {
    if edited.iter().any(|area| area.covers(array)) {
        return true;
    }

    let mut uncovered = vec![array];
    for &area in edited {
        uncovered = uncovered
            .into_iter()
            .flat_map(|piece| piece.without(area))
            .collect();
    }

    uncovered.is_empty()
}
