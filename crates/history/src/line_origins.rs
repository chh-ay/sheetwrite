use sheetwrite_base::LineShift;

/// Neighbouring rows or columns of the later version that were neighbours in the
/// earlier one too, or that are all new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeptLines {
    pub first: u32,
    pub count: u32,
    /// Where the first one was. `None` for new lines.
    pub earlier_first: Option<u32>,
}

/// Where each row, or each column, of the later version was in the earlier one, so
/// that an inserted row does not make every row below it a changed row.
///
/// The runs are in order, without gaps. `renumber` joins neighbours that continue
/// each other, so the list stays short.
#[derive(Debug)]
pub(crate) struct LineOrigins {
    runs: Vec<KeptLines>,
    count: u32,
}

impl LineOrigins {
    pub(crate) fn unchanged(count: u32) -> Self {
        Self::one_run(count, Some(0))
    }

    pub(crate) fn all_new(count: u32) -> Self {
        Self::one_run(count, None)
    }

    fn one_run(count: u32, earlier_first: Option<u32>) -> Self {
        let run = KeptLines {
            first: 0,
            count,
            earlier_first,
        };

        Self {
            runs: if count == 0 { Vec::new() } else { vec![run] },
            count,
        }
    }

    pub(crate) fn runs(&self) -> &[KeptLines] {
        &self.runs
    }

    /// `false`, without a change, for a shift that does not fit the sheet.
    pub(crate) fn apply(&mut self, shift: LineShift) -> bool {
        match shift {
            LineShift::Insert(lines) => {
                let count = self.count.saturating_add(lines.count());
                if lines.first() > self.count || count > lines.axis().length() {
                    return false;
                }

                let index = self.split(lines.first());
                self.runs.insert(
                    index,
                    KeptLines {
                        first: lines.first(),
                        count: lines.count(),
                        earlier_first: None,
                    },
                );
                self.count = count;
            }
            LineShift::Remove(lines) => {
                if lines.last() >= self.count {
                    return false;
                }

                self.take(lines.first(), lines.count());
            }
            LineShift::Move(moved) => {
                let (from, landing) = (moved.from(), moved.landing());
                if from.last() >= self.count || landing.last() >= self.count {
                    return false;
                }

                let taken = self.take(from.first(), from.count());
                self.renumber();

                let index = self.split(landing.first());
                self.runs.splice(index..index, taken);
                self.count += from.count();
            }
        }

        self.renumber();
        true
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
        let below = KeptLines {
            first: line,
            count: run.count - above,
            earlier_first: run.earlier_first.map(|earlier| earlier + above),
        };
        run.count = above;
        self.runs.insert(index + 1, below);

        index + 1
    }

    /// Takes lines out. `first` of all runs is wrong until the next `renumber`.
    fn take(&mut self, first: u32, count: u32) -> Vec<KeptLines> {
        let start = self.split(first);
        let end = self.split(first + count);
        self.count -= count;

        self.runs.drain(start..end).collect()
    }

    fn renumber(&mut self) {
        let mut joined: Vec<KeptLines> = Vec::with_capacity(self.runs.len());
        let mut first = 0;

        for run in self.runs.drain(..) {
            match joined.last_mut().filter(|last| continues(last, &run)) {
                Some(last) => last.count += run.count,
                None => joined.push(KeptLines { first, ..run }),
            }
            first += run.count;
        }

        self.runs = joined;
    }
}

fn continues(last: &KeptLines, next: &KeptLines) -> bool {
    next.earlier_first == last.earlier_first.map(|earlier| earlier + last.count)
}
