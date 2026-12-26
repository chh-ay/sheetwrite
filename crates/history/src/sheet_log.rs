use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::shift::LineShift;

use crate::line_origins::LineReplay;
use crate::log_mismatch::LogMismatch;
use crate::writers::{Writer, Writes};
use crate::Sheet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetSize {
    row_count: u32,
    column_count: u32,
}

impl SheetSize {
    /// `None` for more rows or columns than Excel has.
    #[must_use]
    pub fn new(row_count: u32, column_count: u32) -> Option<Self> {
        let fits = row_count <= Axis::Row.length() && column_count <= Axis::Column.length();
        fits.then_some(Self {
            row_count,
            column_count,
        })
    }

    const fn along(self, axis: Axis) -> u32 {
        match axis {
            Axis::Row => self.row_count,
            Axis::Column => self.column_count,
        }
    }
}

/// How a sheet was when the kept part of the log began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogStart {
    /// The log reaches back to the earlier version, which had the sheet in this size.
    Earlier(SheetSize),
    /// The beginning of the log is lost. The earlier version had the sheet in this size, and
    /// its lines are matched by position up to where the log begins.
    AfterLostPart(SheetSize),
    /// The log adds the sheet, in this size.
    Added(SheetSize),
    /// The lost part of the log added the sheet.
    AddedInLostPart,
    /// The log removes the sheet that the earlier version had, and adds another one with the
    /// same identity.
    Replaced {
        earlier: SheetSize,
        added: SheetSize,
    },
}

#[derive(Clone, Copy, Debug)]
enum Entry {
    Shift(LineShift, Writer),
    Write(Area, Writer),
}

/// What the log between two versions says about one sheet, in its order. Only
/// [`Self::finish`] makes a [`Sheet`] of it, so nothing is compared before the log ends.
#[derive(Debug)]
pub struct SheetLog {
    start: LogStart,
    entries: Vec<Entry>,
}

impl SheetLog {
    #[must_use]
    pub const fn new(start: LogStart) -> Self {
        Self {
            start,
            entries: Vec::new(),
        }
    }

    pub fn shift(&mut self, shift: LineShift, author: Writer) {
        self.entries.push(Entry::Shift(shift, author));
    }

    pub fn note_write(&mut self, area: Area, writer: Writer) {
        self.entries.push(Entry::Write(area, writer));
    }

    /// `later` is the size of the sheet in the later version, where the log ends.
    pub fn finish(self, later: SheetSize) -> Result<Sheet, LogMismatch> {
        let mut rows = self.replay(Axis::Row, later)?;
        let mut columns = self.replay(Axis::Column, later)?;
        let mut writes = Writes::default();

        for entry in self.entries {
            match entry {
                Entry::Write(area, writer) => writes.add(area, writer),
                Entry::Shift(shift, author) => {
                    match shift.axis() {
                        Axis::Row => rows.apply(shift, author)?,
                        Axis::Column => columns.apply(shift, author)?,
                    }
                    writes.apply(shift);
                }
            }
        }

        Ok(Sheet {
            rows: rows.finish(),
            columns: columns.finish(),
            writes,
            is_added: matches!(self.start, LogStart::Added(_) | LogStart::AddedInLostPart),
        })
    }

    /// The lines as they were when the log began: the later ones without what the log did.
    fn replay(&self, axis: Axis, later: SheetSize) -> Result<LineReplay, LogMismatch> {
        let mut count = i64::from(later.along(axis));
        for entry in &self.entries {
            match entry {
                Entry::Shift(LineShift::Insert(lines), _) if lines.axis() == axis => {
                    count -= i64::from(lines.count());
                }
                Entry::Shift(LineShift::Remove(lines), _) if lines.axis() == axis => {
                    count += i64::from(lines.count());
                }
                Entry::Shift(..) | Entry::Write(..) => {}
            }
        }

        let start = u32::try_from(count).ok();
        let expected = match self.start {
            LogStart::Earlier(size) | LogStart::Added(size) => Some(size),
            LogStart::Replaced { added, .. } => Some(added),
            LogStart::AfterLostPart(_) | LogStart::AddedInLostPart => None,
        };
        let expected_count = expected.map(|size| size.along(axis));
        let Some(start_count) =
            start.filter(|_| expected_count.is_none_or(|own| Some(own) == start))
        else {
            return Err(LogMismatch::OtherSize {
                axis,
                logged: count,
                expected: expected_count,
            });
        };

        let (earlier, kept_count) = match self.start {
            LogStart::Earlier(size) | LogStart::AfterLostPart(size) => {
                (size.along(axis), start_count.min(size.along(axis)))
            }
            LogStart::Added(_) | LogStart::AddedInLostPart => (0, 0),
            LogStart::Replaced { earlier, .. } => (earlier.along(axis), 0),
        };
        Ok(LineReplay::new(axis, start_count, earlier, kept_count))
    }
}
