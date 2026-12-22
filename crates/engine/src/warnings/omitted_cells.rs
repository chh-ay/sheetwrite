use sheetwrite_base::{Area, Axis};

use super::references::{written_references, Reference};
use super::{any_node, CheckedCells, Content, Place};
use crate::calc::{Ast, Func};
use crate::types::CellKey;

/// How far the numbers beside a range are followed to another reference of the
/// formula.
const NUMBERS_FOLLOWED_MAX: i32 = 1_000;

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
        let place = Place {
            sheet: reference.sheet,
            key: (end.row.index(), end.col.index()),
        };
        let is_number_at = |steps: i32| {
            let next = place.moved(axis, by * steps);
            next.is_some_and(|cell| matches!(self.content(cell), Content::Number))
        };

        if !matches!(self.content(place), Content::Number | Content::Blank) || !is_number_at(1) {
            return Beside::Nothing;
        }

        // Excel compares the places alone, even on another sheet.
        let nearest = references
            .iter()
            .filter_map(|other| steps_to(other.area, place.key, axis, by))
            .min();

        match nearest {
            Some(steps) if steps <= NUMBERS_FOLLOWED_MAX && (2..=steps).all(is_number_at) => {
                Beside::Known
            }
            _ => Beside::Omitted,
        }
    }
}

/// How many cells on from `key` the area begins, if it lies that way.
fn steps_to(area: Area, (row, column): CellKey, axis: Axis, by: i32) -> Option<i32> {
    let (first, last) = (area.first(), area.last());
    let rows = (first.row.index(), last.row.index());
    let columns = (first.col.index(), last.col.index());
    let (along, across, at, line) = match axis {
        Axis::Row => (rows, columns, row, column),
        Axis::Column => (columns, rows, column, row),
    };

    if !(across.0..=across.1).contains(&line) {
        return None;
    }

    let steps = if by < 0 {
        (along.0 < at).then(|| at - along.1.min(at - 1))
    } else {
        (along.1 > at).then(|| along.0.max(at + 1) - at)
    };

    steps.and_then(|count| i32::try_from(count).ok())
}

/// Excel marks no formula that calls one of these, although it marks `SUMIFS`,
/// `XLOOKUP` and the others that were recorded.
fn calls_unchecked_function(formula: &Ast) -> bool {
    any_node(formula, &mut |node| {
        matches!(node, Ast::Func(Func::SumIf | Func::Lookup, ..))
    })
}
