//! How high each row of a sheet is shown. A view scrolls by the sum of them all, so it needs more
//! than the rows in sight.

use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{RowHeight, SheetId};

use super::CellStore;
use crate::row_visibility::SkippedRows;

#[derive(Clone, Debug, PartialEq)]
pub enum RowSize {
    /// By hand, in a closed group or by a filter.
    Hidden,
    AsByDefault,
    Own(RowHeight),
}

/// In order, and two that touch differ.
#[derive(Default)]
struct SizedRows(Vec<(u32, u32, RowSize)>);

impl SizedRows {
    fn push(&mut self, first: u32, last: u32, size: RowSize) {
        match self.0.last_mut() {
            Some((_, end, before)) if *end + 1 == first && *before == size => *end = last,
            _ => self.0.push((first, last, size)),
        }
    }
}

impl CellStore {
    /// The rows that are shown differently than the sheet's defaults say; none for a missing
    /// sheet. Where the defaults hide rows, these are all rows that are shown.
    #[must_use]
    #[expect(clippy::expect_used, reason = "both lists hold rows of the sheet")]
    pub fn row_sizes(&self, sheet_id: &SheetId) -> Vec<(Lines, RowSize)> {
        let Some(sheet) = self.tabs.with_id(sheet_id) else {
            return Vec::new();
        };
        let settings = self.settings_of(sheet_id);
        let hides_rows = settings.is_some_and(|own| own.line_defaults.hides_rows);
        let visibility = &self.sheets[sheet].visibility;
        let mut hidden = visibility
            .hidden_rows(SkippedRows::Hidden)
            .into_runs()
            .peekable();

        let mut sized = SizedRows::default();
        for (lines, own) in settings.into_iter().flat_map(|all| all.rows.iter()) {
            let size = match &own.height {
                Some(height) => RowSize::Own(height.clone()),
                None if hides_rows => RowSize::AsByDefault,
                None => continue,
            };

            let mut first = lines.first();
            while let Some(&(start, end)) = hidden.peek() {
                if start > lines.last() {
                    break;
                }
                if first < start {
                    sized.push(first, start - 1, size.clone());
                }
                first = first.max(end + 1);
                if end > lines.last() {
                    break;
                }
                if !hides_rows {
                    sized.push(start, end, RowSize::Hidden);
                }
                hidden.next();
            }
            if first <= lines.last() {
                sized.push(first, lines.last(), size);
            }
        }
        if !hides_rows {
            for (start, end) in hidden {
                sized.push(start, end, RowSize::Hidden);
            }
        }

        let rows = sized.0.into_iter().map(|(first, last, size)| {
            let lines = Lines::between(Axis::Row, first, last);
            (lines.expect("rows of the sheet"), size)
        });
        rows.collect()
    }
}

#[cfg(test)]
mod tests;
