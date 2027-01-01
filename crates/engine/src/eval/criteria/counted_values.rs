//! How often a value occurs among others, as Excel's rules for duplicate and unique values
//! count it: like COUNTIF, but a text with an operator such as `>5` is only a text, errors
//! count, and an empty text is equal to a blank cell.

use std::cell::RefCell;

use rustc_hash::FxHashMap;
use sheetwrite_base::push_text_key;

use super::{criteria_number, Criterion, CriterionOperand, EqualNumbers, Wildcard};
use crate::eval::text::is_long_text;
use crate::types::{FormulaError, Value};

type TextCounts = FxHashMap<Box<str>, u32>;

/// One for each [`FormulaError::slot`].
type ErrorCounts = [u32; FormulaError::SHOWN_COUNT + 1];

/// What a range holds.
#[derive(Default)]
pub(crate) struct FoundValues {
    pub(crate) numbers: Vec<f64>,
    pub(crate) logicals: Vec<bool>,
    pub(crate) has_blank: bool,
    texts: TextCounts,
    errors: ErrorCounts,
}

impl FoundValues {
    pub(crate) fn add_text(&mut self, text: &str) {
        if let Some(count) = self.texts.get_mut(text) {
            *count += 1;
        } else {
            self.texts.insert(text.into(), 1);
        }
    }

    pub(crate) const fn add_error(&mut self, error: FormulaError) {
        self.errors[error.slot()] += 1;
    }
}

/// The values of a range, for many questions.
pub(crate) struct CountedValues {
    /// In their order.
    numbers: Vec<f64>,
    /// The texts that COUNTIF reads as numbers, in the order of these.
    numeric_texts: Vec<f64>,
    texts: TextCounts,
    /// By what `=` compares.
    texts_by_key: FxHashMap<Vec<u8>, u32>,
    falses: u32,
    trues: u32,
    errors: ErrorCounts,
    has_blank: bool,
    /// The answers that needed all texts. Many cells can ask the same.
    asked: RefCell<TextCounts>,
}

impl CountedValues {
    pub(crate) fn new(found: FoundValues) -> Self {
        let FoundValues {
            mut numbers,
            logicals,
            has_blank,
            texts,
            errors,
        } = found;
        let mut numeric_texts = Vec::new();
        let mut texts_by_key: FxHashMap<Vec<u8>, u32> = FxHashMap::default();
        for (text, &count) in &texts {
            if let Some(number) = criteria_number(text) {
                numeric_texts.extend((0..count).map(|_| number));
            }
            *texts_by_key.entry(key_of(text)).or_default() += count;
        }
        numbers.sort_unstable_by(f64::total_cmp);
        numeric_texts.sort_unstable_by(f64::total_cmp);

        let trues = count(logicals.iter().filter(|flag| **flag));
        Self {
            numbers,
            numeric_texts,
            texts,
            texts_by_key,
            falses: count(&logicals) - trues,
            trues,
            errors,
            has_blank,
            asked: RefCell::default(),
        }
    }

    /// How many cells of the range are equal to `value`, which is one of them. Nothing is
    /// equal to a blank cell, and to an error that only says that the value isn't known yet.
    pub(crate) fn count_equal_to(&self, value: &Value) -> u32 {
        match value {
            Value::Number(number) => self.count_number(&EqualNumbers::of(*number)),
            Value::Bool(flag) => self.count_logical(*flag),
            Value::Text(text) => self.count_text(text),
            Value::Blank
            | Value::Error(FormulaError::Loading | FormulaError::Busy | FormulaError::Circular) => {
                0
            }
            Value::Error(error) => self.errors[error.slot()],
        }
    }

    fn count_number(&self, equal: &EqualNumbers) -> u32 {
        count_equal(&self.numbers, equal) + count_equal(&self.numeric_texts, equal)
    }

    const fn count_logical(&self, flag: bool) -> u32 {
        if flag {
            self.trues
        } else {
            self.falses
        }
    }

    /// COUNTIF gives an error for a long text, so that counts nothing.
    fn count_text(&self, text: &str) -> u32 {
        if text.is_empty() {
            // Several blank cells make no more of a duplicate than one.
            return self.count_same_text(text) + u32::from(self.has_blank);
        }
        if is_long_text(text) {
            return 0;
        }
        let Ok(criterion) = Criterion::of_operand(None, text) else {
            return 0;
        };

        match &criterion.operand {
            CriterionOperand::Number(equal) => self.count_number(equal),
            CriterionOperand::Bool(flag) => self.count_logical(*flag),
            CriterionOperand::Text(written) => self.count_same_text(written),
            CriterionOperand::Pattern(pattern) => self.count_matches(text, pattern),
            CriterionOperand::Error(_)
            | CriterionOperand::Nothing
            | CriterionOperand::Shown { .. } => 0,
        }
    }

    fn count_same_text(&self, text: &str) -> u32 {
        let count = self.texts_by_key.get(&key_of(text));
        count.copied().unwrap_or_default()
    }

    fn count_matches(&self, written: &str, pattern: &Wildcard) -> u32 {
        if let Some(&known) = self.asked.borrow().get(written) {
            return known;
        }

        let texts = self.texts.iter();
        let all = texts
            .filter(|(text, _)| pattern.matches(text))
            .map(|(_, count)| count)
            .sum();
        self.asked.borrow_mut().insert(written.into(), all);
        all
    }
}

fn count_equal(sorted: &[f64], equal: &EqualNumbers) -> u32 {
    let from = sorted.partition_point(|number| equal.compare(*number).is_lt());
    let equal_ones = sorted.iter().skip(from);
    count(equal_ones.take_while(|number| equal.compare(**number).is_eq()))
}

/// A sheet has fewer cells than `u32` can count.
fn count<T>(values: impl IntoIterator<Item = T>) -> u32 {
    values.into_iter().map(|_| 1).sum()
}

fn key_of(text: &str) -> Vec<u8> {
    let mut key = Vec::new();
    push_text_key(text, &mut key);
    key
}
