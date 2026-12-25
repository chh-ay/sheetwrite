//! What a pair of groups adds up, so that a row can also be taken out of it again.

use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use super::exact_sum::ExactSum;
use super::plan::Aggregation;
use crate::eval::analysis::grouping::range_number;
use crate::eval::fold_case_into;
use crate::types::{FormulaError, Value};

/// The kind of what a source row contributed to one value field, stored per row so an edit can
/// remove exactly the old contribution. A text payload is a [`TextIds`] id for DISTINCTCOUNT and
/// unused otherwise; an error payload is its error slot.
pub(super) const CONTRIBUTION_BLANK: u8 = 0;
const CONTRIBUTION_NUMBER: u8 = 1;
pub(super) const CONTRIBUTION_TEXT: u8 = 2;
const CONTRIBUTION_BOOL: u8 = 3;
const CONTRIBUTION_ERROR: u8 = 4;

/// What one source row gives one value field.
#[derive(Clone, Copy)]
pub(super) struct Contribution {
    pub(super) kind: u8,
    /// A number's bits, a counted text's id, 0 or 1 for a logical value, or an error's slot.
    pub(super) payload: u64,
}

impl Contribution {
    pub(super) const BLANK: Self = Self::new(CONTRIBUTION_BLANK, 0);

    const fn new(kind: u8, payload: u64) -> Self {
        Self { kind, payload }
    }
}

/// Multiset key tags. MIN and MAX store only numbers, so their keys sort in
/// numeric order; DISTINCTCOUNT counts keys of every tag.
const TAG_NUMBER: u8 = 0;
const TAG_TEXT: u8 = 1;
const TAG_BOOL: u8 = 2;

/// Case-folded and counted text keys of DISTINCTCOUNT fields, so a row's contribution stores a
/// small id instead of its text.
#[derive(Default)]
pub(super) struct TextIds {
    ids: FxHashMap<Rc<str>, u32>,
    texts: Vec<Option<Rc<str>>>,
    uses: Vec<u32>,
    free: Vec<u32>,
}

impl TextIds {
    /// `folded` is a case fold from [`fold_case_into`].
    fn acquire(&mut self, folded: &str) -> u32 {
        if let Some(&id) = self.ids.get(folded) {
            self.uses[id as usize] += 1;
            return id;
        }

        let shared: Rc<str> = Rc::from(folded);
        let id = if let Some(id) = self.free.pop() {
            self.texts[id as usize] = Some(Rc::clone(&shared));
            self.uses[id as usize] = 1;
            id
        } else {
            self.texts.push(Some(Rc::clone(&shared)));
            self.uses.push(1);
            (self.texts.len() - 1) as u32
        };

        self.ids.insert(shared, id);
        id
    }

    pub(super) fn release(&mut self, id: u32) {
        let uses = &mut self.uses[id as usize];
        *uses -= 1;
        if *uses == 0 {
            if let Some(text) = self.texts[id as usize].take() {
                self.ids.remove(&text);
            }
            self.free.push(id);
        }
    }

    pub(super) fn retained_bytes(&self) -> usize {
        self.ids.capacity() * (size_of::<Rc<str>>() + size_of::<u32>() + 1)
            + self.texts.capacity() * size_of::<Option<Rc<str>>>()
            + self.uses.capacity() * size_of::<u32>()
            + self.ids.keys().map(|text| text.len()).sum::<usize>()
    }
}

#[derive(Default)]
pub(super) struct Partial {
    /// Only the aggregations that [`Aggregation::keeps_sum`] names keep this.
    sum: ExactSum,
    numbers: u32,
    nonblank: u32,
    /// The first error by source row is the aggregate's error.
    #[expect(
        clippy::type_complexity,
        reason = "an optional boxed map: error-free partials keep one pointer, not an inline tree header; a named wrapper would add nothing"
    )]
    errors: Option<Box<BTreeMap<u32, FormulaError>>>,
    /// `(tag, key) → rows` of the aggregations that keep a multiset.
    #[expect(
        clippy::type_complexity,
        reason = "an optional boxed map: SUM, COUNT and AVERAGE partials keep one pointer, not an unused tree header; a named wrapper would add nothing"
    )]
    multiset: Option<Box<BTreeMap<(u8, u64), u32>>>,
}

/// Number bits that sort like the numbers: negatives are flipped and positives get the sign bit.
/// Negative zero folds into zero.
fn ordered_bits(number: f64) -> u64 {
    let bits = (number + 0.0).to_bits();
    if bits >> 63 == 1 {
        !bits
    } else {
        bits | (1 << 63)
    }
}

const fn number_from_ordered_bits(bits: u64) -> f64 {
    f64::from_bits(if bits >> 63 == 1 {
        bits & !(1 << 63)
    } else {
        !bits
    })
}

/// An aggregate that overflowed is `#NUM!`, as the worksheet functions report it.
const fn finite_number(number: f64) -> Value {
    if number.is_finite() {
        Value::number(number)
    } else {
        Value::Error(FormulaError::Num)
    }
}

impl Partial {
    // This is inline at each caller. With more than one caller wasm-opt keeps it out of line, and
    // every edit then pays a call per aggregate.
    #[inline(always)]
    pub(super) fn update(
        &mut self,
        aggregation: Aggregation,
        Contribution { kind, payload }: Contribution,
        row: u32,
        adding: bool,
    ) {
        if kind != CONTRIBUTION_BLANK {
            if adding {
                self.nonblank += 1;
            } else {
                self.nonblank -= 1;
            }
        }

        let multiset_key = match kind {
            CONTRIBUTION_NUMBER => {
                let number = f64::from_bits(payload);
                let signed = if adding { number } else { -number };
                if aggregation.keeps_sum() {
                    self.sum.add(signed);
                }
                if adding {
                    self.numbers += 1;
                } else {
                    self.numbers -= 1;
                }
                Some((TAG_NUMBER, ordered_bits(number)))
            }
            CONTRIBUTION_TEXT if aggregation == Aggregation::DistinctCount => {
                Some((TAG_TEXT, payload))
            }
            CONTRIBUTION_BOOL if aggregation == Aggregation::DistinctCount => {
                Some((TAG_BOOL, payload))
            }
            CONTRIBUTION_ERROR if aggregation.shows_errors() => {
                let error = FormulaError::from_calculated_or_value_error(payload);
                self.count_error(row, error, adding);
                None
            }
            _ => None,
        };

        if let Some(key) = multiset_key.filter(|_| aggregation.keeps_multiset()) {
            self.count_key(key, adding);
        }
    }

    /// This is inlined into [`Self::update`], which runs it for every changed source row.
    #[inline(always)]
    fn count_error(&mut self, row: u32, error: FormulaError, adding: bool) {
        if adding {
            self.errors.get_or_insert_default().insert(row, error);
        } else if let Some(errors) = &mut self.errors {
            errors.remove(&row);
            if errors.is_empty() {
                self.errors = None;
            }
        }
    }

    /// This is inlined into [`Self::update`], which runs it for every changed source row.
    #[inline(always)]
    fn count_key(&mut self, key: (u8, u64), adding: bool) {
        let multiset = self.multiset.get_or_insert_default();
        if adding {
            *multiset.entry(key).or_insert(0) += 1;
            return;
        }
        let Some(count) = multiset.get_mut(&key) else {
            unreachable!("a row takes out only what it has put in");
        };
        *count -= 1;
        if *count != 0 {
            return;
        }
        multiset.remove(&key);
        if multiset.is_empty() {
            self.multiset = None;
        }
    }

    /// The result is as if each row of `other` had been added here.
    pub(super) fn merge(&mut self, other: &Self) {
        self.sum.merge(&other.sum);
        self.numbers += other.numbers;
        self.nonblank += other.nonblank;
        if let Some(errors) = &other.errors {
            self.errors
                .get_or_insert_default()
                .extend(errors.iter().map(|(&row, &error)| (row, error)));
        }
        if let Some(multiset) = &other.multiset {
            let target = self.multiset.get_or_insert_default();
            for (&key, &count) in multiset.iter() {
                *target.entry(key).or_insert(0) += count;
            }
        }
    }

    pub(super) fn result(&self, aggregation: Aggregation) -> Value {
        if aggregation.shows_errors() {
            if let Some((_, &error)) = self
                .errors
                .as_ref()
                .and_then(|errors| errors.first_key_value())
            {
                return Value::Error(error);
            }
        }

        let numbers = || {
            self.multiset
                .as_ref()
                .map(|multiset| multiset.range((TAG_NUMBER, 0)..=(TAG_NUMBER, u64::MAX)))
        };
        match aggregation {
            Aggregation::Sum => Value::number(self.sum.value()),
            Aggregation::Count => Value::number(f64::from(self.numbers)),
            Aggregation::Average if self.numbers == 0 => Value::Error(FormulaError::DivZero),
            Aggregation::Average => Value::number(self.sum.value() / f64::from(self.numbers)),
            Aggregation::Min => Value::number(
                numbers()
                    .and_then(|mut keys| keys.next())
                    .map_or(0.0, |(&(_, bits), _)| number_from_ordered_bits(bits)),
            ),
            Aggregation::Max => Value::number(
                numbers()
                    .and_then(|mut keys| keys.next_back())
                    .map_or(0.0, |(&(_, bits), _)| number_from_ordered_bits(bits)),
            ),
            Aggregation::CountA => Value::number(f64::from(self.nonblank)),
            Aggregation::DistinctCount => {
                Value::number(self.multiset.as_ref().map_or(0, |multiset| multiset.len()) as f64)
            }
            Aggregation::Product => self.product(),
            Aggregation::StdDev | Aggregation::StdDevP | Aggregation::Var | Aggregation::VarP => {
                self.deviation(aggregation)
            }
        }
    }

    /// PRODUCT without numbers is 0, as the worksheet function's. The walk stops at a zero factor
    /// or once the product overflows, so a large group costs a few dozen factors, not one per
    /// distinct number.
    #[cold]
    #[inline(never)]
    fn product(&self) -> Value {
        let Some(multiset) = self.multiset.as_ref().filter(|_| self.numbers > 0) else {
            return Value::number(0.0);
        };
        if multiset.contains_key(&(TAG_NUMBER, ordered_bits(0.0))) {
            return Value::number(0.0);
        }
        let mut product = 1.0;
        for (&(_, bits), &count) in multiset.range((TAG_NUMBER, 0)..=(TAG_NUMBER, u64::MAX)) {
            product *=
                number_from_ordered_bits(bits).powi(i32::try_from(count).unwrap_or(i32::MAX));
            if !product.is_finite() || product == 0.0 {
                break;
            }
        }
        finite_number(product)
    }

    /// Gives `#DIV/0!` without two numbers (one for the population forms). The mean comes from the
    /// exact sum, so one pass over the distinct numbers sums the squared deviations, as the
    /// worksheet functions do.
    #[cold]
    #[inline(never)]
    fn deviation(&self, aggregation: Aggregation) -> Value {
        let population = matches!(aggregation, Aggregation::StdDevP | Aggregation::VarP);
        let count = f64::from(self.numbers);
        let divisor = if population { count } else { count - 1.0 };
        let Some(multiset) = self.multiset.as_ref().filter(|_| divisor > 0.0) else {
            return Value::Error(FormulaError::DivZero);
        };
        let mean = self.sum.value() / count;
        let squares: f64 = multiset
            .range((TAG_NUMBER, 0)..=(TAG_NUMBER, u64::MAX))
            .map(|(&(_, bits), &count)| {
                let deviation = number_from_ordered_bits(bits) - mean;
                deviation * deviation * f64::from(count)
            })
            .sum();
        let variance = squares / divisor;
        finite_number(
            if matches!(aggregation, Aggregation::Var | Aggregation::VarP) {
                variance
            } else {
                variance.sqrt()
            },
        )
    }

    pub(super) fn retained_bytes(&self) -> usize {
        // A B-tree entry costs its key and value plus a share of the node.
        const BTREE_ENTRY_OVERHEAD: usize = 8;
        self.sum.retained_bytes()
            + self.errors.as_ref().map_or(0, |errors| {
                size_of::<BTreeMap<u32, FormulaError>>()
                    + errors.len()
                        * (size_of::<u32>() + size_of::<FormulaError>() + BTREE_ENTRY_OVERHEAD)
            })
            + self.multiset.as_ref().map_or(0, |multiset| {
                size_of::<BTreeMap<(u8, u64), u32>>()
                    + multiset.len()
                        * (size_of::<(u8, u64)>() + size_of::<u32>() + BTREE_ENTRY_OVERHEAD)
            })
    }
}

/// DISTINCTCOUNT text takes a reference to the id of its case fold, which the row releases when it
/// stops contributing it.
pub(super) fn contribution(
    aggregation: Aggregation,
    value: Value,
    folded: &mut String,
    texts: &mut TextIds,
) -> Contribution {
    match value {
        Value::Blank => Contribution::BLANK,
        number @ Value::Number(_) => match range_number(&number) {
            Ok(Some(finite)) => Contribution::new(CONTRIBUTION_NUMBER, finite.to_bits()),
            Ok(None) => Contribution::BLANK,
            Err(error) => Contribution::new(CONTRIBUTION_ERROR, error.slot() as u64),
        },

        Value::Text(text) => Contribution::new(
            CONTRIBUTION_TEXT,
            if aggregation == Aggregation::DistinctCount {
                folded.clear();
                fold_case_into(&text, folded);
                u64::from(texts.acquire(folded))
            } else {
                0
            },
        ),
        Value::Bool(boolean) => Contribution::new(CONTRIBUTION_BOOL, u64::from(boolean)),
        Value::Error(error) => Contribution::new(CONTRIBUTION_ERROR, error.slot() as u64),
    }
}
