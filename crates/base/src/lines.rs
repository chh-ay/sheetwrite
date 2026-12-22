#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Axis {
    Row,
    Column,
}

impl Axis {
    /// How many rows or columns Excel's sheet has.
    #[inline]
    #[must_use]
    pub const fn length(self) -> u32 {
        match self {
            Self::Row => 1_048_576,
            Self::Column => 16_384,
        }
    }

    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Row => Self::Column,
            Self::Column => Self::Row,
        }
    }
}

/// One or more neighbouring rows, or neighbouring columns, of Excel's sheet.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Lines {
    pub(crate) axis: Axis,
    pub(crate) first: u32,
    pub(crate) last: u32,
}

impl Lines {
    /// `None` for no lines, and past Excel's last row or column.
    #[inline]
    #[must_use]
    pub const fn new(axis: Axis, first: u32, count: u32) -> Option<Self> {
        if count == 0 || first >= axis.length() || count > axis.length() - first {
            return None;
        }
        Some(Self {
            axis,
            first,
            last: first + (count - 1),
        })
    }

    /// `last` belongs to them. `None` when it comes before `first` or lies past
    /// Excel's last row or column.
    #[inline]
    #[must_use]
    pub const fn between(axis: Axis, first: u32, last: u32) -> Option<Self> {
        if first <= last && last < axis.length() {
            Some(Self { axis, first, last })
        } else {
            None
        }
    }

    #[inline]
    #[must_use]
    pub const fn axis(self) -> Axis {
        self.axis
    }

    #[inline]
    #[must_use]
    pub const fn first(self) -> u32 {
        self.first
    }

    #[inline]
    #[must_use]
    pub const fn last(self) -> u32 {
        self.last
    }

    #[inline]
    #[must_use]
    pub const fn count(self) -> u32 {
        self.last - self.first + 1
    }

    /// Whether they are all rows or all columns there are, as in `A:A`.
    #[inline]
    #[must_use]
    pub const fn is_whole_sheet(self) -> bool {
        self.first == 0 && self.last == self.axis.length() - 1
    }

    /// Whether they are more than one and end with the sheet, as in
    /// `A5:A1048576`.
    pub(crate) const fn reach_the_end(self) -> bool {
        self.first < self.last && self.last == self.axis.length() - 1
    }

    /// `other` has the same axis.
    #[must_use]
    pub const fn covers(self, other: Self) -> bool {
        self.first <= other.first && other.last <= self.last
    }

    #[inline]
    #[must_use]
    pub const fn contains(self, line: u32) -> bool {
        self.first <= line && line <= self.last
    }

    /// What is left without the end that `held` contains. It contains one of
    /// the two.
    pub(crate) const fn without_end(self, held: Self) -> Self {
        if held.contains(self.first) {
            Self {
                first: held.last + 1,
                ..self
            }
        } else {
            Self {
                last: held.first - 1,
                ..self
            }
        }
    }

    /// Whether they share a line. `other` has the same axis.
    #[must_use]
    pub const fn meets(self, other: Self) -> bool {
        self.first <= other.last && other.first <= self.last
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        self.meets(other).then(|| Self {
            axis: self.axis,
            first: self.first.max(other.first),
            last: self.last.min(other.last),
        })
    }

    pub(crate) fn before(self, line: u32) -> Option<Self> {
        (self.first < line).then(|| Self {
            last: self.last.min(line - 1),
            ..self
        })
    }

    pub(crate) fn from(self, line: u32) -> Option<Self> {
        (line <= self.last).then(|| Self {
            first: self.first.max(line),
            ..self
        })
    }
}
