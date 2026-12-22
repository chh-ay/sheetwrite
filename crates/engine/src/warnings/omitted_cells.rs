use sheetwrite_base::{Area, Axis};

use super::references::{written_references, Reference};
use super::{any_node, CheckedCells, Content, Place};
use crate::calc::{Ast, Func};

/// How far the numbers beside a range are followed to another reference of the
/// formula.
const NUMBERS_FOLLOWED_MAX: u32 = 1_000;

/// The numbers that go on after one end of a range.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// The formula names none of them.
    Omitted,
    /// They reach another reference of the formula.
    Known,
    Nothing,
}

impl CheckedCells<'_> {
    /// A range of one row or column stops although numbers go on beside it.
    pub(super) fn omits_cells(&self, place: Place, formula: &Ast) -> bool {
        let spills = self
            .sheets
            .get(place.sheet.index())
            .is_some_and(|sheet| sheet.spill.attempt(place.key).is_some());

        if spills || calls_unchecked_function(formula) {
            return false;
        }

        let references = written_references(formula, place.sheet);
        let ends = references.iter().filter_map(|reference| {
            let axis = reference.movable_line()?;
            Some([-1, 1].map(|by| self.beside(reference, axis, by, &references)))
        });

        // One range with known numbers beside it, and Excel marks no other.
        let mut omits_numbers = false;
        for beside in ends.flatten() {
            if beside == Beside::Known {
                return false;
            }

            omits_numbers |= beside == Beside::Omitted;
        }

        omits_numbers
    }

    fn beside(
        &self,
        reference: &Reference,
        axis: Axis,
        by: i32,
        references: &[Reference],
    ) -> Beside {
        let end = if by < 0 {
            reference.area.first()
        } else {
            reference.area.last()
        };
        let mut place = Place {
            sheet: reference.sheet,
            key: (end.row.index(), end.col.index()),
        };

        if !matches!(self.content(place), Content::Number | Content::Blank) {
            return Beside::Nothing;
        }

        let mut beside = Beside::Nothing;
        for _ in 0..NUMBERS_FOLLOWED_MAX {
            let Some(next) = place.moved(axis, by) else {
                break;
            };

            if !matches!(self.content(next), Content::Number) {
                break;
            }

            // Excel compares the places alone, even on another sheet.
            if references.iter().any(|other| holds(other.area, next)) {
                return Beside::Known;
            }

            beside = Beside::Omitted;
            place = next;
        }

        beside
    }
}

fn holds(area: Area, place: Place) -> bool {
    let (row, column) = place.key;

    (area.first().row.index()..=area.last().row.index()).contains(&row)
        && (area.first().col.index()..=area.last().col.index()).contains(&column)
}

/// Excel marks no formula that calls one of these, although it marks `SUMIFS`,
/// `XLOOKUP` and the others that were recorded.
fn calls_unchecked_function(formula: &Ast) -> bool {
    any_node(formula, &mut |node| {
        matches!(node, Ast::Func(Func::SumIf | Func::Lookup, ..))
    })
}
