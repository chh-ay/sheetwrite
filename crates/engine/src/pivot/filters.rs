//! The filters that leave out rows of the source: kept items, dates and labels.

use std::borrow::Cow;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_document::{PivotLabel, PivotLabelFilter, PivotLabelRange};

use super::plan::text_bytes;
use crate::eval::analysis::grouping::{compare_group_values, key_part, KeyPart};
use crate::eval::{fold_case_into, Wildcard};
use crate::float_text::NumberText;
use crate::types::Value;

/// Label filters match this caption of a blank item.
pub(super) const BLANK_CAPTION: &str = "(blank)";

/// A row stays when its value equals one of `keep`.
#[derive(Clone, Debug)]
pub(crate) struct PivotFilter {
    pub(crate) field: usize,
    pub(super) keep: Vec<Value>,
    /// Indices into `keep` by key bucket, so checking a row costs one lookup instead of a scan of
    /// every kept value. Kept errors cannot be keys and match no row, so no bucket holds them.
    buckets: FxHashMap<KeyPart, Vec<usize>>,
    /// Nonempty text has buckets of its own by case fold, so a text row looks up its borrowed fold
    /// instead of building an owned key.
    text_buckets: FxHashMap<String, Vec<usize>>,
}

/// The buckets derive from `keep`, so the keep-list alone decides equality, which decides whether a
/// redefined pivot keeps its cache.
impl PartialEq for PivotFilter {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.keep == other.keep
    }
}

impl PivotFilter {
    pub(crate) fn new(field: usize, keep: Vec<Value>) -> Self {
        let mut buckets: FxHashMap<KeyPart, Vec<usize>> = FxHashMap::default();
        let mut text_buckets: FxHashMap<String, Vec<usize>> = FxHashMap::default();
        for (index, kept) in keep.iter().enumerate() {
            match key_part(kept) {
                Ok(KeyPart::Text(folded)) => text_buckets.entry(folded).or_default().push(index),
                Ok(part) => buckets.entry(part).or_default().push(index),
                Err(_) => {}
            }
        }

        Self {
            field,
            keep,
            buckets,
            text_buckets,
        }
    }

    /// `folded` is a reused case-fold buffer.
    pub(crate) fn keeps(&self, value: &Value, folded: &mut String) -> bool {
        let indices = match value {
            Value::Text(text) => {
                folded.clear();
                fold_case_into(text, folded);
                self.text_buckets.get(folded.as_str())
            }
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
                match key_part(value) {
                    Ok(part) => self.buckets.get(&part),
                    Err(_) => return false,
                }
            }
        };

        // Text that folds to one key shares a bucket, but differs in case only up to the fold, so
        // the bucket is compared again.
        indices.is_some_and(|bucket| {
            bucket
                .iter()
                .any(|&index| compare_group_values(&self.keep[index], value).is_eq())
        })
    }

    pub(super) fn retained_bytes(&self) -> usize {
        let bucket_entry = size_of::<Vec<usize>>() + 1;
        let indices = |indices: &Vec<usize>| indices.capacity() * size_of::<usize>();
        self.keep.capacity() * size_of::<Value>()
            + text_bytes(&self.keep)
            + self.buckets.capacity() * (size_of::<KeyPart>() + bucket_entry)
            + self.buckets.values().map(indices).sum::<usize>()
            + self.text_buckets.capacity() * (size_of::<String>() + bucket_entry)
            + self
                .text_buckets
                .iter()
                .map(|(text, bucket)| text.capacity() + indices(bucket))
                .sum::<usize>()
    }
}

/// Excel's Date Filters Between, as a timeline sets it. It keeps date serials on a day from `start`
/// through `end`, times of day included. Text, blanks and errors never pass.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DateFilter {
    pub(crate) field: usize,
    pub(crate) start: f64,
    pub(crate) end: f64,
}

impl DateFilter {
    pub(super) fn keeps(&self, value: &Value) -> bool {
        // A date serial counts days, so the day after `end` starts one later.
        matches!(value, Value::Number(number) if *number >= self.start && *number < self.end + 1.0)
    }
}

#[derive(Clone, Debug)]
enum LabelRule {
    /// Equals, Begins With, Ends With and Contains are a whole-caption Excel wildcard pattern (`*`,
    /// `?`, `~`), compared without case.
    Pattern(Rc<Wildcard>),
    /// With `inclusive` this is Greater Than Or Equal To; [`Self::Below`] is alike.
    Above {
        bound: Value,
        inclusive: bool,
    },
    Below {
        bound: Value,
        inclusive: bool,
    },
    Between(Value, Value),
}

/// Excel's Label Filters condition: a source row stays when its item passes. A "does not" condition
/// is its positive rule with `negated`. Order conditions compare as the axis sorts its items.
#[derive(Clone, Debug)]
pub(crate) struct LabelFilter {
    pub(crate) field: usize,
    /// It alone decides equality, as the rule derives from it.
    condition: PivotLabelFilter,
    rule: LabelRule,
    negated: bool,
}

impl PartialEq for LabelFilter {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.condition == other.condition
    }
}

fn label_value(label: &PivotLabel) -> Value {
    match label {
        PivotLabel::Number(number) => Value::number(number.get()),
        PivotLabel::Text(text) => Value::text(text.as_str()),
    }
}

/// Gives the text, a number in General, TRUE or FALSE, or Excel's "(blank)".
pub(super) fn caption_text(value: &Value) -> Cow<'_, str> {
    match value {
        Value::Text(text) if !text.is_empty() => Cow::Borrowed(text),
        Value::Number(number) => Cow::Owned(NumberText::of(*number).as_str().to_owned()),
        Value::Bool(true) => Cow::Borrowed("TRUE"),
        Value::Bool(false) => Cow::Borrowed("FALSE"),
        Value::Text(_) | Value::Blank | Value::Error(_) => Cow::Borrowed(BLANK_CAPTION),
    }
}

impl LabelFilter {
    /// Returns `None` for a pattern too long to parse. Text conditions read the caption of a number
    /// as the pattern.
    pub(crate) fn new(field: usize, condition: &PivotLabelFilter) -> Option<Self> {
        use PivotLabelFilter as Condition;

        let pattern = |prefix: &str, label: &PivotLabel, suffix: &str| -> Option<LabelRule> {
            let value = label_value(label);
            let text = caption_text(&value);
            let wildcard = Wildcard::parse(&format!("{prefix}{text}{suffix}")).ok()?;
            Some(LabelRule::Pattern(Rc::new(wildcard)))
        };
        let above = |label, inclusive| LabelRule::Above {
            bound: label_value(label),
            inclusive,
        };
        let below = |label, inclusive| LabelRule::Below {
            bound: label_value(label),
            inclusive,
        };
        let between = |range: &PivotLabelRange| {
            LabelRule::Between(label_value(&range.from), label_value(&range.to))
        };

        let (rule, negated) = match condition {
            Condition::Equal(label) => (pattern("", label, "")?, false),
            Condition::NotEqual(label) => (pattern("", label, "")?, true),
            Condition::StartsWith(label) => (pattern("", label, "*")?, false),
            Condition::NotStartsWith(label) => (pattern("", label, "*")?, true),
            Condition::EndsWith(label) => (pattern("*", label, "")?, false),
            Condition::NotEndsWith(label) => (pattern("*", label, "")?, true),
            Condition::Contains(label) => (pattern("*", label, "*")?, false),
            Condition::NotContains(label) => (pattern("*", label, "*")?, true),
            Condition::Greater(label) => (above(label, false), false),
            Condition::GreaterOrEqual(label) => (above(label, true), false),
            Condition::Less(label) => (below(label, false), false),
            Condition::LessOrEqual(label) => (below(label, true), false),
            Condition::Between(range) => (between(range), false),
            Condition::NotBetween(range) => (between(range), true),
        };

        Some(Self {
            field,
            condition: condition.clone(),
            rule,
            negated,
        })
    }

    pub(super) fn keeps(&self, value: &Value) -> bool {
        let passes = match &self.rule {
            LabelRule::Pattern(pattern) => pattern.matches_with_case(&caption_text(value), false),
            LabelRule::Above { bound, inclusive } => {
                let order = compare_group_values(value, bound);
                order.is_gt() || (*inclusive && order.is_eq())
            }
            LabelRule::Below { bound, inclusive } => {
                let order = compare_group_values(value, bound);
                order.is_lt() || (*inclusive && order.is_eq())
            }
            LabelRule::Between(low, high) => {
                compare_group_values(value, low).is_ge()
                    && compare_group_values(value, high).is_le()
            }
        };
        passes != self.negated
    }
}
