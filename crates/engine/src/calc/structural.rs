//! Rewriting references when rows or columns are inserted, removed or moved.

use super::*;
use crate::convert::u16_from_u32;
use sheetwrite_base::{LineShift, Lines};

/// `count` rows, or columns, from `first`; `None` for none and for lines that
/// can't exist.
pub(crate) const fn lines_of(columns: bool, first: u32, count: u32) -> Option<Lines> {
    let axis = if columns { Axis::Column } else { Axis::Row };
    Lines::new(axis, first, count)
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
pub(crate) fn carry_bounds(shift: LineShift, first: &mut u32, last: &mut u32) -> bool {
    let after = Lines::between(shift.axis(), *first, *last).and_then(|lines| shift.carry(lines));
    if let Some(lines) = after {
        (*first, *last) = (lines.first(), lines.last());
    }
    after.is_some()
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

/// Whether `changes` holds for a reference of `ast`. It gets a copy of each one, so the tree is
/// neither copied nor changed.
pub(crate) fn any_reference(ast: &Ast, changes: &dyn Fn(&mut Ast) -> bool) -> bool {
    if is_movable_reference(ast) {
        return changes(&mut ast.clone());
    }
    ast.any_child(&mut |child| any_reference(child, changes))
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
    const fn lines(&self, axis: Axis) -> Option<Lines> {
        match self {
            Self::Index(index) => Lines::new(axis, **index, 1),
            Self::Span(first, last) => Lines::between(axis, **first, **last),
        }
    }

    const fn set(self, lines: Lines) {
        match self {
            Self::Index(index) => *index = lines.first(),
            Self::Span(first, last) => {
                *first = lines.first();
                *last = lines.last();
            }
        }
    }
}

impl StructuralEdit for AxisEdit {
    fn follow(&self, node: &mut Ast, lost: &mut LostReferences) -> bool {
        if let Ast::Structured(reference) = node {
            let before = *reference;
            return before.sheet == self.edited_sheet && self.follow_table_ref(node, before, lost);
        }

        let Some(along) = self.along(node) else {
            return false;
        };
        let Some(before) = along.lines(self.shift.axis()) else {
            return false;
        };
        // Most references move as a whole or not at all.
        if let Some(after) = self.moved_whole(before) {
            along.set(after);
            return after != before;
        }

        let after = self.shift.carry(before);
        let restored = after.and_then(|lines| self.shift.reversed().carry(lines));
        if restored != Some(before) {
            lost.keep(node);
        }
        match (after, self.along(node)) {
            (Some(lines), Some(target)) => target.set(lines),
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
    /// it removes the cell or pushes it off the sheet.
    pub(crate) fn moved_cell(&self, (row, column): (u32, u32)) -> Option<(u32, u32)> {
        match self.shift.axis() {
            Axis::Row => Some((self.shift.carry_line(row)?, column)),
            Axis::Column => Some((row, self.shift.carry_line(column)?)),
        }
    }

    /// The coordinates of `node` that the edit can change; `None` for a
    /// reference to another sheet and for `#REF!`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other node of a formula holds coordinates"
    )]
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
            _ => None,
        }
    }

    /// Follows the edit in `node`, the table reference `before`.
    fn follow_table_ref(
        &self,
        node: &mut Ast,
        before: StructuredRef,
        lost: &mut LostReferences,
    ) -> bool {
        let after = carried_table_ref(self.shift, before);
        let restored =
            after.and_then(|reference| carried_table_ref(self.shift.reversed(), reference));

        if restored != Some(before) {
            lost.keep(node);
        }

        *node = after.map_or(Ast::InvalidRef, Ast::Structured);
        after != Some(before)
    }

    /// Where a reference that an insert or removal shifts as a whole, or leaves
    /// alone, ends up. The edit back always restores it. `None` for any other
    /// reference: it needs [`LineShift::carry`] in both directions.
    #[inline]
    fn moved_whole(&self, lines: Lines) -> Option<Lines> {
        let (edited, first_moved) = match self.shift {
            LineShift::Insert(edited) => (edited, edited.first()),
            LineShift::Remove(edited) => (edited, edited.last() + 1),
            LineShift::Move(_) => return None,
        };
        if lines.last() < edited.first() {
            return Some(lines);
        }
        // An area that reaches the end of the sheet keeps reaching it.
        let end = lines.axis().length() - 1;
        if lines.first() < first_moved || lines.last() == end {
            return None;
        }
        self.shift.carry(lines).filter(|after| after.last() < end)
    }
}

/// `reference` with its cells moved by `shift`; `None` when the edit removes
/// them. The cells follow the table, whose own edit binds the reference again
/// when its columns changed.
///
/// A table can lose its last row of data and stay. Its name stays in the formula then,
/// and reads the data again as soon as there is a row.
fn carried_table_ref(shift: LineShift, mut reference: StructuredRef) -> Option<StructuredRef> {
    match shift.axis() {
        Axis::Row if reference.rows.count == 0 => {}
        Axis::Row => {
            let RowSpan { first, count } = reference.rows;
            let carried = shift.carry(Lines::new(Axis::Row, first, count)?);
            reference.rows = match (carried, reference.section) {
                (Some(rows), _) => RowSpan::through(rows.first(), rows.last()),
                (None, section) if section.has_data() => RowSpan::NONE,
                (None, _) => return None,
            };
        }
        Axis::Column => {
            let start = u32::from(reference.col_start);
            let end = u32::from(reference.col_end);

            let (first, last) = match reference.columns() {
                TableColumns::Whole => {
                    let columns = shift.carry(Lines::between(Axis::Column, start, end)?)?;
                    (columns.first(), columns.last())
                }
                // The reference names its end columns, so unlike a range it
                // is lost with either of them.
                TableColumns::One(_) | TableColumns::Span(..) => {
                    (shift.carry_line(start)?, shift.carry_line(end)?)
                }
            };

            reference.col_start = u16_from_u32(first);
            reference.col_end = u16_from_u32(last);
        }
    }

    Some(reference)
}

const fn pick<'a>(axis: Axis, row: &'a mut u32, column: &'a mut u32) -> &'a mut u32 {
    match axis {
        Axis::Row => row,
        Axis::Column => column,
    }
}
