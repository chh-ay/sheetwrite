//! Literal REGEX patterns, shared by the formulas of one store.
//!
//! When a formula is installed, the literal pattern argument of `REGEXTEST`,
//! `REGEXREPLACE` or `REGEXEXTRACT` becomes an [`Ast::RegexPattern`] node.
//! Formulas with the same pattern text hold the same [`SharedPattern`], which
//! compiles once for each case mode on first use. The formulas own it: it is
//! freed when the last formula that holds it goes. The store keeps only a
//! weak index from pattern text to the shared pattern, so it never keeps a
//! compiled program alive by itself.

use std::cell::{Cell, OnceCell};
use std::rc::{Rc, Weak};

use crate::calc::{Ast, Func};
use crate::memory::MemoryOwnerStats;
use crate::regular_expression::{compile, CompileError, Program, TooManySteps};
use crate::types::{FormulaError, FormulaResult};

/// The index sweeps dead entries once it holds this many, and after that
/// whenever it doubles, so sweeping costs O(1) per installed pattern.
const FIRST_SWEEP_LEN: usize = 64;

/// Argument position of the pattern in every REGEX function.
const PATTERN_ARGUMENT: usize = 1;

/// The size of all programs that patterns keep: 16 MiB. Each formula can have
/// a pattern of its own, and the largest program takes 2 MiB.
const KEPT_SIZE_MAX: usize = 1 << 20;

/// A pattern's program, or its error.
pub(crate) type PatternProgram = FormulaResult<Rc<Program>>;

/// One pattern text and its compiled programs, one per case mode.
pub(crate) struct SharedPattern {
    /// Shared with the store's index entry, so the text is stored once.
    text: Rc<str>,
    case_sensitive: OnceCell<PatternProgram>,
    /// The case-insensitive program, compiled on first use.
    case_insensitive: OnceCell<PatternProgram>,
    /// The size of the programs that all patterns of the store keep.
    kept_size: Rc<Cell<usize>>,
}

impl SharedPattern {
    const fn new(text: Rc<str>, kept_size: Rc<Cell<usize>>) -> Self {
        Self {
            text,
            case_sensitive: OnceCell::new(),
            case_insensitive: OnceCell::new(),
            kept_size,
        }
    }

    /// The pattern as written in the formula.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    const fn cell(&self, insensitive: bool) -> &OnceCell<PatternProgram> {
        if insensitive {
            &self.case_insensitive
        } else {
            &self.case_sensitive
        }
    }

    pub(crate) fn kept(&self, insensitive: bool) -> Option<PatternProgram> {
        self.cell(insensitive).get().cloned()
    }

    /// Keeps the outcome for later recalculations while there is room.
    pub(crate) fn keep(&self, insensitive: bool, compiled: &Result<Rc<Program>, CompileError>) {
        let (program, size) = match compiled {
            Ok(program) => (Ok(Rc::clone(program)), program.size()),
            Err(CompileError::Refused) => (Err(FormulaError::Value), 0),
            Err(CompileError::TooManySteps) => return,
        };
        let kept_size = self.kept_size.get() + size;
        if kept_size <= KEPT_SIZE_MAX && self.cell(insensitive).set(program).is_ok() {
            self.kept_size.set(kept_size);
        }
    }
}

impl Drop for SharedPattern {
    fn drop(&mut self) {
        let programs = [&self.case_sensitive, &self.case_insensitive];
        let size: usize = programs
            .into_iter()
            .filter_map(|cell| cell.get()?.as_ref().ok())
            .map(|program| program.size())
            .sum();

        self.kept_size.set(self.kept_size.get() - size);
    }
}

impl PartialEq for SharedPattern {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl std::fmt::Debug for SharedPattern {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.text)
    }
}

/// One pattern text in [`PatternIndex`] and the pattern formulas share for it,
/// while any formula holds it.
struct IndexEntry {
    text: Rc<str>,
    pattern: Weak<SharedPattern>,
}

/// The store's weak index from pattern text to the formulas' shared pattern,
/// sorted by text. Formulas are installed far less often than they are
/// evaluated, so a sorted list serves the lookups.
#[derive(Default)]
pub(crate) struct PatternIndex {
    entries: Vec<IndexEntry>,
    sweep_at: usize,
    kept_size: Rc<Cell<usize>>,
}

impl PatternIndex {
    /// The shared pattern for `text`, made when no formula holds one yet.
    fn shared(&mut self, text: &str) -> Rc<SharedPattern> {
        let found = self
            .entries
            .binary_search_by(|entry| entry.text.as_ref().cmp(text));
        let key = match found {
            Ok(position) => {
                let entry = &self.entries[position];
                if let Some(pattern) = entry.pattern.upgrade() {
                    return pattern;
                }
                Rc::clone(&entry.text)
            }
            Err(_) => Rc::from(text),
        };

        let pattern = Rc::new(SharedPattern::new(
            Rc::clone(&key),
            Rc::clone(&self.kept_size),
        ));
        let entry = IndexEntry {
            text: key,
            pattern: Rc::downgrade(&pattern),
        };
        match found {
            Ok(position) => self.entries[position] = entry,
            Err(position) => {
                self.entries.insert(position, entry);
                self.sweep_when_grown();
            }
        }
        pattern
    }

    /// Drops the entries of patterns no formula holds, so the list holds at
    /// most about twice its live entries.
    fn sweep_when_grown(&mut self) {
        if self.entries.len() < self.sweep_at.max(FIRST_SWEEP_LEN) {
            return;
        }

        self.entries
            .retain(|entry| entry.pattern.strong_count() > 0);
        self.sweep_at = self.entries.len() * 2;
    }

    /// Replaces the literal pattern arguments of the REGEX calls in `ast`
    /// with shared pattern nodes.
    pub(crate) fn bind(&mut self, ast: &mut Ast) {
        if let Ast::Func(Func::Analysis(id), arguments, _) = ast {
            if is_regex_function(*id) {
                self.bind_pattern(arguments);
            }
        }
        ast.fold_children_mut(&mut |child| {
            self.bind(child);
            false
        });
    }

    /// Counts the index and each pattern text once. Compiled programs are not
    /// counted.
    pub(crate) fn add_memory_stats(&self, out: &mut MemoryOwnerStats) {
        let bytes = size_of::<Self>();
        out.add_payload(bytes, bytes);
        out.add_vec::<IndexEntry>(self.entries.len(), self.entries.capacity());
        for IndexEntry { text, .. } in &self.entries {
            out.add_payload(text.len(), text.len());
        }
    }

    fn bind_pattern(&mut self, arguments: &mut [Ast]) {
        let Some(argument) = arguments.get_mut(PATTERN_ARGUMENT) else {
            return;
        };
        let Ast::Str(text) = argument else {
            return;
        };

        *argument = Ast::RegexPattern(self.shared(text));
    }
}

/// Whether the analysis function `id` is a REGEX function, whose literal
/// pattern the store's formulas share. The parser records such a call, so
/// installing other formulas skips the pattern walk.
pub(crate) const fn is_regex_function(id: u16) -> bool {
    use super::analysis::{REGEXEXTRACT_ID, REGEXREPLACE_ID, REGEXTEST_ID};

    matches!(id, REGEXTEST_ID | REGEXREPLACE_ID | REGEXEXTRACT_ID)
}

/// Patterns fold case for ASCII only, so a case-insensitive pattern with
/// a non-ASCII cased character or a code point escape could give a wrong match.
fn needs_unicode_case(pattern: &str, insensitive: bool) -> bool {
    let folds = insensitive
        || pattern.split("(?").skip(1).any(|group| {
            group
                .split(|character: char| !character.is_ascii_alphabetic())
                .next()
                .is_some_and(|flags| flags.contains('i'))
        });
    folds
        && (pattern.chars().any(|character| {
            !character.is_ascii()
                && (character.to_lowercase().ne([character])
                    || character.to_uppercase().ne([character]))
        }) || pattern.contains("\\x"))
}

/// Compiles `pattern`, unless it can't run as Excel would.
pub(super) fn build_regex(
    pattern: &str,
    insensitive: bool,
    extra: &mut ExtraSteps,
) -> Result<Rc<Program>, CompileError> {
    if needs_unicode_case(pattern, insensitive) {
        return Err(CompileError::Refused);
    }

    extra
        .lend(pattern, |steps_left| {
            compile(pattern, insensitive, steps_left)
        })
        .map(Rc::new)
}

/// Excel gives up on a pattern that takes too long with the same error.
impl From<TooManySteps> for FormulaError {
    fn from(_: TooManySteps) -> Self {
        Self::Value
    }
}

impl From<CompileError> for FormulaError {
    fn from(_: CompileError) -> Self {
        Self::Value
    }
}

/// The steps that reading a pattern or searching a text has for each byte of
/// it. Ordinary patterns take fewer than 40.
const STEPS_PER_BYTE: usize = 64;
/// What one call may take beyond them: 0.1 to 0.2 seconds. Excel still answers
/// `(a?){200}a{200}` on 32,000 characters, which takes 29 million.
const EXTRA_STEPS_PER_CALL: usize = 30_000_000;
/// What all calls of one recalculation may take beyond them: 1 to 2 seconds.
const EXTRA_STEPS_PER_RECALCULATION: usize = 300_000_000;

/// The extra steps that the calls of one recalculation have taken.
#[derive(Default)]
pub(crate) struct ExtraSteps {
    taken: usize,
}

impl ExtraSteps {
    /// Does `work` on `text` with the steps left for it, which it counts down.
    pub(super) fn lend<T>(&mut self, text: &str, work: impl FnOnce(&mut usize) -> T) -> T {
        let extra = EXTRA_STEPS_PER_CALL.min(EXTRA_STEPS_PER_RECALCULATION - self.taken);
        let mut left = STEPS_PER_BYTE * (text.len() + 1) + extra;
        let result = work(&mut left);

        self.taken += extra.saturating_sub(left);
        result
    }
}

#[cfg(test)]
mod tests;
