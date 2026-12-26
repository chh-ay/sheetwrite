use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::Carried;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use crate::address::areas::Areas;
use crate::record::text_length::is_within;
use crate::record::{
    checked_list, checked_text, choice, decimal_number, one_of, record, whole_number,
};
use crate::record::{Fields, Input, ObjectWriter, Record};

record! {
    /// How a sheet prints. What is left out is up to the printer or the app.
    #[derive(Default)]
    PageSetup {
        /// Only these areas print, each on pages of its own.
        areas: Option<Areas> = "areas",
        /// Rows that every page repeats at its top.
        title_rows: Option<TitleRows> = "titleRows",
        /// Columns that every page repeats at its left.
        title_columns: Option<TitleColumns> = "titleColumns",
        row_breaks: Option<PageBreaks> = "rowBreaks",
        column_breaks: Option<PageBreaks> = "columnBreaks",
        paper: Option<PaperNumber> = "paper",
        orientation: Option<PageOrientation> = "orientation",
        size: Option<PrintSize> = "size",
        margins: Option<PageMargins> = "margins",
        is_centered_horizontally: bool = "isCenteredHorizontally",
        is_centered_vertically: bool = "isCenteredVertically",
        prints_grid_lines: bool = "printsGridLines",
        prints_headings: bool = "printsHeadings",
        is_black_and_white: bool = "isBlackAndWhite",
        is_draft: bool = "isDraft",
        goes_right_before_down: bool = "goesRightBeforeDown",
        first_page_number: Option<PageNumber> = "firstPageNumber",
        notes: Option<PrintedNotes> = "notes",
        errors: Option<PrintedErrors> = "errors",
        texts: Option<PageTexts> = "texts",
    }
}

macro_rules! title_lines {
    ($title:ident, $axis:expr) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $title(Lines);

        impl $title {
            /// `last` belongs to them.
            #[must_use]
            pub fn new(first: u32, last: u32) -> Option<Self> {
                Lines::between($axis, first, last).map(Self)
            }

            #[must_use]
            pub const fn lines(self) -> Lines {
                self.0
            }

            fn after_shift(self, shift: LineShift) -> Option<Self> {
                shift.carry(self.0).map(Self)
            }
        }

        impl Record for $title {
            fn read(input: &mut Input<'_, '_>) -> Self {
                let fields = Fields::open(input, &["firstIndex", "lastIndex"]);
                let title = Self::new(fields.field("firstIndex"), fields.field("lastIndex"));
                input.checked(title, || Self(FIRST_ROW))
            }

            fn write(&self, out: &mut String) {
                let mut object = ObjectWriter::open(out);
                object.field("firstIndex", &self.0.first());
                object.field("lastIndex", &self.0.last());
                object.close();
            }
        }
    };
}

title_lines!(TitleRows, Axis::Row);
title_lines!(TitleColumns, Axis::Column);

/// Stands in after a fault.
const FIRST_ROW: Lines = match Lines::new(Axis::Row, 0, 1) {
    Some(row) => row,
    None => unreachable!(),
};

checked_list! {
    /// A page ends before each of these rows or columns.
    PageBreaks of u32, up to BREAKS_MAX, if are_breaks
}

/// As many as Excel keeps for the rows, and for the columns.
const BREAKS_MAX: usize = 1_026;

fn are_breaks(lines: &[u32]) -> bool {
    lines.first().is_none_or(|&first| first > 0)
        && lines.last().is_none_or(|&last| last < Axis::Row.length())
        && lines.is_sorted_by(|before, line| before < line)
}

whole_number! {
    /// The number Windows gives a paper size: 1 is Letter, 9 is A4.
    PaperNumber(u16), 1..=32_767
}

choice! {
    PageOrientation {
        Portrait = "portrait",
        Landscape = "landscape",
    }
}

one_of! {
    PrintSize {
        Percent(PrintPercent) = "percent",
        FitPages(PageCounts) = "fitPages",
    }
}

whole_number! {
    PrintPercent(u16), 10..=400
}

record! {
    /// As many pages as it takes in a direction without a count.
    PageCounts {
        wide: Option<PageCount> = "wide",
        tall: Option<PageCount> = "tall",
    }
}

whole_number! {
    PageCount(u16), 1..=32_767
}

whole_number! {
    PageNumber(u16), 0..=32_767
}

record! {
    PageMargins {
        left: Inches = "left",
        right: Inches = "right",
        top: Inches = "top",
        bottom: Inches = "bottom",
        header: Inches = "header",
        footer: Inches = "footer",
    }
}

decimal_number!(Inches, 0.0..=49.0);

choice! {
    PrintedNotes {
        AtTheEnd = "atTheEnd",
        AsShown = "asShown",
    }
}

choice! {
    PrintedErrors {
        Blank = "blank",
        Dashes = "dashes",
        NotAvailable = "notAvailable",
    }
}

record! {
    PageTexts {
        /// On every page, or on odd ones when the even ones have their own.
        all_or_odd_pages: Option<HeaderAndFooter> = "allOrOddPages",
        even_pages: Option<HeaderAndFooter> = "evenPages",
        first_page: Option<HeaderAndFooter> = "firstPage",
        keeps_its_size: bool = "keepsItsSize",
        ignores_page_margins: bool = "ignoresPageMargins",
    }
}

record! {
    HeaderAndFooter {
        header: Option<PageText> = "header",
        footer: Option<PageText> = "footer",
    }
}

checked_text! {
    /// With Excel's codes, such as `&P` for the page's number.
    PageText: fits_on_a_page
}

fn fits_on_a_page(text: &str) -> bool {
    is_within(text, 255)
}

impl PageSetup {
    /// Print areas and title lines go where a reference to them goes, and a page
    /// break goes with the line after it.
    pub(crate) fn after_shift(&self, shift: Shift) -> Self {
        let carry = |area: Area| match shift.carry(area) {
            Carried::Same => Some(area),
            Carried::At(after) => Some(after),
            Carried::Gone => None,
        };

        let mut after = Self {
            areas: self.areas.as_ref().and_then(|areas| {
                Areas::new(areas.as_slice().iter().copied().filter_map(carry).collect())
            }),
            ..self.clone()
        };

        if let Shift::Lines(lines) = shift {
            let breaks = match lines.axis() {
                Axis::Row => {
                    after.title_rows = self.title_rows.and_then(|title| title.after_shift(lines));
                    &mut after.row_breaks
                }
                Axis::Column => {
                    after.title_columns = self
                        .title_columns
                        .and_then(|title| title.after_shift(lines));
                    &mut after.column_breaks
                }
            };
            *breaks = breaks.take().and_then(|own| own.after_shift(lines));
        }

        after
    }
}

impl PageBreaks {
    fn after_shift(&self, shift: LineShift) -> Option<Self> {
        let mut lines = Vec::with_capacity(self.0.len());
        let carried = self.0.iter().filter_map(|&line| shift.carry_line(line));
        for line in carried.filter(|&line| line > 0) {
            if let Err(place) = lines.binary_search(&line) {
                lines.insert(place, line);
            }
        }

        (!lines.is_empty()).then_some(Self(lines))
    }
}

#[cfg(test)]
mod tests;
