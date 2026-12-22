use super::references::{written_references, Reference};
use super::{CheckedCells, Content, Place};
use crate::calc::Ast;

/// A range with more cells than this before its first blank one isn't marked.
const CELLS_READ_MAX: usize = 10_000;

impl CheckedCells<'_> {
    pub(super) fn refers_to_blank(&self, place: Place, formula: &Ast) -> bool {
        written_references(formula, place.sheet)
            .iter()
            .any(|reference| self.has_blank(reference))
    }

    fn has_blank(&self, reference: &Reference) -> bool {
        let (first, last) = (reference.area.first(), reference.area.last());
        let is_blank = |key| {
            let place = Place {
                sheet: reference.sheet,
                key,
            };
            matches!(self.content(place), Content::Blank)
        };

        // A whole column is blank at its end, which the walk would reach last.
        is_blank((last.row.index(), last.col.index()))
            || (first.col.index()..=last.col.index())
                .flat_map(|column| {
                    (first.row.index()..=last.row.index()).map(move |row| (row, column))
                })
                .take(CELLS_READ_MAX)
                .any(is_blank)
    }
}
