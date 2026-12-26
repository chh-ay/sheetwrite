use sheetwrite_base::place::Axis;
use sheetwrite_base::shift::LineShift;

use crate::record::{record, whole_number};

whole_number! {
    FrozenRowCount(u32), 1..=1_048_575
}

whole_number! {
    FrozenColumnCount(u32), 1..=16_383
}

record! {
    /// The first rows and columns that stay in sight.
    #[derive(Copy, Default)]
    FrozenPanes {
        rows: Option<FrozenRowCount> = "rowCount",
        columns: Option<FrozenColumnCount> = "columnCount",
    }
}

impl FrozenPanes {
    pub(crate) fn after_shift(self, shift: LineShift) -> Self {
        let mut after = self;
        match shift.axis() {
            Axis::Row => {
                after.rows = self
                    .rows
                    .and_then(|count| FrozenRowCount::new(count_after_shift(count.get(), shift)));
            }
            Axis::Column => {
                after.columns = self.columns.and_then(|count| {
                    FrozenColumnCount::new(count_after_shift(count.get(), shift))
                });
            }
        }

        after
    }
}

/// As in Excel: lines inserted before the freeze line are frozen too, those at
/// the line aren't, and one line stays frozen when all of them are removed.
fn count_after_shift(count: u32, shift: LineShift) -> u32 {
    let without = |first: u32, last: u32| {
        let removed_count = (last + 1).min(count).saturating_sub(first);
        count - removed_count
    };
    let with = |kept_count: u32, first: u32, added_count: u32| {
        if first < kept_count {
            kept_count + added_count
        } else {
            kept_count
        }
    };

    let after = match shift {
        LineShift::Insert(lines) => with(count, lines.first(), lines.count()),
        LineShift::Remove(lines) => without(lines.first(), lines.last()),
        LineShift::Move(moved) => {
            let (from, landing) = (moved.from(), moved.landing());
            with(
                without(from.first(), from.last()),
                landing.first(),
                landing.count(),
            )
        }
    };

    after.clamp(1, shift.axis().length() - 1)
}

#[cfg(test)]
mod tests;
