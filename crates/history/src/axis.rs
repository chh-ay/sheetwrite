//! Rows or columns of one sheet: where each line of the later version was in the earlier one, so
//! that an inserted row does not make every row below it a changed row.

pub(crate) const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AxisOp {
    Insert {
        at: u32,
        count: u32,
    },
    Remove {
        at: u32,
        count: u32,
    },
    /// Remove `count` lines at `from`, then insert them at `to`, where `to` is
    /// an index after the removal.
    Move {
        from: u32,
        count: u32,
        to: u32,
    },
}

/// Consecutive later lines `start..start + len` that were `origin..origin + len`,
/// or that are new when `origin` is `NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub start: u32,
    pub len: u32,
    pub origin: u32,
}

/// The segments are in order of `start` and cover `0..len` without gaps. `renumber` joins
/// neighbours that continue each other, so the list stays short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Axis {
    segments: Vec<Segment>,
    len: u32,
}

impl Axis {
    pub(crate) fn identity(line_count: u32) -> Self {
        Self::with_origin(line_count, 0)
    }

    /// `line_count` new lines, as in a sheet added after the earlier version.
    pub(crate) fn inserted(line_count: u32) -> Self {
        Self::with_origin(line_count, NONE)
    }

    fn with_origin(line_count: u32, origin: u32) -> Self {
        let segments = if line_count == 0 {
            Vec::new()
        } else {
            vec![Segment {
                start: 0,
                len: line_count,
                origin,
            }]
        };

        Self {
            segments,
            len: line_count,
        }
    }

    pub(crate) fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Apply `op` and return whether it applied; an operation outside the
    /// axis is ignored, as the store rejects it.
    pub(crate) fn apply(&mut self, op: AxisOp) -> bool {
        match op {
            AxisOp::Insert { at, count } => {
                if count == 0 || at > self.len || self.len.checked_add(count).is_none() {
                    return false;
                }

                let index = self.split(at);
                self.segments.insert(
                    index,
                    Segment {
                        start: at,
                        len: count,
                        origin: NONE,
                    },
                );
                self.len += count;
            }
            AxisOp::Remove { at, count } => {
                if count == 0 || at.checked_add(count).is_none_or(|end| end > self.len) {
                    return false;
                }

                self.take(at, count);
            }
            AxisOp::Move { from, count, to } => {
                if count == 0
                    || from.checked_add(count).is_none_or(|end| end > self.len)
                    || to > self.len - count
                {
                    return false;
                }

                let moved = self.take(from, count);
                self.renumber();

                let index = self.split(to);
                self.segments.splice(index..index, moved);
                self.len += count;
            }
        }

        self.renumber();
        true
    }

    /// Index of the segment that starts at `at`, splitting one segment if needed.
    /// When `at` is the axis length, this is the end of the list.
    fn split(&mut self, at: u32) -> usize {
        let index = self
            .segments
            .partition_point(|segment| segment.start + segment.len <= at);
        let Some(segment) = self.segments.get(index).copied() else {
            return self.segments.len();
        };

        if segment.start == at {
            return index;
        }

        let head = at - segment.start;
        self.segments[index].len = head;
        self.segments.insert(
            index + 1,
            Segment {
                start: at,
                len: segment.len - head,
                origin: if segment.origin == NONE {
                    NONE
                } else {
                    segment.origin + head
                },
            },
        );

        index + 1
    }

    /// Remove lines `at..at + count` and return their segments. The `start` of
    /// the remaining and returned segments is stale until the caller calls
    /// `renumber`.
    fn take(&mut self, at: u32, count: u32) -> Vec<Segment> {
        let first = self.split(at);
        let last = self.split(at + count);
        self.len -= count;

        self.segments.drain(first..last).collect()
    }

    fn renumber(&mut self) {
        let mut joined: Vec<Segment> = Vec::with_capacity(self.segments.len());
        let mut start = 0;

        for segment in self.segments.drain(..) {
            if segment.len == 0 {
                continue;
            }

            if let Some(last) = joined.last_mut().filter(|last| continues(last, &segment)) {
                last.len += segment.len;
                start += segment.len;
                continue;
            }

            joined.push(Segment { start, ..segment });
            start += segment.len;
        }

        self.segments = joined;
    }
}

const fn continues(last: &Segment, next: &Segment) -> bool {
    if last.origin == NONE {
        next.origin == NONE
    } else {
        next.origin == last.origin + last.len
    }
}

/// The ranges that lines `first..=last` cover after `op`, appended to `out`; for a move, the
/// range of the moved lines first. `op` is one that [`Axis::apply`] applied, so its `count` is at
/// least 1.
pub(crate) fn transform(op: AxisOp, first: u32, last: u32, out: &mut Vec<(u32, u32)>) {
    match op {
        AxisOp::Insert { at, count } => {
            if last < at {
                out.push((first, last));
            } else if first >= at {
                // A writer's rectangle can reach past the sheet; lines past the
                // u32 range do not exist, so the range stops at the last one.
                out.push((first.saturating_add(count), last.saturating_add(count)));
            } else {
                out.push((first, at - 1));
                out.push((at + count, last.saturating_add(count)));
            }
        }
        AxisOp::Remove { at, count } => {
            let end = at + count;
            if last < at {
                out.push((first, last));
            } else if first >= end {
                out.push((first - count, last - count));
            } else {
                let start = first.min(at);
                let stop = if last >= end {
                    last - count
                } else {
                    at.wrapping_sub(1)
                };
                if first < at || last >= end {
                    out.push((start, stop));
                }
            }
        }
        AxisOp::Move { from, count, to } => {
            let end = from + count;
            let inside = (first.max(from), last.min(end - 1));
            if inside.0 <= inside.1 {
                out.push((inside.0 - from + to, inside.1 - from + to));
            }

            let mut outside = Vec::with_capacity(2);
            if first < from {
                outside.push((first, last.min(from - 1)));
            }
            if last >= end {
                outside.push((first.max(end), last));
            }

            for (start, stop) in outside {
                let mut removed = Vec::with_capacity(1);
                transform(
                    AxisOp::Remove { at: from, count },
                    start,
                    stop,
                    &mut removed,
                );
                for (start, stop) in removed {
                    transform(AxisOp::Insert { at: to, count }, start, stop, out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_line_ranges_like_the_axis() {
        let insert = |at| AxisOp::Insert { at, count: 2 };
        let remove = AxisOp::Remove { at: 2, count: 3 };
        let move_down = AxisOp::Move {
            from: 0,
            count: 2,
            to: 3,
        };
        for (op, (first, last), expected) in [
            (insert(3), (1, 4), &[(1, 2), (5, 6)][..]),
            (insert(3), (1, u32::MAX), &[(1, 2), (5, u32::MAX)]),
            (insert(0), (u32::MAX - 1, u32::MAX), &[(u32::MAX, u32::MAX)]),
            (remove, (1, 6), &[(1, 3)]),
            (remove, (2, 4), &[]),
            (move_down, (1, 2), &[(4, 4), (0, 0)]),
        ] {
            let mut out = Vec::new();
            transform(op, first, last, &mut out);
            assert_eq!(out, expected, "{first} to {last}");
        }
    }
}
