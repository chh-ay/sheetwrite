//! How often a value occurs among others, as COUNTIF counts it.

use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_base::push_text_key;

use super::{criteria_number, Criterion, CriterionOperand, EqualNumbers};
use crate::calc::CmpOp;
use crate::types::Value;

pub(crate) type TextCounts = FxHashMap<Box<str>, u32>;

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
    /// The answers that needed all values. Many cells can ask the same.
    asked: RefCell<TextCounts>,
}

impl CountedValues {
    pub(crate) fn new(mut numbers: Vec<f64>, texts: TextCounts, logicals: &[bool]) -> Self {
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
            falses: count(logicals) - trues,
            trues,
            asked: RefCell::default(),
        }
    }

    /// `COUNTIF(values, value)`. A value that COUNTIF gives an error for counts nothing.
    pub(crate) fn count_if(&self, value: Value) -> u32 {
        let text = if let Value::Text(text) = &value {
            Some(Rc::clone(text))
        } else {
            None
        };
        let Ok(criterion) = Criterion::parse_argument(value) else {
            return 0;
        };

        match (&criterion.operand, criterion.op) {
            (CriterionOperand::Number(equal), CmpOp::Eq) => {
                count_equal(&self.numbers, equal) + count_equal(&self.numeric_texts, equal)
            }
            (CriterionOperand::Text(written), CmpOp::Eq) => {
                let count = self.texts_by_key.get(&key_of(written));
                count.copied().unwrap_or_default()
            }
            (CriterionOperand::Bool(false), CmpOp::Eq) => self.falses,
            (CriterionOperand::Bool(true), CmpOp::Eq) => self.trues,
            // Only a text can ask for more: a pattern, or an operator such as `>5`.
            _ => text.map_or(0, |written| self.count_all(&written, &criterion)),
        }
    }

    fn count_all(&self, written: &str, criterion: &Criterion) -> u32 {
        if let Some(&known) = self.asked.borrow().get(written) {
            return known;
        }

        let of_numbers = count(
            self.numbers
                .iter()
                .filter(|number| criterion.matches_number(**number)),
        );
        let of_texts: u32 = self
            .texts
            .iter()
            .filter(|(text, _)| criterion.matches_text(text))
            .map(|(_, count)| count)
            .sum();
        let of_logicals: u32 = [(false, self.falses), (true, self.trues)]
            .into_iter()
            .filter(|(flag, _)| criterion.matches(&Value::Bool(*flag)))
            .map(|(_, count)| count)
            .sum();

        let all = of_numbers + of_texts + of_logicals;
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
