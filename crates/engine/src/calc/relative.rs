//! Moving relative references when a formula is copied or filled.

use super::*;
use sheetwrite_base::Axis;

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

/// Whether a copy of `source`, moved by `shift` rows and columns, is `copy`.
/// Both are formulas of the sheet `own_sheet`.
pub(crate) fn is_moved_copy(
    source: &Ast,
    copy: &Ast,
    shift: (i64, i64),
    own_sheet: SheetHandle,
) -> bool {
    let compared = MovedCopy { shift, own_sheet };
    compared.holds(source, copy, 0)
}

#[derive(Clone, Copy)]
struct MovedCopy {
    shift: (i64, i64),
    own_sheet: SheetHandle,
}

/// The sheet and the two ends of a reference; one cell is both ends.
type PlacedReference = (SheetHandle, [(u32, u32); 2], RangeFlags);

impl MovedCopy {
    fn holds(self, source: &Ast, copy: &Ast, depth: usize) -> bool {
        if depth > FORMULA_RECURSION_LIMIT {
            return false;
        }

        let is_same = |one: &Ast, other: &Ast| self.holds(one, other, depth + 1);
        let are_same = |ones: &[Ast], others: &[Ast]| {
            ones.len() == others.len()
                && ones
                    .iter()
                    .zip(others)
                    .all(|(one, other)| is_same(one, other))
        };

        match (source, copy) {
            (Ast::Cell(..) | Ast::AbsCell(..), Ast::Cell(..) | Ast::AbsCell(..))
            | (Ast::Range(..) | Ast::AbsRange(..), Ast::Range(..) | Ast::AbsRange(..)) => {
                self.placed(source).zip(self.placed(copy)).is_some_and(
                    |((sheet, ends, flags), (copy_sheet, copy_ends, copy_flags))| {
                        sheet == copy_sheet && self.moves(ends, flags, copy_ends, copy_flags)
                    },
                )
            }
            (Ast::SheetCell(_), Ast::SheetCell(_))
            | (Ast::SheetRange(_), Ast::SheetRange(_))
            | (Ast::SheetSpan(_), Ast::SheetSpan(_)) => self.holds_elsewhere(source, copy),
            // `[@Amount]` holds the row of its formula.
            (Ast::Structured(one), Ast::Structured(other)) => {
                (one.table, one.section, one.columns())
                    == (other.table, other.section, other.columns())
            }
            (Ast::Func(func, arguments, _), Ast::Func(copy_func, copy_arguments, _)) => {
                func == copy_func && are_same(arguments, copy_arguments)
            }
            (Ast::UnknownFunc(call), Ast::UnknownFunc(copy_call)) => {
                call.name.eq_ignore_ascii_case(&copy_call.name)
                    && are_same(&call.args, &copy_call.args)
            }
            (Ast::Bin(op, left, right, _), Ast::Bin(copy_op, copy_left, copy_right, _)) => {
                op == copy_op && is_same(left, copy_left) && is_same(right, copy_right)
            }
            (Ast::Cmp(op, left, right, _), Ast::Cmp(copy_op, copy_left, copy_right, _)) => {
                op == copy_op && is_same(left, copy_left) && is_same(right, copy_right)
            }
            (Ast::Neg(one, _), Ast::Neg(other, _))
            | (Ast::Pos(one, _), Ast::Pos(other, _))
            | (Ast::Percent(one, _), Ast::Percent(other, _)) => is_same(one, other),
            (Ast::Lambda(one), Ast::Lambda(other)) => {
                one.parameters == other.parameters && is_same(&one.body, &other.body)
            }
            (Ast::Chain(one, _), Ast::Chain(other, _)) => {
                let kinds_match = one.steps.len() == other.steps.len()
                    && one.steps.iter().zip(&other.steps).all(|steps| match steps {
                        (ChainStep::Binary(operator, _), ChainStep::Binary(copy_operator, _)) => {
                            operator == copy_operator
                        }
                        (step, copy_step) => step == copy_step,
                    });

                kinds_match
                    && one
                        .operands()
                        .zip(other.operands())
                        .all(|(operand, copy_operand)| is_same(operand, copy_operand))
            }
            // Equal means the same for a leaf. A kind with operands belongs above:
            // its references move.
            (one, other) => !one.any_child(&mut |_| true) && one == other,
        }
    }

    /// For a reference to another workbook, to a missing sheet or to several.
    fn holds_elsewhere(self, source: &Ast, copy: &Ast) -> bool {
        let one_cell = |cell: &DetachedCellRef| {
            let flags = RangeFlags {
                start: cell.flags,
                end: cell.flags,
            };
            ([(cell.row, cell.column); 2], flags)
        };

        let ((ends, flags), (copy_ends, copy_flags), is_same_place) = match (source, copy) {
            (Ast::SheetCell(one), Ast::SheetCell(other)) => (
                one_cell(one),
                one_cell(other),
                one.sheet.name == other.sheet.name,
            ),
            (Ast::SheetRange(one), Ast::SheetRange(other)) => {
                let range = |range: &DetachedRangeRef| {
                    let ends = [
                        (range.row_start, range.col_start),
                        (range.row_end, range.col_end),
                    ];
                    (ends, range.flags)
                };
                (range(one), range(other), one.sheet.name == other.sheet.name)
            }
            (Ast::SheetSpan(one), Ast::SheetSpan(other)) => {
                let range = |span: &SheetSpanRef| {
                    let ends = [
                        (span.row_start, span.col_start),
                        (span.row_end, span.col_end),
                    ];
                    (ends, span.flags)
                };
                let is_same_span =
                    (&one.first, &one.last, one.cell) == (&other.first, &other.last, other.cell);
                (range(one), range(other), is_same_span)
            }
            _ => return false,
        };

        is_same_place && self.moves(ends, flags, copy_ends, copy_flags)
    }

    /// `A1` and `Sheet1!A1` are the same reference on `Sheet1`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "picks the four references with a sheet of this workbook"
    )]
    fn placed(self, reference: &Ast) -> Option<PlacedReference> {
        let cell = |sheet, at, flags| {
            (
                sheet,
                [at; 2],
                RangeFlags {
                    start: flags,
                    end: flags,
                },
            )
        };

        match *reference {
            Ast::Cell(row, column, flags) => Some(cell(self.own_sheet, (row, column), flags)),
            Ast::AbsCell(sheet, row, column, flags) => {
                Some(cell(sheet.handle, (row, column), flags))
            }
            Ast::Range(top, left, bottom, right, flags) => {
                Some((self.own_sheet, [(top, left), (bottom, right)], flags))
            }
            Ast::AbsRange(sheet, top, left, bottom, right, flags) => {
                Some((sheet.handle, [(top, left), (bottom, right)], flags))
            }
            _ => None,
        }
    }

    fn moves(
        self,
        ends: [(u32, u32); 2],
        flags: RangeFlags,
        copy_ends: [(u32, u32); 2],
        copy_flags: RangeFlags,
    ) -> bool {
        let is_moved = |from: u32, to: u32, by: i64, is_fixed: bool| {
            i64::from(to) - i64::from(from) == if is_fixed { 0 } else { by }
        };
        let end_moves = |end: usize, marks: RefFlags, copy_marks: RefFlags| {
            let ((row, column), (copy_row, copy_column)) = (ends[end], copy_ends[end]);

            marks.with_quoted(false) == copy_marks.with_quoted(false)
                && is_moved(row, copy_row, self.shift.0, marks.row_abs())
                && is_moved(column, copy_column, self.shift.1, marks.col_abs())
        };

        end_moves(0, flags.start, copy_flags.start) && end_moves(1, flags.end, copy_flags.end)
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
        Ast::SheetCell(reference) => {
            add_end_reach(reach, (reference.row, reference.column), reference.flags);
        }
        Ast::Range(r0, c0, r1, c1, flags) | Ast::AbsRange(_, r0, c0, r1, c1, flags) => {
            add_end_reach(reach, (*r0, *c0), flags.start);
            add_end_reach(reach, (*r1, *c1), flags.end);
        }
        Ast::SheetRange(reference) => {
            let (start, end) = (reference.flags.start, reference.flags.end);
            add_end_reach(reach, (reference.row_start, reference.col_start), start);
            add_end_reach(reach, (reference.row_end, reference.col_end), end);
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
    /// The corners of a range reference to a sheet named in its own text.
    const fn of_detached(reference: &'a mut DetachedRangeRef) -> Self {
        let DetachedRangeRef {
            sheet: _,
            row_start,
            col_start,
            row_end,
            col_end,
            flags,
        } = reference;

        Self {
            row_start,
            col_start,
            row_end,
            col_end,
            flags,
        }
    }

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
        Ast::SheetCell(reference) => {
            let DetachedCellRef {
                sheet: _,
                row,
                column,
                flags,
            } = &mut **reference;

            translation.move_cell(row, column, *flags)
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
        Ast::SheetRange(reference) => translation.move_range(RangeCorners::of_detached(reference)),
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
