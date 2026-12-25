//! Some workbooks count days from 1904. The engine counts all dates from 1900, so theirs move when
//! they are loaded. Only the number format tells a date from another number.

use std::io::{Read, Seek};

use sheetwrite_document::NumberFormat;
use sheetwrite_xlsx::{DateSystem, WorkbookReader};

use crate::convert::usize_from_u32;
use crate::eval::number_format::{date_kind, DateKind};

/// The number that a workbook counting from 1900 has for 1 January 1904.
const DAYS_TO_1904: f64 = 1462.0;

/// Which cell formats of a workbook show dates that have to move. None if it counts from 1900.
#[derive(Debug, Default)]
pub(super) struct DateShift {
    has_dates: Vec<bool>,
}

impl DateShift {
    pub(super) fn of<F: Read + Seek>(workbook: &WorkbookReader<F>) -> Self {
        let format_count = match workbook.date_system() {
            DateSystem::From1900 => 0,
            DateSystem::From1904 => workbook.cell_format_count(),
        };
        let shows_date = |index| {
            let format = workbook.cell_format(index)?.number_format?;
            Some(shows_date(&format))
        };

        Self {
            has_dates: (0..format_count)
                .map(|index| shows_date(index).unwrap_or(false))
                .collect(),
        }
    }

    pub(super) fn apply(&self, number: f64, format: u32) -> f64 {
        let is_date = self.has_dates.get(usize_from_u32(format)).copied();
        if is_date.unwrap_or(false) {
            number + DAYS_TO_1904
        } else {
            number
        }
    }
}

fn shows_date(format: &NumberFormat) -> bool {
    match format {
        // 14 to 17 and 22 are dates everywhere, the others in East Asian versions of Excel. The
        // numbers between them are times.
        NumberFormat::BuiltIn(number) => {
            matches!(number.get(), 14..=17 | 22 | 27..=31 | 36 | 50..=54 | 57 | 58)
        }
        NumberFormat::Code(code) => date_kind(code.as_str()) == Some(DateKind::Date),
    }
}
