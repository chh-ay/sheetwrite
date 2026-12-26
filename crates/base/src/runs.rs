//! One number for each line of a sheet, kept as runs of lines with the same number: the formats of
//! a column's cells, or the settings of rows.

use std::ops::Range;

/// A changed line costs its block, so blocks are short. A few in tests, to reach every border.
const BLOCK_RUNS_MAX: usize = if cfg!(test) { 4 } else { 256 };
/// Two neighbours with no more runs than this together become one block.
const SHORT_BLOCKS_RUNS: usize = BLOCK_RUNS_MAX.div_euclid(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    /// The line after its last one, counted from the start of its block.
    end: u32,
    number: u32,
}

/// Runs below each other.
#[derive(Clone, Debug, Default)]
struct Block {
    start: u32,
    runs: Vec<Run>,
}

/// A number for each line, 0 where nothing was set. Lines with the same number below each other
/// take eight bytes together.
///
/// A change costs the block of runs it lies in. Only inserting and removing lines also moves the
/// starts of the later blocks.
#[derive(Clone, Debug)]
pub struct Runs(Blocks);

/// In order and without a gap; neighbours differ, also across blocks, and the last run isn't 0.
#[derive(Clone, Debug)]
enum Blocks {
    /// Without runs it takes no memory of its own.
    One(Block),
    /// At least two, none of them without runs.
    Many(Vec<Block>),
}

impl Block {
    fn end(&self) -> u32 {
        self.start + self.runs.last().map_or(0, |run| run.end)
    }

    /// The place of the run with `line`, or the number of runs when it's after them all.
    fn place(&self, line: u32) -> usize {
        // Loading goes from top to bottom.
        if line >= self.end() {
            return self.runs.len();
        }

        let inside = line - self.start;
        self.runs.partition_point(|run| run.end <= inside)
    }

    /// Where the run at `place` starts, counted from the start of the block.
    fn run_start(&self, place: usize) -> u32 {
        place
            .checked_sub(1)
            .map_or(0, |before| self.runs[before].end)
    }

    /// Puts `pieces`, each a count of lines and their number, in place of `lines`. The block has
    /// the line before them, or it is where the next lines go.
    fn replace(&mut self, lines: &Range<u32>, pieces: impl IntoIterator<Item = (u32, u32)>) {
        let (first, last) = (self.place(lines.start), self.place(lines.end));
        // The run before can turn out to have the same number.
        let from = first.saturating_sub(1);
        let mut new = Vec::with_capacity(4);
        let mut end = self.run_start(from);
        let mut push = |count: u32, number: u32| {
            if count == 0 {
                return;
            }

            end += count;
            match new.last_mut() {
                Some(Run {
                    end: before,
                    number: same,
                }) if *same == number => *before = end,
                _ => new.push(Run { end, number }),
            }
        };

        let start = lines.start - self.start;
        if from < first {
            let before = self.runs[from];
            push(before.end - self.run_start(from), before.number);
        }
        // The lines before `start` that no other run has: part of a run, or a gap after them all.
        let number_there = self.runs.get(first).map_or(0, |run| run.number);
        push(start - self.run_start(first), number_there);
        for (count, number) in pieces {
            push(count, number);
        }

        let old_end = lines.end - self.start;
        let mut replaced_end = last;
        if let Some(run) = self.runs.get(last) {
            push(run.end - old_end, run.number);
            replaced_end += 1;
        }
        let by = distance(self.run_start(replaced_end).max(old_end), end);
        if by != 0 {
            for run in &mut self.runs[replaced_end..] {
                run.end = run.end.wrapping_add_signed(by);
            }
        }
        self.runs.splice(from..replaced_end, new);
    }

    /// Takes the runs from `place` on into a block of their own.
    fn split_off(&mut self, place: usize) -> Self {
        let start = self.run_start(place);
        let mut runs = self.runs.split_off(place);
        for run in &mut runs {
            run.end -= start;
        }
        self.runs.shrink_to_fit();
        Self {
            start: self.start + start,
            runs,
        }
    }

    /// Puts the runs of `below` behind its own.
    fn append(&mut self, below: &Self) {
        let by = below.start - self.start;
        let runs = below.runs.iter().map(|run| Run {
            end: run.end + by,
            number: run.number,
        });
        self.runs.extend(runs);
    }

    fn drop_last_blanks(&mut self) {
        while self.runs.last().is_some_and(|run| run.number == 0) {
            self.runs.pop();
        }
        if self.runs.is_empty() {
            self.runs = Vec::new();
        }
    }
}

const fn distance(from: u32, to: u32) -> i32 {
    to.cast_signed() - from.cast_signed()
}

/// Splits a block that has too many runs, in one pass, because it can have any number of them. The
/// last block of all is filled up instead of halved, because lines are mostly added below.
fn split(block: &Block, is_last: bool) -> Vec<Block> {
    let count = block.runs.len();
    let runs_each = if is_last || count > 2 * BLOCK_RUNS_MAX {
        BLOCK_RUNS_MAX
    } else {
        count.div_ceil(2)
    };

    let mut start = 0;
    let parts = block.runs.chunks(runs_each).map(|part| {
        let from = start;
        start = part.last().map_or(from, |run| run.end);
        let runs = part.iter().map(|run| Run {
            end: run.end - from,
            number: run.number,
        });
        Block {
            start: block.start + from,
            runs: runs.collect(),
        }
    });
    parts.collect()
}

impl Default for Runs {
    fn default() -> Self {
        Self::new()
    }
}

impl Runs {
    #[must_use]
    pub const fn new() -> Self {
        Self(Blocks::One(Block {
            start: 0,
            runs: Vec::new(),
        }))
    }

    fn blocks(&self) -> &[Block] {
        match &self.0 {
            Blocks::One(block) => std::slice::from_ref(block),
            Blocks::Many(blocks) => blocks,
        }
    }

    /// Whether every line has 0.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end() == 0
    }

    /// The line after the last one with a number.
    #[must_use]
    pub fn end(&self) -> u32 {
        self.blocks().last().map_or(0, Block::end)
    }

    #[must_use]
    pub fn get(&self, line: u32) -> u32 {
        let block = &self.blocks()[block_at(self.blocks(), line)];
        let run = block.runs.get(block.place(line));
        run.map_or(0, |found| found.number)
    }

    /// All lines around this one with the same number, and that number.
    #[must_use]
    pub fn run_at(&self, line: u32) -> (Range<u32>, u32) {
        let block = &self.blocks()[block_at(self.blocks(), line)];
        let place = block.place(line);
        let Some(run) = block.runs.get(place) else {
            return (self.end()..u32::MAX, 0);
        };

        let start = block.start + block.run_start(place);
        (start..block.start + run.end, run.number)
    }

    /// All of `lines` in order, those with 0 too.
    pub fn runs_in(&self, lines: Range<u32>) -> impl Iterator<Item = (Range<u32>, u32)> + '_ {
        let first_block = block_at(self.blocks(), lines.start);
        let first_run = self.blocks()[first_block].place(lines.start);
        let found =
            self.blocks()[first_block..]
                .iter()
                .enumerate()
                .flat_map(move |(place, block)| {
                    let skipped = if place == 0 { first_run } else { 0 };
                    let runs = block.runs[skipped..].iter();
                    runs.map(|run| (block.start + run.end, run.number))
                });

        let mut start = lines.start;
        found
            .chain(std::iter::once((u32::MAX, 0)))
            .map(move |(end, number)| {
                let run = start..end.min(lines.end);
                start = run.end;
                (run, number)
            })
            .take_while(|(run, _)| !run.is_empty())
    }

    /// The runs up to the last line with a number. A number comes as often as it has runs.
    pub fn runs(&self) -> impl Iterator<Item = (Range<u32>, u32)> + '_ {
        self.runs_in(0..self.end())
    }

    pub fn set(&mut self, lines: Range<u32>, number: u32) {
        let count = lines.end.saturating_sub(lines.start);
        let is_there_already = number == 0 && lines.start >= self.end();
        if count > 0 && !is_there_already {
            self.replace(lines, count, [(count, number)]);
        }
    }

    /// Moves the lines from `at` on down by `count`. The new ones have 0.
    pub fn insert(&mut self, at: u32, count: u32) {
        if at < self.end() {
            self.replace(at..at, count, [(count, 0)]);
        }
    }

    /// Takes the lines out, and those below move up.
    pub fn remove(&mut self, lines: Range<u32>) {
        if lines.start < lines.end.min(self.end()) {
            self.replace(lines, 0, []);
        }
    }

    /// Gives the numbers of `lines`, counted from the first of them, and leaves 0 there.
    #[must_use = "`set` with 0 clears lines"]
    pub fn take(&mut self, lines: Range<u32>) -> Self {
        let first = lines.start;
        let mut taken = Self::new();
        for (run, number) in self.runs_in(lines.clone()) {
            taken.set(run.start - first..run.end - first, number);
        }
        self.set(lines, 0);
        taken
    }

    /// Replaces `lines` by the first lines of `runs`.
    pub fn put(&mut self, lines: Range<u32>, runs: &Self) {
        let count = lines.end.saturating_sub(lines.start);
        if count > 0 {
            let pieces = runs.runs_in(0..count);
            self.replace(
                lines,
                count,
                pieces.map(|(run, number)| (run.end - run.start, number)),
            );
        }
    }

    /// Gives every run another number. Asks once for each run, not for lines after the last one.
    pub fn renumber(&mut self, mut number_for: impl FnMut(u32) -> u32) {
        let mut renumbered = Self::new();
        for (run, number) in self.runs() {
            renumbered.set(run, number_for(number));
        }
        *self = renumbered;
    }

    /// The memory taken from the system, and how much of it is in use.
    #[must_use]
    pub fn heap_bytes(&self) -> HeapBytes {
        let list = match &self.0 {
            Blocks::One(_) => HeapBytes::default(),
            Blocks::Many(blocks) => HeapBytes::of(blocks),
        };
        self.blocks().iter().fold(list, |sum, block| {
            let runs = HeapBytes::of(&block.runs);
            HeapBytes {
                taken: sum.taken + runs.taken,
                used: sum.used + runs.used,
            }
        })
    }

    /// Puts `count` lines, described by `pieces`, in place of `lines`.
    fn replace(
        &mut self,
        lines: Range<u32>,
        count: u32,
        pieces: impl IntoIterator<Item = (u32, u32)>,
    ) {
        match &mut self.0 {
            Blocks::One(block) => {
                block.replace(&lines, pieces);
                block.drop_last_blanks();
                if block.runs.len() > BLOCK_RUNS_MAX {
                    self.0 = Blocks::Many(split(block, true));
                }
            }
            Blocks::Many(blocks) => {
                replace_in_many(blocks, lines, count, pieces);
                if blocks.len() < 2 {
                    self.0 = Blocks::One(blocks.pop().unwrap_or_default());
                }
            }
        }
    }
}

/// The block with `line`, or the last one when it's after them all.
fn block_at(blocks: &[Block], line: u32) -> usize {
    let after = blocks.partition_point(|block| block.start <= line);
    after.saturating_sub(1)
}

fn replace_in_many(
    blocks: &mut Vec<Block>,
    lines: Range<u32>,
    count: u32,
    pieces: impl IntoIterator<Item = (u32, u32)>,
) {
    let first = block_at(blocks, lines.start);
    let last = block_at(blocks, lines.end);
    if last > first {
        // Everything from the first changed run to the last one comes into one block.
        let below = blocks.drain(first + 1..=last).next_back();
        if let Some(mut rest) = below {
            let kept = rest.place(lines.end);
            let block = &mut blocks[first];
            let place = block.place(lines.start);
            block.runs.truncate(place + 1);
            if kept > 0 && kept < rest.runs.len() {
                rest = rest.split_off(kept);
            }
            // What lies between is replaced now, so its numbers don't matter.
            if rest.end() > lines.end {
                block.append(&rest);
            }
        }
    }

    blocks[first].replace(&lines, pieces);
    let by = distance(lines.end - lines.start, count);
    if by != 0 {
        for block in &mut blocks[first + 1..] {
            block.start = block.start.wrapping_add_signed(by);
        }
    }

    tidy(blocks, first);
}

/// Restores what every list of blocks keeps, after a change in the block at `changed`.
fn tidy(blocks: &mut Vec<Block>, changed: usize) {
    let mut at = join_neighbours(blocks, changed);
    while let Some(block) = blocks.last_mut() {
        block.drop_last_blanks();
        if !block.runs.is_empty() {
            break;
        }
        blocks.pop();
    }
    if blocks.is_empty() {
        return;
    }

    at = at.min(blocks.len() - 1);
    if blocks[at].runs.len() > BLOCK_RUNS_MAX {
        let parts = split(&blocks[at], at + 1 == blocks.len());
        blocks.splice(at..=at, parts);
        return;
    }

    // Without this, removing lines here and there would leave a list of tiny blocks.
    for upper in [at, at.saturating_sub(1)] {
        let Some([above, below]) = blocks.get_mut(upper..upper + 2) else {
            continue;
        };
        if above.runs.len() + below.runs.len() <= SHORT_BLOCKS_RUNS {
            above.append(below);
            blocks.remove(upper + 1);
        }
    }
}

/// Joins the runs at both borders of a block if they have the same number, and takes out blocks
/// without runs. Returns where the block is now.
fn join_neighbours(blocks: &mut Vec<Block>, changed: usize) -> usize {
    let mut at = changed;
    if blocks[at].runs.is_empty() && blocks.len() > 1 {
        blocks.remove(at);
        at = at.min(blocks.len() - 1);
    }
    for upper in [at, at.saturating_sub(1)] {
        let Some([above, below]) = blocks.get_mut(upper..upper + 2) else {
            continue;
        };
        let (Some(last), Some(next)) = (above.runs.last(), below.runs.first()) else {
            continue;
        };
        if last.number != next.number {
            continue;
        }

        above.runs.pop();
        let start = above.end();
        let by = below.start - start;
        for run in &mut below.runs {
            run.end += by;
        }
        below.start = start;
        if above.runs.is_empty() {
            blocks.remove(upper);
            at = at.min(upper);
        }
    }

    at
}

/// Equal if every line has the same number, wherever the blocks start.
impl PartialEq for Runs {
    fn eq(&self, other: &Self) -> bool {
        self.runs().eq(other.runs())
    }
}

impl Eq for Runs {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeapBytes {
    pub taken: usize,
    pub used: usize,
}

impl HeapBytes {
    const fn of<T>(list: &Vec<T>) -> Self {
        Self {
            taken: list.capacity() * size_of::<T>(),
            used: list.len() * size_of::<T>(),
        }
    }
}

#[cfg(test)]
impl Runs {
    /// Whether the runs are kept as [`Blocks`] says.
    pub(crate) fn is_sound(&self) -> bool {
        let blocks = self.blocks();
        let runs = blocks.iter().flat_map(|block| &block.runs);
        let numbers: Vec<_> = runs.map(|run| run.number).collect();
        blocks[0].start == 0
            && blocks.windows(2).all(|pair| pair[0].end() == pair[1].start)
            && blocks.iter().all(|block| {
                let ends = block.runs.iter().map(|run| run.end);
                let starts = std::iter::once(0).chain(ends.clone());
                block.runs.len() <= BLOCK_RUNS_MAX && starts.zip(ends).all(|(from, to)| from < to)
            })
            && (matches!(self.0, Blocks::One(_))
                || blocks.len() > 1 && blocks.iter().all(|block| !block.runs.is_empty()))
            && numbers.windows(2).all(|pair| pair[0] != pair[1])
            && numbers.last() != Some(&0)
    }
}
