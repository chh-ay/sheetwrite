use std::ops::Range;

use super::program::{Program, State, StateId};

/// Marks a place that isn't set.
const NOWHERE: u32 = u32::MAX;
/// How many steps the attempt from one start at a time gets for each byte
/// before all starts run side by side.
const ATTEMPT_STEPS_PER_BYTE: usize = 8;
const ATTEMPT_STEPS_LEAST: usize = 256;

/// 16 MiB. Each way keeps its own marks, two for each group.
const MARKS_MAX: usize = 1 << 22;

/// The search used up its steps and found nothing out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TooManySteps;

/// What a search reports of a match. Less takes fewer steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Detail {
    /// That there is one. Its place isn't known.
    Existence,
    Place,
    Groups,
}

#[derive(Debug)]
pub(crate) struct Match<'s, 't> {
    text: &'t str,
    marks: &'s [u32],
}

impl<'t> Match<'_, 't> {
    /// Group 0 is the whole match. `None` for a group that took no part.
    pub(crate) fn place(&self, group: usize) -> Option<Range<usize>> {
        let &[start, end] = self.marks.as_chunks::<2>().0.get(group)?;
        (start != NOWHERE && end != NOWHERE).then_some(start as usize..end as usize)
    }

    pub(crate) fn group(&self, group: usize) -> Option<&'t str> {
        self.place(group).map(|place| &self.text[place])
    }
}

/// The matches of a program in one text, from left to right.
#[derive(Debug)]
pub(crate) struct Search<'p, 't> {
    program: &'p Program,
    text: &'t str,
    detail: Detail,
    steps_left: usize,
    /// Where the next match can start.
    from: usize,
    last_start: Option<usize>,
    last_end: Option<usize>,
    /// Off once an attempt from one start at a time took too many steps.
    is_attempted: bool,
    threads: Threads,
    found: Vec<u32>,
}

impl<'p, 't> Search<'p, 't> {
    pub(crate) fn new(
        program: &'p Program,
        text: &'t str,
        detail: Detail,
        steps_max: usize,
    ) -> Self {
        let mark_count = match detail {
            Detail::Existence => 0,
            Detail::Place => 2,
            Detail::Groups => 2 * (program.group_count() + 1),
        };

        Self {
            program,
            text,
            detail,
            steps_left: steps_max,
            from: 0,
            last_start: program.last_start(text),
            last_end: None,
            is_attempted: true,
            threads: Threads::new(mark_count),
            found: vec![NOWHERE; mark_count],
        }
    }

    pub(crate) const fn steps_left(&self) -> usize {
        self.steps_left
    }

    /// Whether the text holds a match at all.
    pub(crate) fn has_match(&mut self) -> Result<bool, TooManySteps> {
        self.find(self.from)
    }

    /// The next match, for [`Detail::Place`] or [`Detail::Groups`]. An empty
    /// one right after the last match doesn't count.
    pub(crate) fn next_match(&mut self) -> Result<Option<Match<'_, 't>>, TooManySteps> {
        let mut is_found = self.find(self.from)?;
        if is_found && self.last_end == Some(self.found_end()) && self.is_found_empty() {
            let character = self.text[self.from..].chars().next();
            // One past the end of the text no match can start.
            self.from += character.map_or(1, char::len_utf8);
            is_found = self.find(self.from)?;
        }

        if !is_found {
            return Ok(None);
        }

        self.from = self.found_end();
        self.last_end = Some(self.from);
        Ok(Some(Match {
            text: self.text,
            marks: &self.found,
        }))
    }

    /// Only for a search that reports places, as [`Self::is_found_empty`].
    fn found_end(&self) -> usize {
        self.found[1] as usize
    }

    fn is_found_empty(&self) -> bool {
        self.found[0] == self.found[1]
    }

    fn find(&mut self, from: usize) -> Result<bool, TooManySteps> {
        let Some(last_start) = self.last_start.filter(|&last| from <= last) else {
            return Ok(false);
        };

        let mut start = from;
        if self.is_attempted {
            let allowance = ATTEMPT_STEPS_LEAST + ATTEMPT_STEPS_PER_BYTE * (self.text.len() - from);
            let held_back = self.steps_left.saturating_sub(allowance);
            self.steps_left -= held_back;
            let attempt = self.attempt_each(from, last_start);
            self.steps_left += held_back;

            match attempt {
                Attempt::Found => return Ok(true),
                Attempt::NotFound => return Ok(false),
                Attempt::OutOfSteps { .. } if held_back == 0 => return Err(TooManySteps),
                Attempt::OutOfSteps { reached } => start = reached,
            }

            self.is_attempted = false;
        }

        self.run(start..=last_start)
    }

    /// Tries one start after the other. The first that leads to a match is
    /// the leftmost one, and most fail at once; `a{30000}` in a long row of
    /// `a` would otherwise follow as many starts as there are letters.
    fn attempt_each(&mut self, from: usize, last_start: usize) -> Attempt {
        let starts = self.text[from..]
            .char_indices()
            .map(|(offset, _)| from + offset)
            .chain([self.text.len()])
            .take_while(|&start| start <= last_start);

        for start in starts {
            match self.run(start..=start) {
                Ok(false) => {}
                Ok(true) => return Attempt::Found,
                Err(TooManySteps) => return Attempt::OutOfSteps { reached: start },
            }
        }

        Attempt::NotFound
    }

    /// Follows all ways from all `starts` side by side, one character of the
    /// text at a time. A way that began earlier is preferred.
    fn run(&mut self, starts: std::ops::RangeInclusive<usize>) -> Result<bool, TooManySteps> {
        let Self {
            program,
            text,
            detail,
            steps_left,
            threads,
            found,
            ..
        } = self;
        let mut walk = Walk {
            program,
            text,
            steps_left,
        };
        let (mut at, last_start) = starts.into_inner();
        let mut is_found = false;

        walk.spend(threads.begin(program.states.len()))?;
        loop {
            let character = text[at..].chars().next();
            if !is_found && at <= last_start && program.can_start(character) {
                threads.forget_marks();
                walk.follow(threads, program.start, at)?;
            }

            threads.turn();
            if threads.is_empty() && (is_found || at >= last_start) {
                return Ok(is_found);
            }

            let after = at + character.map_or(0, char::len_utf8);
            is_found |= walk.step(threads, character, after, found)?;
            if character.is_none() || is_found && *detail == Detail::Existence {
                return Ok(is_found);
            }

            at = after;
        }
    }
}

enum Attempt {
    Found,
    NotFound,
    /// No match starts before `reached`.
    OutOfSteps {
        reached: usize,
    },
}

/// What a run reads, and the steps it may still take.
struct Walk<'r> {
    program: &'r Program,
    text: &'r str,
    steps_left: &'r mut usize,
}

impl Walk<'_> {
    fn spend(&mut self, steps: usize) -> Result<(), TooManySteps> {
        *self.steps_left = self.steps_left.checked_sub(steps).ok_or_else(|| {
            *self.steps_left = 0;
            TooManySteps
        })?;
        Ok(())
    }

    /// Moves every thread past `character`, in order. `true` when one had
    /// reached the end of the pattern: the threads after it don't count.
    fn step(
        &mut self,
        threads: &mut Threads,
        character: Option<char>,
        after: usize,
        found: &mut [u32],
    ) -> Result<bool, TooManySteps> {
        for index in 0..threads.current.states.len() {
            let next = match self.program.states[threads.current.states[index] as usize] {
                State::Match => {
                    found.copy_from_slice(threads.current.marks_of(index, threads.mark_count));
                    return Ok(true);
                }
                State::Character(wanted, next) if character == Some(wanted) => next,
                State::Class(class, next)
                    if character.is_some_and(|read| self.program.is_in_class(class, read)) =>
                {
                    next
                }
                State::Character(..)
                | State::Class(..)
                | State::Look(..)
                | State::Mark(..)
                | State::Fork(..)
                | State::Choice(..) => continue,
            };

            threads.recall_marks(index);
            self.follow(threads, next, after)?;
        }

        Ok(false)
    }

    /// Adds a thread for each state that takes a character and is reached
    /// from `state` without taking one, the preferred way first.
    fn follow(
        &mut self,
        threads: &mut Threads,
        state: StateId,
        at: usize,
    ) -> Result<(), TooManySteps> {
        threads.waiting.push(Waiting::State(state));
        while let Some(waiting) = threads.waiting.pop() {
            match waiting {
                Waiting::State(start) => self.follow_preferred(threads, start, at)?,
                Waiting::Mark { mark, place } => threads.marks[mark] = place,
            }
        }

        Ok(())
    }

    /// Goes one way, and leaves the others waiting.
    fn follow_preferred(
        &mut self,
        threads: &mut Threads,
        start: StateId,
        at: usize,
    ) -> Result<(), TooManySteps> {
        let mut state = start;
        loop {
            self.spend(1)?;
            if !threads.is_new(state) {
                return Ok(());
            }

            state = match self.program.states[state as usize] {
                State::Character(..) | State::Class(..) | State::Match => {
                    threads.add(state)?;
                    // Copying four marks takes about as long as a state.
                    return self.spend(threads.mark_count.div_euclid(4));
                }
                State::Look(look, next) if look.holds(self.text.as_bytes(), at) => next,
                State::Look(..) => return Ok(()),
                State::Fork(preferred, other) => {
                    threads.waiting.push(Waiting::State(other));
                    preferred
                }
                State::Choice(list) => {
                    // Comparing sixteen takes about as long as a state.
                    self.spend(self.program.alternative_count(list).div_ceil(16))?;
                    let next = self.text[at..].chars().next();
                    let open = self.program.open_alternatives(list, next);
                    threads.waiting.extend(open.map(Waiting::State));
                    return Ok(());
                }
                State::Mark(mark, next) => {
                    threads.mark(mark as usize, at);
                    next
                }
            };
        }
    }
}

/// What is left to do for one starting state.
#[derive(Debug)]
enum Waiting {
    State(StateId),
    /// Puts back a mark that only the way just followed had set.
    Mark {
        mark: usize,
        place: u32,
    },
}

/// The threads at one place in the text, in order of preference.
#[derive(Debug, Default)]
struct ThreadList {
    states: Vec<StateId>,
    /// The marks of all threads, one after the other.
    marks: Vec<u32>,
}

impl ThreadList {
    fn marks_of(&self, index: usize, mark_count: usize) -> &[u32] {
        &self.marks[index * mark_count..(index + 1) * mark_count]
    }

    fn clear(&mut self) {
        self.states.clear();
        self.marks.clear();
    }
}

#[derive(Debug)]
struct Threads {
    mark_count: usize,
    current: ThreadList,
    next: ThreadList,
    /// The round in which each state was reached last: only the first and
    /// preferred way to it counts.
    reached: Vec<u32>,
    round: u32,
    /// The marks of the way being followed.
    marks: Vec<u32>,
    waiting: Vec<Waiting>,
}

impl Threads {
    fn new(mark_count: usize) -> Self {
        Self {
            mark_count,
            current: ThreadList::default(),
            next: ThreadList::default(),
            reached: Vec::new(),
            round: 0,
            marks: vec![NOWHERE; mark_count],
            waiting: Vec::new(),
        }
    }

    /// Forgets the run before. Gives the steps that takes.
    fn begin(&mut self, state_count: usize) -> usize {
        let new_states = state_count - self.reached.len();
        self.reached.resize(state_count, 0);
        self.waiting.clear();
        self.next.clear();
        self.round += 1;
        new_states.div_ceil(64)
    }

    /// Goes on to the threads that were added.
    fn turn(&mut self) {
        std::mem::swap(&mut self.current, &mut self.next);
        self.next.clear();
        self.round += 1;
    }

    const fn is_empty(&self) -> bool {
        self.current.states.is_empty()
    }

    fn forget_marks(&mut self) {
        self.marks.fill(NOWHERE);
    }

    fn recall_marks(&mut self, index: usize) {
        self.marks
            .copy_from_slice(self.current.marks_of(index, self.mark_count));
    }

    fn is_new(&mut self, state: StateId) -> bool {
        let reached = &mut self.reached[state as usize];
        let is_new = *reached != self.round;
        *reached = self.round;
        is_new
    }

    fn add(&mut self, state: StateId) -> Result<(), TooManySteps> {
        if self.next.marks.len() + self.mark_count > MARKS_MAX {
            return Err(TooManySteps);
        }

        self.next.states.push(state);
        self.next.marks.extend_from_slice(&self.marks);
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "a cell holds 32,767 characters, far below u32::MAX bytes"
    )]
    fn mark(&mut self, mark: usize, at: usize) {
        // A search that reports less than the groups keeps no marks for them.
        if let Some(place) = self.marks.get_mut(mark) {
            let earlier = std::mem::replace(place, at as u32);
            self.waiting.push(Waiting::Mark {
                mark,
                place: earlier,
            });
        }
    }
}
