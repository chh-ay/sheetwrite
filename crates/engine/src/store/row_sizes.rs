//! How high each row of a sheet is shown. A view scrolls by the sum of them all, so it needs more
//! than the rows in sight.

use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{RowHeight, RowSettings, SheetId};

use super::CellStore;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowSize {
    /// By hand, in a closed group or by a filter.
    Hidden,
    AsByDefault,
    Own(RowHeight),
}

impl CellStore {
    /// The rows that are shown differently than the sheet's defaults say, in order; none for a
    /// missing sheet. Where the defaults hide rows, these are all rows that are shown.
    #[must_use]
    #[expect(clippy::expect_used, reason = "both lists hold rows of the sheet")]
    pub fn row_sizes(&self, sheet_id: &SheetId) -> Vec<(Lines, RowSize)> {
        let Some(sheet) = self.tabs.with_id(sheet_id) else {
            return Vec::new();
        };
        let settings = self.settings_of(sheet_id);
        let hides_rows = settings.is_some_and(|own| own.line_defaults.hides_rows);
        let visibility = &self.sheets[sheet].visibility;
        let hidden: Vec<_> = visibility.all_hidden_rows().into_runs().collect();

        let size_when_shown = |own: &RowSettings| {
            let height = own.height.clone().map(RowSize::Own);
            height.or_else(|| hides_rows.then_some(RowSize::AsByDefault))
        };
        let mut sized = Vec::new();
        for (lines, own) in settings.into_iter().flat_map(|all| all.rows.iter()) {
            let Some(size) = size_when_shown(own) else {
                continue;
            };
            let parts = shown_parts(lines, &hidden);
            sized.extend(parts.map(|(first, last)| (first, last, size.clone())));
        }
        if !hides_rows {
            let runs = hidden.iter();
            sized.extend(runs.map(|&(first, last)| (first, last, RowSize::Hidden)));
            sized.sort_by_key(|(first, ..)| *first);
        }
        sized.dedup_by(|next, before| {
            let is_same = before.1 + 1 == next.0 && before.2 == next.2;
            if is_same {
                before.1 = next.1;
            }
            is_same
        });

        let rows = sized.into_iter().map(|(first, last, size)| {
            let lines = Lines::between(Axis::Row, first, last);
            (lines.expect("rows of the sheet"), size)
        });
        rows.collect()
    }
}

/// What the hidden runs, which are in order, leave of `lines`: each part's first and last row.
fn shown_parts(lines: Lines, hidden: &[(u32, u32)]) -> impl Iterator<Item = (u32, u32)> + '_ {
    let after = lines.last() + 1;
    let from = hidden.partition_point(|&(_, last)| last < lines.first());
    let inside = hidden[from..]
        .iter()
        .take_while(move |(first, _)| *first < after);

    let mut next = lines.first();
    let ends = inside.copied().chain([(after, after)]);
    ends.filter_map(move |(first_hidden, last_hidden)| {
        let part = (next < first_hidden).then(|| (next, first_hidden - 1));
        next = next.max(last_hidden + 1);
        part
    })
}

#[cfg(test)]
mod tests;
