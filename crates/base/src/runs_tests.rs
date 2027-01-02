//! The runs against a list with a number for every line, which is slow and obviously right.

use std::ops::Range;

use crate::number_conversion::{u32_from_usize, usize_from_u32};
use crate::Runs;

const LINES: u32 = 60;
/// More lines than any step makes.
const ALL: Range<u32> = 0..4 * LINES;

/// Repeatable random numbers.
struct Dice(u32);

impl Dice {
    fn throw(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % sides
    }

    fn lines(&mut self) -> Range<u32> {
        let (one, other) = (self.throw(LINES), self.throw(LINES));
        // Mostly short ones, or a few long ones would leave hardly any runs.
        let end = if self.throw(4) == 0 {
            one.max(other)
        } else {
            one + self.throw(4)
        };
        one..end
    }
}

fn indices(lines: &Range<u32>) -> Range<usize> {
    usize_from_u32(lines.start)..usize_from_u32(lines.end)
}

/// The number of every line, from the runs that cover `lines` in order and without a gap.
fn spread(runs: &Runs, lines: Range<u32>) -> Vec<u32> {
    let mut numbers = Vec::new();
    let mut before = None;
    let mut next = lines.start;
    for (run, number) in runs.runs_in(lines.clone()) {
        assert_eq!(run.start, next);
        assert_ne!(before, Some(number), "neighbours differ");
        next = run.end;
        before = Some(number);
        numbers.extend(run.map(|_| number));
    }
    assert_eq!(next, lines.end);
    numbers
}

/// The same lines kept in both ways.
struct Both {
    runs: Runs,
    model: Vec<u32>,
}

impl Both {
    fn change(&mut self, dice: &mut Dice) {
        let lines = dice.lines();
        match dice.throw(10) {
            0 if self.runs.end() < 2 * LINES => self.insert(lines.start, dice.throw(6)),
            1 => self.remove(&lines),
            2 => self.move_numbers(&lines, dice.throw(LINES)),
            3 => self.renumber(),
            _ => {
                let number = dice.throw(4);
                self.runs.set(lines.clone(), number);
                self.model[indices(&lines)].fill(number);
            }
        }
    }

    fn insert(&mut self, at: u32, count: u32) {
        self.runs.insert(at, count);
        let place = usize_from_u32(at);
        self.model
            .splice(place..place, std::iter::repeat_n(0, usize_from_u32(count)));
        self.model.truncate(usize_from_u32(ALL.end));
    }

    fn remove(&mut self, lines: &Range<u32>) {
        self.runs.remove(lines.clone());
        self.model.drain(indices(lines));
        self.model.resize(usize_from_u32(ALL.end), 0);
    }

    fn move_numbers(&mut self, lines: &Range<u32>, to: u32) {
        let count = lines.end - lines.start;
        let landing = to..to + count;
        let numbers = self.model[indices(lines)].to_vec();

        let taken = self.runs.take(lines.clone());
        assert!(taken.is_sound());
        assert_eq!(spread(&taken, 0..count), numbers);
        self.runs.put(landing.clone(), &taken);

        self.model[indices(lines)].fill(0);
        self.model[indices(&landing)].copy_from_slice(&numbers);
    }

    fn renumber(&mut self) {
        let number_for = |old: u32| [0, 2, 2, 1][usize_from_u32(old)];
        self.runs.renumber(number_for);
        for number in &mut self.model {
            *number = number_for(*number);
        }
    }

    fn check(&self, part: &Range<u32>, at: &str) {
        let first = usize_from_u32(part.start);
        assert!(self.runs.is_sound(), "{at}");
        assert_eq!(spread(&self.runs, ALL), self.model, "{at}");
        assert_eq!(
            spread(&self.runs, part.clone()),
            self.model[indices(part)],
            "{at}"
        );
        assert_eq!(self.runs.get(part.start), self.model[first], "{at}");

        let mut line_by_line = Runs::new();
        for (line, number) in self.model.iter().enumerate() {
            let row = u32_from_usize(line);
            line_by_line.set(row..row + 1, *number);
        }
        assert!(self.runs == line_by_line, "{at}");
    }
}

#[test]
fn holds_what_a_list_of_lines_holds() {
    for seed in 1..3_000 {
        let mut dice = Dice(seed);
        let mut both = Both {
            runs: Runs::new(),
            model: vec![0; usize_from_u32(ALL.end)],
        };
        for step in 0..60 {
            both.change(&mut dice);
            both.check(&dice.lines(), &format!("seed {seed}, step {step}"));
        }
    }
}

#[test]
fn nothing_and_one_run_take_little_memory() {
    let mut runs = Runs::new();
    assert_eq!(runs.heap_bytes().taken, 0);
    runs.set(5..9, 0);
    runs.insert(0, 3);
    runs.remove(0..3);
    assert_eq!(runs.heap_bytes().taken, 0);
    assert!(runs.is_empty());

    runs.set(0..1_048_576, 7);
    assert_eq!(runs.heap_bytes().used, 8);
}
