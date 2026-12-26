use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineShift;
use sheetwrite_document::edit::KeptLines;

use crate::log_mismatch::LogMismatch;
use crate::moved_lines::{still_in_order, Block};
use crate::writers::Writer;

/// Rows or columns that somebody added, removed or moved. One entry has one author.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub axis: Axis,
    pub kind: LineChangeKind,
    pub count: u32,
    /// `None` when the log no longer says who it was.
    pub author: Option<Writer>,
}

/// `first` counts in the later version, `earlier_first` in the earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineChangeKind {
    Added { first: u32 },
    Removed { earlier_first: u32 },
    Moved { first: u32, earlier_first: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Earlier { first: u32, mover: Option<Writer> },
    New { author: Option<Writer> },
}

/// Neighbouring lines with one origin.
#[derive(Clone, Copy, Debug)]
struct Run {
    first: u32,
    count: u32,
    origin: Origin,
}

/// Lines of the earlier version that the later one lacks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RemovedLines {
    first: u32,
    count: u32,
    pub(crate) author: Option<Writer>,
}

/// Where one line of the later version comes from.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LineOrigin {
    /// Its position in the earlier version.
    Earlier(u32),
    New,
}

/// Where each row, or each column, came from, while the log is replayed. The runs are in
/// order, without gaps, and `renumber` joins those that continue each other.
#[derive(Debug)]
pub(crate) struct LineReplay {
    axis: Axis,
    runs: Vec<Run>,
    count: u32,
    removed: Vec<RemovedLines>,
}

impl LineReplay {
    /// `count` lines. The first `kept` of them are the first ones of the `earlier_count` that
    /// the earlier version had, and the others are gone.
    pub(crate) fn new(axis: Axis, count: u32, earlier_count: u32, kept: u32) -> Self {
        let unmoved = Origin::Earlier {
            first: 0,
            mover: None,
        };
        let added = Origin::New { author: None };
        let runs = [(0, kept, unmoved), (kept, count - kept, added)];
        let lost = RemovedLines {
            first: kept,
            count: earlier_count - kept,
            author: None,
        };

        Self {
            axis,
            runs: runs
                .into_iter()
                .filter(|run| run.1 > 0)
                .map(|(first, count, origin)| Run {
                    first,
                    count,
                    origin,
                })
                .collect(),
            count,
            removed: Vec::from_iter((lost.count > 0).then_some(lost)),
        }
    }

    pub(crate) fn apply(&mut self, shift: LineShift, author: Writer) -> Result<(), LogMismatch> {
        let outside = LogMismatch::OutsideSheet(shift);
        match shift {
            LineShift::Insert(lines) => {
                let count = self.count.saturating_add(lines.count());
                if lines.first() > self.count || count > self.axis.length() {
                    return Err(outside);
                }

                let added = Run {
                    first: lines.first(),
                    count: lines.count(),
                    origin: Origin::New {
                        author: Some(author),
                    },
                };
                self.put(lines.first(), vec![added]);
            }
            LineShift::Remove(lines) => {
                if lines.last() >= self.count {
                    return Err(outside);
                }

                let gone = self.take(lines).into_iter();
                self.removed
                    .extend(gone.filter_map(|run| run.removed_by(author)));
            }
            LineShift::Move(moved) => {
                let (from, landing) = (moved.from(), moved.landing());
                if from.last() >= self.count || landing.last() >= self.count {
                    return Err(outside);
                }

                let mut taken = self.take(from);
                for run in &mut taken {
                    run.set_mover(author);
                }
                self.put(landing.first(), taken);
            }
        }

        Ok(())
    }

    /// Index of the run that starts at `line`, after splitting one if needed. The end
    /// of the list when `line` is behind the last one.
    fn split(&mut self, line: u32) -> usize {
        let index = self
            .runs
            .partition_point(|run| run.first + run.count <= line);
        let Some(run) = self.runs.get_mut(index) else {
            return self.runs.len();
        };

        if run.first == line {
            return index;
        }

        let above = line - run.first;
        let origin = match run.origin {
            Origin::Earlier { first, mover } => Origin::Earlier {
                first: first + above,
                mover,
            },
            Origin::New { author } => Origin::New { author },
        };
        let below = Run {
            first: line,
            count: run.count - above,
            origin,
        };
        run.count = above;
        self.runs.insert(index + 1, below);

        index + 1
    }

    fn take(&mut self, lines: Lines) -> Vec<Run> {
        let start = self.split(lines.first());
        let end = self.split(lines.last() + 1);
        self.count -= lines.count();

        let taken = self.runs.drain(start..end).collect();
        self.renumber();
        taken
    }

    fn put(&mut self, line: u32, runs: Vec<Run>) {
        self.count += runs.iter().map(|run| run.count).sum::<u32>();
        let index = self.split(line);
        self.runs.splice(index..index, runs);
        self.renumber();
    }

    fn renumber(&mut self) {
        let mut joined: Vec<Run> = Vec::with_capacity(self.runs.len());
        let mut first = 0;

        for run in self.runs.drain(..) {
            match joined.last_mut().filter(|last| last.is_continued_by(&run)) {
                Some(last) => last.count += run.count,
                None => joined.push(Run { first, ..run }),
            }
            first += run.count;
        }

        self.runs = joined;
    }

    pub(crate) fn finish(mut self) -> LineOrigins {
        self.removed.sort_unstable_by_key(|lines| lines.first);
        let mut removed: Vec<RemovedLines> = Vec::with_capacity(self.removed.len());
        for lines in self.removed {
            match removed.last_mut() {
                Some(last)
                    if last.first + last.count == lines.first && last.author == lines.author =>
                {
                    last.count += lines.count;
                }
                Some(_) | None => removed.push(lines),
            }
        }

        LineOrigins {
            axis: self.axis,
            runs: self.runs,
            removed,
        }
    }
}

impl Run {
    /// `None` for new lines, which the earlier version never had.
    const fn removed_by(self, author: Writer) -> Option<RemovedLines> {
        match self.origin {
            Origin::Earlier { first, .. } => Some(RemovedLines {
                first,
                count: self.count,
                author: Some(author),
            }),
            Origin::New { .. } => None,
        }
    }

    /// New lines keep who added them.
    const fn set_mover(&mut self, author: Writer) {
        if let Origin::Earlier { mover, .. } = &mut self.origin {
            *mover = Some(author);
        }
    }

    fn is_continued_by(&self, next: &Self) -> bool {
        match (self.origin, next.origin) {
            (
                Origin::Earlier { first, mover },
                Origin::Earlier {
                    first: next_first,
                    mover: next_mover,
                },
            ) => first + self.count == next_first && mover == next_mover,
            (
                Origin::New { author },
                Origin::New {
                    author: next_author,
                },
            ) => author == next_author,
            (Origin::Earlier { .. }, Origin::New { .. })
            | (Origin::New { .. }, Origin::Earlier { .. }) => false,
        }
    }
}

/// Where the rows, or the columns, of the later version were in the earlier one, so that
/// an inserted row does not make every row below it a changed row.
#[derive(Debug)]
pub(crate) struct LineOrigins {
    axis: Axis,
    runs: Vec<Run>,
    removed: Vec<RemovedLines>,
}

impl LineOrigins {
    pub(crate) fn kept_lines(&self) -> Vec<KeptLines> {
        let mut kept: Vec<KeptLines> = Vec::with_capacity(self.runs.len());
        for run in &self.runs {
            let earlier_first = match run.origin {
                Origin::Earlier { first, .. } => Some(first),
                Origin::New { .. } => None,
            };
            let continued = kept.last_mut().filter(|last| {
                earlier_first == last.earlier_first.map(|earlier| earlier + last.count)
            });
            match continued {
                Some(last) => last.count += run.count,
                None => kept.push(KeptLines {
                    first: run.first,
                    count: run.count,
                    earlier_first,
                }),
            }
        }

        kept
    }

    pub(crate) fn changes(&self) -> Vec<LineChange> {
        let earlier = self.runs.iter().filter_map(|run| match run.origin {
            Origin::Earlier { first, mover } => Some(Block {
                first,
                count: run.count,
                is_fixed: mover.is_none(),
            }),
            Origin::New { .. } => None,
        });
        let blocks: Vec<Block> = earlier.collect();
        let mut are_moved = still_in_order(&blocks)
            .into_iter()
            .map(|is_in_order| !is_in_order);

        let change = |kind, count, author| LineChange {
            axis: self.axis,
            kind,
            count,
            author,
        };
        let mut changes = Vec::new();
        for Run {
            first,
            count,
            origin,
        } in self.runs.iter().copied()
        {
            let found = match origin {
                Origin::New { author } => {
                    Some(change(LineChangeKind::Added { first }, count, author))
                }
                Origin::Earlier {
                    first: earlier_first,
                    mover,
                } => {
                    let kind = LineChangeKind::Moved {
                        first,
                        earlier_first,
                    };
                    are_moved
                        .next()
                        .and_then(|is_moved| is_moved.then(|| change(kind, count, mover)))
                }
            };
            changes.extend(found);
        }

        let removed = self.removed.iter().map(|lines| {
            let kind = LineChangeKind::Removed {
                earlier_first: lines.first,
            };
            change(kind, lines.count, lines.author)
        });
        changes.extend(removed);
        changes
    }

    /// `None` behind the last line.
    pub(crate) fn origin_of(&self, line: u32) -> Option<LineOrigin> {
        let index = self
            .runs
            .partition_point(|run| run.first + run.count <= line);
        let run = self.runs.get(index)?;

        Some(match run.origin {
            Origin::Earlier { first, .. } => LineOrigin::Earlier(first + (line - run.first)),
            Origin::New { .. } => LineOrigin::New,
        })
    }

    /// The removed lines that `line` of the earlier version belongs to; `None` when it is
    /// still there.
    pub(crate) fn removal_of(&self, line: u32) -> Option<RemovedLines> {
        let index = self
            .removed
            .partition_point(|lines| lines.first + lines.count <= line);
        let lines = self.removed.get(index)?;

        (lines.first <= line).then_some(*lines)
    }
}
