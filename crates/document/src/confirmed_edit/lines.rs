use sheetwrite_base::a1_notation::{read_written_area, write_column_letters};
use sheetwrite_base::{Axis, Lines};

use crate::record::{Fields, Input, ObjectWriter, Record};

/// Whole rows as `5:6`, whole columns as `B:C`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WrittenLines(pub(super) Lines);

/// As an area, all columns are the same cells as all rows, and are written as those.
const ALL_COLUMNS: &str = "A:XFD";

impl Record for WrittenLines {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        let axis = if text.starts_with(|first: char| first.is_ascii_digit()) {
            Axis::Row
        } else {
            Axis::Column
        };
        let lines = if text == ALL_COLUMNS {
            Lines::new(axis, 0, axis.length())
        } else {
            read_written_area(&text).map(|area| area.lines(axis))
        };

        // `B2:C5` names cells.
        let read = lines.map(Self).filter(|own| own.text() == text);
        read.unwrap_or_else(|| {
            input.explain(|| "needs whole rows such as 5:6, or columns such as B:C".to_owned());
            Self(FIRST_ROW)
        })
    }

    fn write(&self, out: &mut String) {
        out.push('"');
        out.push_str(&self.text());
        out.push('"');
    }
}

const FIRST_ROW: Lines = match Lines::new(Axis::Row, 0, 1) {
    Some(lines) => lines,
    None => unreachable!(),
};

/// Where lines were, and where they are afterwards.
pub(super) struct MovedLines {
    pub(super) from: WrittenLines,
    pub(super) to: WrittenLines,
}

impl Record for MovedLines {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["from", "to"]);
        Self {
            from: fields.field("from"),
            to: fields.field("to"),
        }
    }

    fn write(&self, out: &mut String) {
        let mut ends = ObjectWriter::open(out);
        ends.field("from", &self.from);
        ends.field("to", &self.to);
        ends.close();
    }
}

/// `[3,1]`: three cells with the style 1. `[3,null]` leaves the style of three cells alone.
pub(super) struct WrittenRun {
    pub(super) cell_count: u64,
    pub(super) style: Option<u32>,
}

/// More cells than any sheet has, and few enough that no list of runs counts past `u64`.
const RUN_CELLS_MAX: u64 = 1 << 35;

impl Record for WrittenRun {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let mut cell_count = None;
        let mut style = None;
        input.each_entry(2, |part| {
            if cell_count.is_none() {
                cell_count = Some(part.whole_number::<u64>().unwrap_or(0));
            } else {
                style = Some((!part.is_null()).then(|| part.whole_number().unwrap_or(u32::MAX)));
            }
        });

        let counted = cell_count.filter(|count| (1..=RUN_CELLS_MAX).contains(count));
        let run = counted.zip(style);
        if run.is_none() {
            input.explain(|| "needs a count of cells and their style".to_owned());
        }
        let (count, place) = run.unwrap_or((1, None));
        Self {
            cell_count: count,
            style: place,
        }
    }

    fn write(&self, out: &mut String) {
        out.push_str(&format!("[{},", self.cell_count));
        self.style.write(out);
        out.push(']');
    }
}

impl WrittenLines {
    fn text(self) -> String {
        let Self(lines) = self;
        match lines.axis() {
            Axis::Row => format!("{}:{}", lines.first() + 1, lines.last() + 1),
            Axis::Column => {
                let mut text = String::new();
                write_column_letters(lines.first(), &mut text);
                text.push(':');
                write_column_letters(lines.last(), &mut text);
                text
            }
        }
    }
}
