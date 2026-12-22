//! Rewriting references when rows or columns are inserted, removed or moved.

use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Axis {
    Row,
    Col,
}

impl Axis {
    pub(super) const fn len(self) -> u32 {
        match self {
            Self::Row => SHEET_ROWS,
            Self::Col => SHEET_COLS,
        }
    }

    const fn pick<'a>(self, row: &'a mut u32, column: &'a mut u32) -> &'a mut u32 {
        match self {
            Self::Row => row,
            Self::Col => column,
        }
    }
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

/// What a row or column edit does to the indices of its axis.
#[derive(Clone, Copy)]
pub(crate) enum AxisChange {
    /// `delta` rows or columns inserted (positive) or deleted (negative) at `at`.
    Shift { at: u32, delta: i64 },
    /// `count` rows or columns moved from `from`. `to` is the first index of
    /// the moved block after the move.
    Move { from: u32, count: u32, to: u32 },
}

impl AxisChange {
    pub(crate) const fn reversed(self) -> Self {
        match self {
            Self::Shift { at, delta } => Self::Shift { at, delta: -delta },
            Self::Move { from, count, to } => Self::Move {
                from: to,
                count,
                to: from,
            },
        }
    }

    /// Where the row or column `index` is after the change; `None` when the
    /// change removes it.
    pub(crate) fn index(self, index: u32) -> Option<u32> {
        match self {
            Self::Shift { at, delta } => shift_index(index, at, delta),
            Self::Move { from, count, to } => Some(moved_index(index, from, count, to)),
        }
    }

    /// Where the inclusive span `start..=end` is after the change; `None`
    /// when the change removes all of it.
    pub(crate) fn span(self, (start, end): (u32, u32)) -> Option<(u32, u32)> {
        match self {
            Self::Shift { at, delta } => shift_range(start, end, at, delta),
            Self::Move { from, count, to } => moved_span(start, end, from, count, to),
        }
    }
}

/// One axis change on `edited_sheet`, as the formulas on `formula_sheet` see
/// it. A defined name's formula has no sheet: [`SheetHandle::NONE`] leaves the
/// references that name no sheet alone.
#[derive(Clone, Copy)]
pub(crate) struct AxisEdit {
    pub(crate) axis: Axis,
    pub(crate) change: AxisChange,
    pub(crate) formula_sheet: SheetHandle,
    pub(crate) edited_sheet: SheetHandle,
}

/// The coordinates of a reference along the edited axis.
enum Along<'a> {
    Index(&'a mut u32),
    Span(&'a mut u32, &'a mut u32),
}

impl Along<'_> {
    const fn bounds(&self) -> (u32, u32) {
        match self {
            Self::Index(index) => (**index, **index),
            Self::Span(start, end) => (**start, **end),
        }
    }

    const fn set(self, (first, last): (u32, u32)) {
        match self {
            Self::Index(index) => *index = first,
            Self::Span(start, end) => {
                *start = first;
                *end = last;
            }
        }
    }
}

impl StructuralEdit for AxisEdit {
    fn follow(&self, node: &mut Ast, lost: &mut LostReferences) -> bool {
        let Some(along) = self.along(node) else {
            return false;
        };
        let before = along.bounds();
        // Most references move as a whole or not at all.
        if let Some(after) = self.moved_whole(before) {
            along.set(after);
            return after != before;
        }

        let moved = |edit: &Self, bounds: (u32, u32)| match along {
            Along::Index(_) => edit.moved_index(bounds.0).map(|index| (index, index)),
            Along::Span(..) => edit.moved_span(bounds),
        };
        let after = moved(self, before);
        let restored = after.and_then(|bounds| moved(&self.reversed(), bounds)) == Some(before);
        if !restored {
            lost.keep(node);
        }
        match (after, self.along(node)) {
            (Some(bounds), Some(target)) => target.set(bounds),
            _ => *node = Ast::InvalidRef,
        }
        after != Some(before)
    }

    fn reversed(&self) -> Self {
        Self {
            change: self.change.reversed(),
            ..*self
        }
    }
}

/// Follows `edit` in every reference of `ast`, for a text or a tree that undo
/// does not restore. Returns whether any reference changed.
pub(crate) fn rewrite_axis(ast: &mut Ast, edit: AxisEdit) -> bool {
    follow_edit(ast, &edit, &mut LostReferences::default())
}

/// Follow `count` rows or columns of `edited_sheet` moved from `from` to
/// `to`, in a formula on `formula_sheet`.
pub(crate) fn move_refs(
    ast: &mut Ast,
    edited_sheet: SheetHandle,
    formula_sheet: SheetHandle,
    columns: bool,
    (from, count, to): (u32, u32, u32),
) -> bool {
    rewrite_axis(
        ast,
        AxisEdit {
            axis: if columns { Axis::Col } else { Axis::Row },
            change: AxisChange::Move { from, count, to },
            formula_sheet,
            edited_sheet,
        },
    )
}

impl AxisEdit {
    /// Where the edit puts the cell at `key` of the edited sheet; `None` when
    /// it removes the cell. A cell pushed past the last row or column keeps
    /// its index, and the sheet's own size decides whether it still fits.
    pub(crate) fn moved_cell(&self, (row, column): (u32, u32)) -> Option<(u32, u32)> {
        match self.axis {
            Axis::Row => Some((self.change.index(row)?, column)),
            Axis::Col => Some((row, self.change.index(column)?)),
        }
    }

    /// The coordinates of `node` that the edit can change; `None` for a
    /// reference to another sheet and for `#REF!`.
    #[inline]
    fn along<'a>(&self, node: &'a mut Ast) -> Option<Along<'a>> {
        let on_edited_sheet = self.formula_sheet == self.edited_sheet;
        match node {
            Ast::Cell(row, column, _) if on_edited_sheet => {
                Some(Along::Index(self.axis.pick(row, column)))
            }
            Ast::AbsCell(sheet, row, column, _) if sheet.handle == self.edited_sheet => {
                Some(Along::Index(self.axis.pick(row, column)))
            }
            Ast::Range(r0, c0, r1, c1, _) if on_edited_sheet => {
                Some(Along::Span(self.axis.pick(r0, c0), self.axis.pick(r1, c1)))
            }
            Ast::AbsRange(sheet, r0, c0, r1, c1, _) if sheet.handle == self.edited_sheet => {
                Some(Along::Span(self.axis.pick(r0, c0), self.axis.pick(r1, c1)))
            }
            Ast::Structured(reference) if reference.sheet == self.edited_sheet => {
                Some(match self.axis {
                    Axis::Row => Along::Span(&mut reference.row_start, &mut reference.row_end),
                    Axis::Col => Along::Index(&mut reference.column),
                })
            }
            _ => None,
        }
    }

    /// Where a reference that an insert or removal shifts as a whole, or
    /// leaves alone, ends up. The edit back always restores it. `None` for any
    /// other reference, which needs the full rules.
    #[inline]
    fn moved_whole(&self, (start, end): (u32, u32)) -> Option<(u32, u32)> {
        let AxisChange::Shift { at, delta } = self.change else {
            return None;
        };
        if end < at {
            return Some((start, end));
        }
        let first_shifted = i64::from(at) + (-delta).max(0);
        let moved_end = i64::from(end) + delta;
        if i64::from(start) < first_shifted || moved_end >= i64::from(self.axis.len()) {
            return None;
        }
        Some((
            u32::try_from(i64::from(start) + delta).ok()?,
            u32::try_from(moved_end).ok()?,
        ))
    }

    /// Where the cell at `index` is after the edit. A cell pushed past the
    /// last row or column is deleted, as in Excel.
    #[inline]
    fn moved_index(&self, index: u32) -> Option<u32> {
        self.change
            .index(index)
            .filter(|&moved| moved < self.axis.len())
    }

    /// Where a range is after the edit. A whole column or row keeps spanning
    /// its axis. Another range whose end is pushed past the sheet edge stops at
    /// the last row or column.
    #[inline]
    fn moved_span(&self, (start, end): (u32, u32)) -> Option<(u32, u32)> {
        let last = self.axis.len() - 1;
        if start == 0 && end == last {
            return Some((start, end));
        }
        let (moved_start, moved_end) = self.change.span((start, end))?;
        (moved_start <= last).then_some((moved_start, moved_end.min(last)))
    }
}

/// Shift one coordinate. `None` when the deletion removes it; the caller
/// then writes `#REF!`.
fn shift_index(index: u32, at: u32, delta: i64) -> Option<u32> {
    if index < at {
        return Some(index);
    }
    if delta < 0 && index < at.saturating_add(u32::try_from(-delta).unwrap_or(u32::MAX)) {
        return None;
    }
    Some(clamp_index(i64::from(index) + delta))
}

/// Where `index` is after `count` indices move from `from` to `to`; `to` is
/// the first index of the moved block after the move. A moved cell takes its
/// references along, so a reference to one cell follows it.
pub(crate) fn moved_index(index: u32, from: u32, count: u32, to: u32) -> u32 {
    let block_end = from.saturating_add(count);
    if (from..block_end).contains(&index) {
        return to + (index - from);
    }

    let without_block = if index < from { index } else { index - count };
    if without_block >= to {
        without_block + count
    } else {
        without_block
    }
}

/// The inclusive span `start..=end` after `count` indices move from `from`
/// to `to`, as Excel's Insert Cut Cells changes a range. A span inside the
/// moved block moves with it. Any other span changes as if the block were
/// deleted where it was and inserted where it lands: it loses the moved
/// indices it held, a cut corner included, and grows by the block when the
/// block lands after its first index and at or before its last.
pub(crate) fn moved_span(
    start: u32,
    end: u32,
    from: u32,
    count: u32,
    to: u32,
) -> Option<(u32, u32)> {
    if from <= start && end < from.saturating_add(count) {
        return Some((
            moved_index(start, from, count, to),
            moved_index(end, from, count, to),
        ));
    }

    let (closed_start, closed_end) = shift_range(start, end, from, -i64::from(count))?;
    shift_range(closed_start, closed_end, to, i64::from(count))
}

/// Shift or contract an inclusive range; deleting every target invalidates it.
pub(crate) fn shift_range(start: u32, end: u32, at: u32, delta: i64) -> Option<(u32, u32)> {
    if delta >= 0 {
        let shifted_start = if start >= at {
            clamp_index(i64::from(start) + delta)
        } else {
            start
        };
        let shifted_end = if end >= at {
            clamp_index(i64::from(end) + delta)
        } else {
            end
        };
        return Some((shifted_start, shifted_end));
    }

    let count = u32::try_from(-delta).unwrap_or(u32::MAX);
    let deleted_end = at.saturating_add(count);
    if end < at {
        return Some((start, end));
    }
    if start >= deleted_end {
        return Some((start - count, end - count));
    }

    match (start < at, end >= deleted_end) {
        (true, true) => Some((start, end - count)),
        (true, false) => Some((start, at.saturating_sub(1))),
        (false, true) => Some((at, end - count)),
        (false, false) => None,
    }
}

fn clamp_index(shifted: i64) -> u32 {
    u32::try_from(shifted.max(0)).unwrap_or(u32::MAX)
}
