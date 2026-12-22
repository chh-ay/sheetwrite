use sheetwrite_base::{Area, Axis};

use super::references::{written_reference, written_references, Reference};
use super::{any_node, CheckedCells, Content, Place};
use crate::calc::{Ast, Func};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::types::{CellKey, FORMULA_RECURSION_LIMIT};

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
        let is_number_at = |steps: i32| self.is_number_beside(place, axis, by * steps);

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

    fn is_number_beside(&self, place: Place, axis: Axis, by: i32) -> bool {
        let cell = place.moved(axis, by);
        cell.is_some_and(|beside| matches!(self.content(beside), Content::Number))
    }

    /// Makes each range of one row or column reach over all numbers beside it.
    /// Returns whether one did.
    pub(super) fn include_adjacent_cells(
        &self,
        node: &mut Ast,
        own_sheet: SheetHandle,
        depth: usize,
    ) -> bool {
        if depth > FORMULA_RECURSION_LIMIT {
            return false;
        }

        let reference = written_reference(node, own_sheet);
        if let (
            Ast::Range(top, left, bottom, right, _) | Ast::AbsRange(_, top, left, bottom, right, _),
            Some(reference),
        ) = (&mut *node, reference)
        {
            let Some(axis) = reference.movable_line() else {
                return false;
            };

            let count_beside = |key: CellKey, by: i32| {
                let place = Place {
                    sheet: reference.sheet,
                    key,
                };
                (1..).take_while(move |steps| self.is_number_beside(place, axis, by * steps))
            };
            let before = count_beside((*top, *left), -1).count();
            let after = count_beside((*bottom, *right), 1).count();
            let (first, last) = match axis {
                Axis::Row => (top, bottom),
                Axis::Column => (left, right),
            };

            *first -= u32_from_usize(before);
            *last += u32_from_usize(after);
            return before + after > 0;
        }

        node.fold_children_mut(&mut |child| {
            self.include_adjacent_cells(child, own_sheet, depth + 1)
        })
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
