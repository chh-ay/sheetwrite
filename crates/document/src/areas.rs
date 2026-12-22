use sheetwrite_base::{Area, Axis};

use crate::record::{write_list, Input, Record};

/// The cells of a link, a protected range or the like: 1 to 1,024 areas, none of
/// them overlapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Areas(Vec<Area>);

impl Areas {
    pub const COUNT_MAX: usize = 1_024;

    #[must_use]
    pub fn new(areas: Vec<Area>) -> Option<Self> {
        let is_valid = (1..=Self::COUNT_MAX).contains(&areas.len()) && !has_overlap(&areas);
        is_valid.then_some(Self(areas))
    }

    /// [`Self::new`] with neighbours made one area. The time grows with the square
    /// of the count.
    #[must_use]
    pub fn joined(areas: impl Iterator<Item = Area>) -> Option<Self> {
        let mut joined = Vec::new();
        for area in areas {
            add_joined(&mut joined, area);
        }

        Self::new(joined)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Area] {
        &self.0
    }

    /// `None` when they overlap.
    pub(crate) fn joined_with(&self, other: &Self) -> Option<Self> {
        Self::joined(self.0.iter().chain(&other.0).copied())
    }

    /// The cells that `pieces` makes of each area, in as few areas as joining
    /// neighbours gives. `None` when no cell is left. The pieces must not
    /// overlap, as those of one edit never do. They can be too many: the caller
    /// asks [`Self::are_too_many`].
    pub(crate) fn replaced<I>(&self, pieces: impl Fn(Area) -> I) -> Option<Self>
    where
        I: IntoIterator<Item = Area>,
    {
        let mut joined: Vec<Area> = Vec::with_capacity(self.0.len());
        for piece in self.0.iter().copied().flat_map(pieces) {
            add_joined(&mut joined, piece);
        }

        (!joined.is_empty()).then_some(Self(joined))
    }

    /// `None` when no cell is left.
    pub(crate) fn without(&self, hole: Area) -> Option<Self> {
        self.replaced(|area| area.without(hole))
            .map(Self::cut_short)
    }

    /// The first [`Self::COUNT_MAX`] areas, for an object that may lose cells but
    /// must not stop an edit.
    pub(crate) fn cut_short(mut self) -> Self {
        self.0.truncate(Self::COUNT_MAX);
        self
    }

    pub(crate) const fn are_too_many(&self) -> bool {
        self.0.len() > Self::COUNT_MAX
    }
}

fn has_overlap(areas: &[Area]) -> bool {
    areas.iter().enumerate().any(|(position, area)| {
        let later = areas.iter().skip(position + 1);
        later.copied().any(|other| area.intersects(other))
    })
}

/// Joining can make an area that fits another one, so it is tried again.
fn add_joined(areas: &mut Vec<Area>, piece: Area) {
    let mut added = piece;
    while let Some((position, union)) = areas
        .iter()
        .enumerate()
        .find_map(|(position, area)| Some((position, union(*area, added)?)))
    {
        areas.remove(position);
        added = union;
    }

    areas.push(added);
}

/// The area that two neighbours fill together, if they fill one.
fn union(one: Area, other: Area) -> Option<Area> {
    let fills_one = |axis: Axis| {
        let (first, second) = (one.lines(axis), other.lines(axis));
        let across = axis.other();
        one.lines(across) == other.lines(across)
            && (first.last() + 1 == second.first() || second.last() + 1 == first.first())
    };

    if !fills_one(Axis::Row) && !fills_one(Axis::Column) {
        return None;
    }

    let (start, end) = if one.first() < other.first() {
        (one, other)
    } else {
        (other, one)
    };

    Some(Area::new(start.first(), end.last()))
}

impl Record for Areas {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let areas = input.list(Self::COUNT_MAX);
        input.checked(Self::new(areas), || Self(Vec::new()))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}
