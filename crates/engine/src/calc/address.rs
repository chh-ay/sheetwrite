//! A1 cell, column, row and area addresses.

use sheetwrite_base::{a1_notation, CellPos};

use super::*;

/// The cell that `token` names, such as `B12` or `$B$12`.
pub(crate) fn parse_a1(token: &str) -> Option<CellRef> {
    match AreaEnd::of_name(token)? {
        AreaEnd::Cell(cell) => Some(cell),
        AreaEnd::Column(..) | AreaEnd::Row(..) => None,
    }
}

/// The 0-based index of a 1-based row number inside the sheet.
fn row_index(row_number: u32) -> Option<u32> {
    (1..=SHEET_ROWS)
        .contains(&row_number)
        .then(|| row_number - 1)
}

/// One end of an area reference: a cell (`B2`), a whole column (`$B`) or a
/// whole row (`2`).
#[derive(Clone, Copy)]
pub(crate) enum AreaEnd {
    Cell(CellRef),
    Column(u32, bool),
    Row(u32, bool),
}

impl AreaEnd {
    /// A row number arrives as a number token unless it has a `$` marker.
    pub(crate) fn of(token: &Tok<'_>) -> Option<Self> {
        match token {
            Tok::Ident(name, _) => Self::of_name(name),
            Tok::Num(number) if number.fract() == 0.0 && *number <= f64::from(SHEET_ROWS) => {
                row_index(*number as u32).map(|row| Self::Row(row, false))
            }
            Tok::Num(_)
            | Tok::Str(_)
            | Tok::Structured(_)
            | Tok::Op(_)
            | Tok::LParen
            | Tok::RParen
            | Tok::Comma
            | Tok::Semicolon
            | Tok::LBrace
            | Tok::RBrace
            | Tok::Colon
            | Tok::TrimColon(_)
            | Tok::Bang
            | Tok::Cmp(_)
            | Tok::Error(_)
            | Tok::Hash
            | Tok::Intersect
            | Tok::End => None,
        }
    }

    pub(super) fn of_name(name: &str) -> Option<Self> {
        Some(match a1_notation::AreaEnd::read(name)? {
            a1_notation::AreaEnd::Cell {
                cell: CellPos { row, col },
                has_fixed_row,
                has_fixed_column,
            } => Self::Cell(CellRef {
                row: row.index(),
                column: col.index(),
                flags: RefFlags::new(has_fixed_row, has_fixed_column),
            }),
            a1_notation::AreaEnd::Column { column, is_fixed } => {
                Self::Column(column.index(), is_fixed)
            }
            a1_notation::AreaEnd::Row { row, is_fixed } => Self::Row(row.index(), is_fixed),
        })
    }
}

/// The range between two ends of one kind; `A:1` and `A1:B` have none.
pub(crate) fn area(start: AreaEnd, end: AreaEnd) -> Option<AreaRef> {
    let whole_axis = |col_abs, row_abs| RefFlags::new(row_abs, col_abs);
    Some(match (start, end) {
        (AreaEnd::Cell(first), AreaEnd::Cell(last)) => normalize_range(first, last),
        (AreaEnd::Column(column, col_abs), AreaEnd::Column(end_col, end_abs)) => normalize_range(
            CellRef {
                row: 0,
                column,
                flags: whole_axis(col_abs, true),
            },
            CellRef {
                row: SHEET_ROWS - 1,
                column: end_col,
                flags: whole_axis(end_abs, true),
            },
        ),
        (AreaEnd::Row(row, row_abs), AreaEnd::Row(end_row, end_abs)) => normalize_range(
            CellRef {
                row,
                column: 0,
                flags: whole_axis(true, row_abs),
            },
            CellRef {
                row: end_row,
                column: SHEET_COLS - 1,
                flags: whole_axis(true, end_abs),
            },
        ),
        _ => return None,
    })
}

/// True for a whole-column range.
pub(super) const fn spans_all_rows(row_start: u32, row_end: u32) -> bool {
    row_start == 0 && row_end == SHEET_ROWS - 1
}

/// True for a whole-row range.
pub(super) const fn spans_all_cols(col_start: u32, col_end: u32) -> bool {
    col_start == 0 && col_end == SHEET_COLS - 1
}

/// The range between two written corners, as top-left and bottom-right
/// with their `$` markers swapped to match. A whole column's rows and a
/// whole row's columns are absolute.
pub(super) fn normalize_range(start: CellRef, end: CellRef) -> AreaRef {
    let CellRef { row, column, flags } = start;
    let CellRef {
        row: end_row,
        column: end_col,
        flags: end_flags,
    } = end;
    let start_flags = RefFlags::new(
        if row <= end_row {
            flags.row_abs()
        } else {
            end_flags.row_abs()
        },
        if column <= end_col {
            flags.col_abs()
        } else {
            end_flags.col_abs()
        },
    );

    let normalized_end_flags = RefFlags::new(
        if row <= end_row {
            end_flags.row_abs()
        } else {
            flags.row_abs()
        },
        if column <= end_col {
            end_flags.col_abs()
        } else {
            flags.col_abs()
        },
    );

    let mut range_flags = RangeFlags {
        start: start_flags,
        end: normalized_end_flags,
    };
    let (row_start, row_end) = (row.min(end_row), row.max(end_row));
    let (col_start, col_end) = (column.min(end_col), column.max(end_col));
    // The rows of a whole column, and the columns of a whole row, are fixed:
    // no edit or copy moves them, so they behave as absolute.
    if spans_all_rows(row_start, row_end) {
        range_flags.start.set_row_abs(true);
        range_flags.end.set_row_abs(true);
    }
    if spans_all_cols(col_start, col_end) {
        range_flags.start.set_col_abs(true);
        range_flags.end.set_col_abs(true);
    }

    AreaRef {
        first_row: row_start,
        first_column: col_start,
        last_row: row_end,
        last_column: col_end,
        flags: range_flags,
    }
}
