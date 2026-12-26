//! The rows or columns of a sheet as numbers that they keep, so that two orders of them
//! can be compared. Each edit cuts them into a few stretches more, however long the
//! sheet is.

use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;

/// Lines with one number after the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stretch {
    first: u64,
    count: u64,
}

/// Who inserted lines, which gives them their numbers.
#[derive(Clone, Copy, Debug)]
pub(super) enum InsertedBy {
    Me,
    Other,
}

#[derive(Clone, Debug)]
pub(super) struct LineOrder {
    axis: Axis,
    stretches: Vec<Stretch>,
}

impl Stretch {
    const fn end(self) -> u64 {
        self.first + self.count
    }

    /// Its lines from the one at `offset` on, if there are any.
    fn after(self, offset: u64) -> Option<Self> {
        (offset < self.count).then(|| self.split(offset)[1])
    }

    /// Its lines before the one at `offset`, and the others.
    const fn split(self, offset: u64) -> [Self; 2] {
        [
            Self {
                first: self.first,
                count: offset,
            },
            Self {
                first: self.first + offset,
                count: self.count - offset,
            },
        ]
    }
}

impl InsertedBy {
    /// Past the numbers of all lines that a sheet can have.
    const fn first_number(self) -> u64 {
        match self {
            Self::Me => 1 << 40,
            Self::Other => 1 << 41,
        }
    }
}

impl LineOrder {
    /// Twice as many lines as a sheet has, so that none is pushed off it.
    pub(super) fn new(axis: Axis) -> Self {
        let whole = Stretch {
            first: 0,
            count: u64::from(axis.length()) * 2,
        };
        Self {
            axis,
            stretches: vec![whole],
        }
    }

    /// Lines that the same person inserts twice are the same lines.
    pub(super) fn edit(&mut self, edit: LineShift, inserted_by: InsertedBy) {
        match edit {
            LineShift::Insert(lines) => {
                let inserted = Stretch {
                    first: inserted_by.first_number(),
                    count: u64::from(lines.count()),
                };
                self.put(u64::from(lines.first()), vec![inserted]);
            }
            LineShift::Remove(lines) => {
                self.take(u64::from(lines.first()), u64::from(lines.count()));
            }
            LineShift::Move(moved) => {
                let from = moved.from();
                let taken = self.take(u64::from(from.first()), u64::from(from.count()));
                self.put(u64::from(moved.landing().first()), taken);
            }
        }
    }

    /// The edits that make `target` of this order, one after the other. `None` when one
    /// would be past the end of a sheet.
    pub(super) fn edits_to(mut self, target: &Self) -> Option<Vec<LineShift>> {
        let mut edits = Vec::new();

        // From the last one, so that the places before it stay as they are.
        for (place, count) in self.places_not_in(target).into_iter().rev() {
            self.take(place, count);
            edits.push(LineShift::Remove(self.lines(place, count)?));
        }

        let mut place = 0;
        let mut wanted: Vec<Stretch> = target.stretches.iter().rev().copied().collect();
        while let Some(stretch) = wanted.pop() {
            let Some((at, together)) = self.place_of(stretch) else {
                edits.push(LineShift::Insert(self.lines(place, stretch.count)?));
                self.put(place, vec![stretch]);
                place += stretch.count;
                continue;
            };

            if at != place {
                edits.push(LineShift::Move(self.swap(place, at - place, together)?));
            }
            place += together;
            wanted.extend(stretch.after(together));
        }

        Some(edits)
    }

    /// Two neighbours trade places: `before` lines from `place` on, and the `after`
    /// ones that follow. As a move of the shorter one, which is what a person does.
    fn swap(&mut self, place: u64, before: u64, after: u64) -> Option<LineMove> {
        let taken = self.take(place, before);
        self.put(place + after, taken);

        let (from, to) = if before <= after {
            (self.lines(place, before)?, place + after)
        } else {
            (self.lines(place + before, after)?, place)
        };
        LineMove::new(from, u32::try_from(to).ok()?)
    }

    fn lines(&self, place: u64, count: u64) -> Option<Lines> {
        Lines::new(
            self.axis,
            u32::try_from(place).ok()?,
            u32::try_from(count).ok()?,
        )
    }

    /// Where the first line of `wanted` is, and how many of them follow each other there.
    fn place_of(&self, wanted: Stretch) -> Option<(u64, u64)> {
        let mut place = 0;
        for stretch in &self.stretches {
            if (stretch.first..stretch.end()).contains(&wanted.first) {
                let skipped = wanted.first - stretch.first;
                let together = (stretch.count - skipped).min(wanted.count);
                return Some((place + skipped, together));
            }
            place += stretch.count;
        }
        None
    }

    /// Where lines are that `other` doesn't have, and how many.
    fn places_not_in(&self, other: &Self) -> Vec<(u64, u64)> {
        let mut missing = Vec::new();
        let mut place = 0;
        let mut rest: Vec<Stretch> = self.stretches.iter().rev().copied().collect();
        while let Some(stretch) = rest.pop() {
            let known = other.place_of(stretch).map(|(_, together)| together);
            let count = known.unwrap_or_else(|| other.unknown_from(stretch));

            if known.is_none() {
                missing.push((place, count));
            }
            place += count;
            rest.extend(stretch.after(count));
        }
        missing
    }

    /// How many lines of the stretch, whose first one isn't here, come before one that is.
    fn unknown_from(&self, stretch: Stretch) -> u64 {
        let firsts = self.stretches.iter().map(|known| known.first);
        let next = firsts.filter(|&first| first > stretch.first).min();
        next.map_or(stretch.count, |first| {
            stretch.count.min(first - stretch.first)
        })
    }

    /// The index of the stretch that starts at `place`, which it cuts there.
    fn cut_at(&mut self, place: u64) -> usize {
        let mut start = 0;
        for index in 0..self.stretches.len() {
            let stretch = self.stretches[index];
            if place == start {
                return index;
            }
            if place < start + stretch.count {
                self.stretches
                    .splice(index..=index, stretch.split(place - start));
                return index + 1;
            }
            start += stretch.count;
        }
        self.stretches.len()
    }

    fn take(&mut self, place: u64, count: u64) -> Vec<Stretch> {
        let first = self.cut_at(place);
        let end = self.cut_at(place + count);
        self.stretches.splice(first..end, []).collect()
    }

    fn put(&mut self, place: u64, stretches: Vec<Stretch>) {
        let index = self.cut_at(place);
        self.stretches.splice(index..index, stretches);
    }
}
