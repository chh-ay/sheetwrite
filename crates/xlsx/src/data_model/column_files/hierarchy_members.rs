//! The members of a hierarchy: each different path of values from the outermost level down, as rows
//! hold them.

use sheetwrite_base::number_conversion::u32_from_usize;

use super::packing::{index_of, NewColumn};

/// The members of a level stand after those of the level above it, in the order of their parents
/// and then of their values.
#[derive(Debug, Default)]
pub(in crate::data_model) struct Members {
    /// The place of each level's first member.
    pub(in crate::data_model) level_starts: Vec<usize>,
    pub(in crate::data_model) ids: Vec<i32>,
    /// The place of each member's parent; [`Self::NONE`] on the outermost level.
    pub(in crate::data_model) parents: Vec<i32>,
    /// [`Self::NONE`] on the innermost level.
    pub(in crate::data_model) first_children: Vec<i32>,
    /// [`Self::NONE`] on the innermost level.
    pub(in crate::data_model) child_counts: Vec<i32>,
}

impl Members {
    pub(in crate::data_model) const NONE: i32 = -1;

    pub(in crate::data_model) fn of(levels: &[NewColumn<'_>]) -> Self {
        let mut members = Self::default();
        let row_count = levels.first().map_or(0, |level| level.ids.len());
        let mut parent_of_row = vec![Self::NONE; row_count];
        for level in levels {
            members.add_level(level, &mut parent_of_row);
        }
        members
    }

    fn add_level(&mut self, level: &NewColumn<'_>, parent_of_row: &mut [i32]) {
        let places = level.places();
        let rows = parent_of_row.iter().zip(&*level.ids);
        let member_of_row: Vec<(i32, i32)> = rows
            .map(|(parent, id)| (*parent, places[index_of(*id)]))
            .collect();
        let mut found = member_of_row.clone();
        found.sort_unstable();
        found.dedup();

        let start = self.ids.len();
        self.level_starts.push(start);
        for (place, (parent, order)) in (start..).zip(&found) {
            self.ids.push(level.in_order[index_of(*order)]);
            self.parents.push(*parent);
            self.first_children.push(Self::NONE);
            self.child_counts.push(Self::NONE);
            self.count_child(*parent, place);
        }

        for (parent, member) in parent_of_row.iter_mut().zip(&member_of_row) {
            let place = start + found.partition_point(|known| known < member);
            *parent = as_record(place);
        }
    }

    fn count_child(&mut self, parent: i32, place: usize) {
        if parent == Self::NONE {
            return;
        }

        let index = index_of(parent);
        if self.first_children[index] == Self::NONE {
            self.first_children[index] = as_record(place);
            self.child_counts[index] = 0;
        }
        self.child_counts[index] += 1;
    }
}

fn as_record(place: usize) -> i32 {
    u32_from_usize(place).cast_signed()
}
