use std::fmt;

use sheetwrite_base::place::Axis;
use sheetwrite_base::shift::LineShift;

/// The log and the two versions do not belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogMismatch {
    /// The edit reaches past the sheet as it was then.
    OutsideSheet(LineShift),
    /// The log leads from `logged` lines to the later version, and not from the `expected` ones.
    /// `None` when only a negative count is wrong.
    OtherSize {
        axis: Axis,
        logged: i64,
        expected: Option<u32>,
    },
}

const fn lines_word(axis: Axis) -> &'static str {
    match axis {
        Axis::Row => "rows",
        Axis::Column => "columns",
    }
}

impl fmt::Display for LogMismatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::OutsideSheet(shift) => {
                let lines = match shift {
                    LineShift::Insert(lines) | LineShift::Remove(lines) => lines,
                    LineShift::Move(moved) => moved.from(),
                };

                write!(
                    formatter,
                    "a logged edit is outside the sheet: {} {} from {}, counted from 0",
                    lines.count(),
                    lines_word(lines.axis()),
                    lines.first()
                )
            }
            Self::OtherSize {
                axis,
                logged,
                expected,
            } => {
                let lines = lines_word(axis);
                write!(formatter, "the log begins with {logged} {lines}")?;

                expected.map_or(Ok(()), |count| {
                    write!(formatter, ", the version has {count}")
                })
            }
        }
    }
}

impl std::error::Error for LogMismatch {}
