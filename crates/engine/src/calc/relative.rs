//! Moving relative references when a formula is copied or filled.

use sheetwrite_base::{CellPos, Col, Row};

use super::*;

/// Move the relative parts of the A1 references in `ast` by `row_delta` rows
/// and `col_delta` columns, as a copy of the formula does. Absolute row and
/// column markers stay fixed. A reference moved off the sheet becomes
/// `#REF!`.
///
/// Copied and filled formula text is moved here one reference at a time.
/// Conditional-format expressions store one parsed tree at the rule range's
/// top-left. A window read evaluates it in place with a reference shift; it
/// translates a copy here only at a cell where [`relative_reach`] says the
/// shift could not keep every reference in the sheet.
pub(crate) fn translate_relative_refs(ast: &mut Ast, row_delta: i64, col_delta: i64) {
    let translation = Translation {
        row_delta,
        col_delta,
        wrap: false,
    };
    if !translate_relative_refs_inner(ast, translation) {
        *ast = Ast::InvalidRef;
    }
}

/// Turn a reference as a transposed copy does: what lies two columns right of the formula
/// at `from` lies two rows below the one at `to`. As in Excel, a reference
/// with a `$` stays as it is, and whole lines end where the sheet does.
pub(crate) fn turn_reference(reference: &mut Ast, from: CellPos, to: CellPos) {
    let turn = Turn { from, to };
    let is_inside =
        if let Ast::Cell(row, column, flags) | Ast::AbsCell(_, row, column, flags) = reference {
            turn.turn_cell(row, column, *flags)
        } else if let Ast::Range(row_start, col_start, row_end, col_end, flags)
        | Ast::AbsRange(_, row_start, col_start, row_end, col_end, flags) = reference
        {
            turn.turn_range(RangeCorners {
                row_start,
                col_start,
                row_end,
                col_end,
                flags,
            })
        } else if let Ast::SheetSpan(span) = reference {
            turn.turn_range(RangeCorners::of_span(span))
        } else {
            if let Ast::Detached(detached) = reference {
                turn_reference(&mut detached.target, from, to);
            }
            true
        };

    if !is_inside {
        *reference = Ast::InvalidRef;
    }
}

/// One past the largest row and column that a relative axis of a reference
/// in `ast` names, or 0 for an axis no reference leaves relative. Moving the
/// references by a shift keeps them in the sheet, exactly as
/// [`translate_relative_refs`] would, while `shift + reach` stays within the
/// sheet's rows and columns. A defined name reports a reach past the sheet,
/// so a conditional-format rule that uses one reads a translated copy.
pub(crate) fn relative_reach(ast: &Ast) -> (u32, u32) {
    let mut reach = (0, 0);
    add_relative_reach(ast, 0, &mut reach);
    reach
}

/// Raise `reach` to cover the references in `ast`; see [`relative_reach`].
fn add_relative_reach(ast: &Ast, depth: usize, reach: &mut (u32, u32)) {
    const PAST_SHEET: (u32, u32) = (SHEET_ROWS + 1, SHEET_COLS + 1);
    if depth > FORMULA_RECURSION_LIMIT {
        *reach = PAST_SHEET;
        return;
    }

    match ast {
        Ast::Cell(row, column, flags) | Ast::AbsCell(_, row, column, flags) => {
            add_end_reach(reach, (*row, *column), *flags);
        }
        Ast::Detached(reference) => add_relative_reach(&reference.target, depth, reach),
        Ast::Range(r0, c0, r1, c1, flags) | Ast::AbsRange(_, r0, c0, r1, c1, flags) => {
            add_end_reach(reach, (*r0, *c0), flags.start);
            add_end_reach(reach, (*r1, *c1), flags.end);
        }
        Ast::SheetSpan(span) => {
            add_end_reach(reach, (span.row_start, span.col_start), span.flags.start);
            add_end_reach(reach, (span.row_end, span.col_end), span.flags.end);
        }

        // A conditional-format rule that uses a defined name takes the
        // translated copy, which reads the name for the rule's cell.
        Ast::DefinedName(..) => *reach = PAST_SHEET,
        // These hold no reference of their own; `any_child` visits the
        // children of those that have some.
        Ast::Func(..)
        | Ast::UnknownFunc(_)
        | Ast::LetSlot { .. }
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::LetName { .. }
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::InvalidRef
        | Ast::Array(_) => add_children_reach(ast, depth, reach),
        Ast::Lambda(_) | Ast::Parameter { .. } | Ast::RegexPattern(_) => {
            add_children_reach(ast, depth, reach);
        }
    }
}

/// Raise `reach` to cover one reference end at (`row`, `column`).
fn add_end_reach(reach: &mut (u32, u32), (row, column): (u32, u32), flags: RefFlags) {
    if !flags.row_abs() {
        reach.0 = reach.0.max(row + 1);
    }
    if !flags.col_abs() {
        reach.1 = reach.1.max(column + 1);
    }
}

fn add_children_reach(ast: &Ast, depth: usize, reach: &mut (u32, u32)) {
    ast.any_child(&mut |child| {
        add_relative_reach(child, depth + 1, reach);
        false
    });
}

/// Whether a move without a wrap brought one end of a range past the other, as
/// `A1:A$4` five rows down. A parse puts such ends in order.
pub(crate) fn has_crossed_range(ast: &Ast) -> bool {
    let is_crossed = |start: (u32, u32), end: (u32, u32)| start.0 > end.0 || start.1 > end.1;
    if let Ast::Range(r0, c0, r1, c1, _) | Ast::AbsRange(_, r0, c0, r1, c1, _) = ast {
        return is_crossed((*r0, *c0), (*r1, *c1));
    }
    if let Ast::Detached(reference) = ast {
        return has_crossed_range(&reference.target);
    }
    if let Ast::SheetSpan(span) = ast {
        let end = (span.row_end, span.col_end);
        return is_crossed((span.row_start, span.col_start), end);
    }

    ast.any_child(&mut has_crossed_range)
}

/// Move the relative references of a defined name's formula from cell A1,
/// which they are written relative to, to the cell (`row`, `column`) whose
/// formula uses the name. As in Excel, a reference that passes the last row
/// or column wraps around to the first, so a name can refer to cells above
/// or left of the cell that uses it.
pub(crate) fn translate_name_refs(ast: &mut Ast, row: u32, column: u32) {
    let translation = Translation {
        row_delta: i64::from(row),
        col_delta: i64::from(column),
        wrap: true,
    };
    translate_relative_refs_inner(ast, translation);
}

/// Put one axis of a range back in order after a wrapping translation moved
/// one edge past the other; each edge keeps its `$` marker.
const fn order_wrapped_edges(start: &mut u32, end: &mut u32, flags: &mut RangeFlags, row: bool) {
    if *start > *end {
        std::mem::swap(start, end);
        let axis_mask = if row { 1 } else { 2 };
        let difference = (flags.start.0 ^ flags.end.0) & axis_mask;
        flags.start.0 ^= difference;
        flags.end.0 ^= difference;
    }
}

/// How [`translate_relative_refs_inner`] moves the relative parts of
/// references: by `row_delta` rows and `col_delta` columns, wrapping around
/// to the other edge of the sheet when `wrap` is set.
#[derive(Clone, Copy)]
struct Translation {
    row_delta: i64,
    col_delta: i64,
    wrap: bool,
}

/// The corners and `$` markers of a range reference, borrowed from its node
/// so that [`Translation::move_range`] can move them in place.
struct RangeCorners<'a> {
    row_start: &'a mut u32,
    col_start: &'a mut u32,
    row_end: &'a mut u32,
    col_end: &'a mut u32,
    flags: &'a mut RangeFlags,
}

impl<'a> RangeCorners<'a> {
    /// The corners of a 3-D reference, which every sheet of its span shares.
    const fn of_span(span: &'a mut SheetSpanRef) -> Self {
        let SheetSpanRef {
            row_start,
            col_start,
            row_end,
            col_end,
            flags,
            ..
        } = span;

        Self {
            row_start,
            col_start,
            row_end,
            col_end,
            flags,
        }
    }
}

impl Translation {
    fn row(self, value: u32, absolute: bool) -> Option<u32> {
        self.coordinate(value, self.row_delta, absolute, Axis::Row)
    }

    fn column(self, value: u32, absolute: bool) -> Option<u32> {
        self.coordinate(value, self.col_delta, absolute, Axis::Column)
    }

    /// A coordinate on `axis` moved by `delta` unless it is absolute. Past
    /// the sheet it is `None`, or with `wrap` the coordinate it reaches from
    /// the other edge.
    fn coordinate(self, value: u32, delta: i64, absolute: bool, axis: Axis) -> Option<u32> {
        if absolute {
            return Some(value);
        }
        let shifted = i64::from(value).checked_add(delta)?;
        let translated = if self.wrap {
            shifted.rem_euclid(i64::from(axis.length()))
        } else {
            shifted
        };
        u32::try_from(translated)
            .ok()
            .filter(|&index| index < axis.length())
    }

    /// Move the cell reference at (`row`, `column`) in place. Returns false,
    /// leaving it as it was, when it would leave the sheet.
    fn move_cell(self, row: &mut u32, column: &mut u32, flags: RefFlags) -> bool {
        let (Some(next_row), Some(next_col)) = (
            self.row(*row, flags.row_abs()),
            self.column(*column, flags.col_abs()),
        ) else {
            return false;
        };
        *row = next_row;
        *column = next_col;
        true
    }

    /// Move the range reference with `corners` in place, putting its edges
    /// back in order after a wrap. Returns false, leaving it as it was, when
    /// a corner would leave the sheet.
    fn move_range(self, corners: RangeCorners<'_>) -> bool {
        let RangeCorners {
            row_start: r0,
            col_start: c0,
            row_end: r1,
            col_end: c1,
            flags,
        } = corners;

        let (Some(next_r0), Some(next_c0), Some(next_r1), Some(next_c1)) = (
            self.row(*r0, flags.start.row_abs()),
            self.column(*c0, flags.start.col_abs()),
            self.row(*r1, flags.end.row_abs()),
            self.column(*c1, flags.end.col_abs()),
        ) else {
            return false;
        };
        (*r0, *c0, *r1, *c1) = (next_r0, next_c0, next_r1, next_c1);
        if self.wrap {
            order_wrapped_edges(r0, r1, flags, true);
            order_wrapped_edges(c0, c1, flags, false);
        }
        true
    }
}

/// How [`turn_reference`] turns references, with the cell of the formula before and after.
#[derive(Clone, Copy)]
struct Turn {
    from: CellPos,
    to: CellPos,
}

impl Turn {
    /// The new row and column, which can lie outside of the sheet.
    fn place(self, row: u32, column: u32) -> (i64, i64) {
        let distance = |place: u32, from: u32| i64::from(place) - i64::from(from);
        (
            i64::from(self.to.row.index()) + distance(column, self.from.col.index()),
            i64::from(self.to.col.index()) + distance(row, self.from.row.index()),
        )
    }

    /// As [`Translation::move_cell`].
    fn turn_cell(self, row: &mut u32, column: &mut u32, flags: RefFlags) -> bool {
        if flags.row_abs() || flags.col_abs() {
            return true;
        }

        let (turned_row, turned_column) = self.place(*row, *column);
        let Some(turned) = in_sheet(turned_row, turned_column) else {
            return false;
        };

        (*row, *column) = (turned.row.index(), turned.col.index());
        true
    }

    /// As [`Translation::move_range`].
    fn turn_range(self, corners: RangeCorners<'_>) -> bool {
        let RangeCorners {
            row_start: r0,
            col_start: c0,
            row_end: r1,
            col_end: c1,
            flags,
        } = corners;
        let is_columns = *r0 == 0 && *r1 == SHEET_ROWS - 1;
        let is_rows = *c0 == 0 && *c1 == SHEET_COLS - 1;
        let has_dollar = |end: RefFlags| {
            // Those of whole lines have none on the axis that they fill.
            (end.row_abs() && !is_columns) || (end.col_abs() && !is_rows)
        };
        if has_dollar(flags.start) || has_dollar(flags.end) {
            return true;
        }

        let (mut last_row, mut last_column) = self.place(*r1, *c1);
        if is_columns {
            last_column = last_column.min(i64::from(SHEET_COLS - 1));
        }
        if is_rows {
            last_row = last_row.min(i64::from(SHEET_ROWS - 1));
        }
        let (first_row, first_column) = self.place(*r0, *c0);
        let (Some(first), Some(last)) = (
            in_sheet(first_row, first_column),
            in_sheet(last_row, last_column),
        ) else {
            return false;
        };

        (*r0, *c0) = (first.row.index(), first.col.index());
        (*r1, *c1) = (last.row.index(), last.col.index());
        if is_columns || is_rows {
            flags.start = RefFlags::new(is_rows, is_columns);
            flags.end = flags.start;
        }
        true
    }
}

fn in_sheet(row: i64, column: i64) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(u32::try_from(row).ok()?)?,
        col: Col::new(u32::try_from(column).ok()?)?,
    })
}

/// Move the relative references in `ast` by `translation`. Returns false
/// when `ast` is itself a reference that would leave the sheet; a child that
/// would leave it becomes `#REF!` in place.
fn translate_relative_refs_inner(ast: &mut Ast, translation: Translation) -> bool {
    let mut translate_child = |child: &mut Ast| {
        if !translate_relative_refs_inner(child, translation) {
            *child = Ast::InvalidRef;
        }
        false
    };

    match ast {
        Ast::Cell(row, column, flags) | Ast::AbsCell(_, row, column, flags) => {
            translation.move_cell(row, column, *flags)
        }
        Ast::Detached(reference) => {
            translate_relative_refs_inner(&mut reference.target, translation)
        }
        Ast::Range(row_start, col_start, row_end, col_end, flags)
        | Ast::AbsRange(_, row_start, col_start, row_end, col_end, flags) => translation
            .move_range(RangeCorners {
                row_start,
                col_start,
                row_end,
                col_end,
                flags,
            }),
        Ast::SheetSpan(span) => translation.move_range(RangeCorners::of_span(span)),
        Ast::LetSlot { expression, .. } => translate_relative_refs_inner(expression, translation),
        Ast::Func(..)
        | Ast::UnknownFunc(_)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::Lambda(_) => {
            ast.fold_children_mut(&mut translate_child);
            true
        }

        // A defined name's formula is moved to the cell that uses it when the
        // name is read (`translate_name_refs`).
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::LetName { .. }
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::InvalidRef
        | Ast::Array(_)
        | Ast::Parameter { .. }
        | Ast::RegexPattern(_) => true,
    }
}
