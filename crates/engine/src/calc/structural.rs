//! Rewriting references when rows or columns are inserted, removed or moved.

use super::*;
use sheetwrite_base::shift::{LineShift, Lines};
use sheetwrite_base::{Axis, Span};
use std::num::NonZeroU32;

/// The rows or columns that a sheet has at most.
pub(super) const fn sheet_length(axis: Axis) -> u32 {
    match axis {
        Axis::Row => SHEET_ROWS,
        Axis::Column => SHEET_COLS,
    }
}

/// `count` rows, or columns, from `first`; `None` for none.
pub(crate) const fn lines_of(columns: bool, first: u32, count: u32) -> Option<Lines> {
    let Some(some) = NonZeroU32::new(count) else {
        return None;
    };
    Some(Lines {
        axis: if columns { Axis::Column } else { Axis::Row },
        first,
        count: some,
    })
}

/// The insertion or the removal of `lines`.
pub(crate) const fn inserted_or_removed(lines: Lines, inserted: bool) -> LineShift {
    if inserted {
        LineShift::Insert(lines)
    } else {
        LineShift::Remove(lines)
    }
}

/// Moves the inclusive bounds of a range with its lines; `false`, leaving
/// them, when the edit removes them all.
pub(crate) const fn carry_bounds(shift: LineShift, first: &mut u32, last: &mut u32) -> bool {
    let Some(span) = shift.carry(Span {
        first: *first,
        last: *last,
    }) else {
        return false;
    };
    *first = span.first;
    *last = span.last;
    true
}

/// An edit that inserts, removes or moves cells, as one reference sees it.
pub(crate) trait StructuralEdit {
    /// Follows the edit in the reference `node`, and passes it to `lost` as it
    /// was when the edit back would not restore it. A reference the edit leaves
    /// alone can be one of them: moving the last row of `A1:A3` up one keeps
    /// the range, and moving it back takes the row out. Returns whether the
    /// reference changed.
    fn follow(&self, node: &mut Ast, lost: &mut LostReferences) -> bool;

    /// The edit that puts the cells back where they were.
    fn reversed(&self) -> Self;
}

/// The references of one tree that an edit and the edit back do not leave as
/// they were, such as one to a removed cell. Undo writes their formula again;
/// every other formula follows the edit back by itself.
#[derive(Default)]
pub(crate) struct LostReferences {
    /// References passed so far, in the order of the tree.
    passed: usize,
    /// The place in that order and the reference before the edit.
    lost: Vec<(usize, Ast)>,
}

impl LostReferences {
    pub(crate) const fn is_empty(&self) -> bool {
        self.lost.is_empty()
    }

    /// Keeps `reference`, the one the walk is at. Out of line: few references
    /// are lost.
    #[cold]
    #[inline(never)]
    fn keep(&mut self, reference: &Ast) {
        self.lost.push((self.passed, reference.clone()));
    }

    /// Gives `ast`, the tree after the edit, the references it had before.
    /// References the edit back restores stay as the edit left them, so
    /// follow it back first.
    pub(crate) fn put_back(&self, ast: &mut Ast) {
        let mut passed = 0;
        let mut lost = self.lost.iter().peekable();
        put_back_references(ast, &mut passed, &mut lost);
    }
}

fn put_back_references<'a>(
    ast: &mut Ast,
    passed: &mut usize,
    lost: &mut std::iter::Peekable<impl Iterator<Item = &'a (usize, Ast)>>,
) -> bool {
    if !is_movable_reference(ast) {
        return ast.fold_children_mut(&mut |child| put_back_references(child, passed, lost));
    }
    let place = *passed;
    *passed += 1;
    let Some((_, reference)) = lost.next_if(|(at, _)| *at == place) else {
        return false;
    };
    *ast = reference.clone();
    true
}

/// Whether `ast` is a reference that a structural edit can change, or one it
/// has already made `#REF!`. Both walks count these, so a place means the same
/// reference before and after an edit.
const fn is_movable_reference(ast: &Ast) -> bool {
    matches!(
        ast,
        Ast::Cell(..)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::AbsRange(..)
            | Ast::Structured(_)
            | Ast::InvalidRef
    )
}

/// Follows `edit` in every reference of `ast` and adds the ones the edit back
/// does not restore to `lost`. Returns whether any reference changed.
pub(crate) fn follow_edit(
    ast: &mut Ast,
    edit: &impl StructuralEdit,
    lost: &mut LostReferences,
) -> bool {
    if !is_movable_reference(ast) {
        return ast.fold_children_mut(&mut |child| follow_edit(child, edit, lost));
    }
    let changed = edit.follow(ast, lost);
    lost.passed += 1;
    changed
}

/// Follows the edit back in every reference of `ast`.
pub(crate) fn follow_edit_back(ast: &mut Ast, edit: &impl StructuralEdit) -> bool {
    follow_edit(ast, &edit.reversed(), &mut LostReferences::default())
}

/// Lines of `edited_sheet` that move, as the formulas on `formula_sheet` see
/// it. A defined name's formula has no sheet: [`SheetHandle::NONE`] leaves the
/// references that name no sheet alone.
#[derive(Clone, Copy)]
pub(crate) struct AxisEdit {
    pub(crate) shift: LineShift,
    pub(crate) formula_sheet: SheetHandle,
    pub(crate) edited_sheet: SheetHandle,
}

/// The coordinates of a reference along the edited axis.
enum Along<'a> {
    Index(&'a mut u32),
    Span(&'a mut u32, &'a mut u32),
}

impl Along<'_> {
    const fn span(&self) -> Span {
        match self {
            Self::Index(index) => Span {
                first: **index,
                last: **index,
            },
            Self::Span(first, last) => Span {
                first: **first,
                last: **last,
            },
        }
    }

    const fn set(self, span: Span) {
        match self {
            Self::Index(index) => *index = span.first,
            Self::Span(first, last) => {
                *first = span.first;
                *last = span.last;
            }
        }
    }
}

impl StructuralEdit for AxisEdit {
    fn follow(&self, node: &mut Ast, lost: &mut LostReferences) -> bool {
        let Some(along) = self.along(node) else {
            return false;
        };
        let before = along.span();
        // Most references move as a whole or not at all.
        if let Some(after) = self.moved_whole(before) {
            along.set(after);
            return after != before;
        }

        let after = self.moved(before);
        let restored = after.and_then(|span| self.reversed().moved(span)) == Some(before);
        if !restored {
            lost.keep(node);
        }
        match (after, self.along(node)) {
            (Some(span), Some(target)) => target.set(span),
            _ => *node = Ast::InvalidRef,
        }
        after != Some(before)
    }

    fn reversed(&self) -> Self {
        Self {
            shift: self.shift.reversed(),
            ..*self
        }
    }
}

/// Follows `edit` in every reference of `ast`, for a text or a tree that undo
/// does not restore. Returns whether any reference changed.
pub(crate) fn rewrite_axis(ast: &mut Ast, edit: AxisEdit) -> bool {
    follow_edit(ast, &edit, &mut LostReferences::default())
}

impl AxisEdit {
    /// Where the edit puts the cell at `key` of the edited sheet; `None` when
    /// it removes the cell. A cell pushed past the last row or column keeps
    /// its index, and the sheet's own size decides whether it still fits.
    pub(crate) fn moved_cell(&self, (row, column): (u32, u32)) -> Option<(u32, u32)> {
        match self.shift.axis() {
            Axis::Row => Some((self.shift.carry_line(row)?, column)),
            Axis::Column => Some((row, self.shift.carry_line(column)?)),
        }
    }

    /// The coordinates of `node` that the edit can change; `None` for a
    /// reference to another sheet and for `#REF!`.
    #[inline]
    fn along<'a>(&self, node: &'a mut Ast) -> Option<Along<'a>> {
        let on_edited_sheet = self.formula_sheet == self.edited_sheet;
        let axis = self.shift.axis();
        match node {
            Ast::Cell(row, column, _) if on_edited_sheet => {
                Some(Along::Index(pick(axis, row, column)))
            }
            Ast::AbsCell(sheet, row, column, _) if sheet.handle == self.edited_sheet => {
                Some(Along::Index(pick(axis, row, column)))
            }
            Ast::Range(r0, c0, r1, c1, _) if on_edited_sheet => {
                Some(Along::Span(pick(axis, r0, c0), pick(axis, r1, c1)))
            }
            Ast::AbsRange(sheet, r0, c0, r1, c1, _) if sheet.handle == self.edited_sheet => {
                Some(Along::Span(pick(axis, r0, c0), pick(axis, r1, c1)))
            }
            Ast::Structured(reference) if reference.sheet == self.edited_sheet => {
                Some(match axis {
                    Axis::Row => Along::Span(&mut reference.row_start, &mut reference.row_end),
                    Axis::Column => Along::Index(&mut reference.column),
                })
            }
            _ => None,
        }
    }

    /// Where a reference that an insert or removal shifts as a whole, or
    /// leaves alone, ends up. The edit back always restores it. `None` for any
    /// other reference, which needs the full rules.
    #[inline]
    fn moved_whole(&self, span: Span) -> Option<Span> {
        let (lines, first_moved) = match self.shift {
            LineShift::Insert(lines) => (lines, lines.first),
            LineShift::Remove(lines) => (lines, lines.span().last.saturating_add(1)),
            LineShift::Move { .. } => return None,
        };
        if span.last < lines.first {
            return Some(span);
        }
        if span.first < first_moved {
            return None;
        }
        let after = self.shift.carry(span)?;
        (after.last < sheet_length(lines.axis)).then_some(after)
    }

    /// Where the lines of a reference are after the edit. A whole column or
    /// row keeps spanning the sheet. Any other reference stops at the last row
    /// or column, and is gone once it lies past it, as in Excel.
    #[inline]
    fn moved(&self, span: Span) -> Option<Span> {
        let end = sheet_length(self.shift.axis()) - 1;
        if span.first == 0 && span.last == end {
            return Some(span);
        }
        let after = self.shift.carry(span)?;
        (after.first <= end).then(|| Span {
            last: after.last.min(end),
            ..after
        })
    }
}

const fn pick<'a>(axis: Axis, row: &'a mut u32, column: &'a mut u32) -> &'a mut u32 {
    match axis {
        Axis::Row => row,
        Axis::Column => column,
    }
}
