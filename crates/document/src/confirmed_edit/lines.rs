use sheetwrite_base::a1_notation::{read_written_area, write_column_letters};
use sheetwrite_base::{Axis, Lines};

use crate::record::{Input, Record};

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
