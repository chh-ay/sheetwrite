//! Values of one column that lie next to each other: a kind and a payload each,
//! as a sheet stores them.

use std::rc::Rc;

use crate::cells::{
    dense_resolved, encode_num, encode_str_id, payload_num, payload_str_id, RawCells,
};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{
    string_from_pool_ref, StringStorage, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER,
    KIND_STRING,
};

use super::super::cell_value_of;
use super::text_length;

/// What the text ids in payloads stand for.
#[derive(Clone, Copy)]
enum Texts<'c> {
    Workbook(&'c StringStorage),
    Own(&'c [Rc<str>]),
}

/// Values next to each other.
#[derive(Clone, Copy)]
pub(in crate::eval) struct ValueSlice<'c> {
    /// As the sheet stores them, where a formula's result has a mark; see
    /// [`Self::cell`].
    kinds: &'c [u8],
    payloads: &'c [u64],
    texts: Texts<'c>,
    has_only_numbers: bool,
}

impl<'c> ValueSlice<'c> {
    pub(in crate::eval) const fn stored(
        kinds: &'c [u8],
        payloads: &'c [u64],
        texts: &'c StringStorage,
    ) -> Self {
        Self {
            kinds,
            payloads,
            texts: Texts::Workbook(texts),
            has_only_numbers: false,
        }
    }

    pub(in crate::eval) const fn with_only_numbers(self, has_only_numbers: bool) -> Self {
        Self {
            has_only_numbers,
            ..self
        }
    }

    pub(in crate::eval) fn rows(self, rows: std::ops::Range<usize>) -> Self {
        Self {
            kinds: &self.kinds[rows.clone()],
            payloads: &self.payloads[rows],
            ..self
        }
    }

    /// Whether all are known to be numbers, so that nobody has to look at their
    /// kinds again. `false` says nothing.
    pub(in crate::eval) const fn has_only_numbers(self) -> bool {
        self.has_only_numbers
    }

    /// The kinds and payloads, for values without a mark: typed cells, copied
    /// results and calculated arrays.
    pub(in crate::eval) const fn raw(self) -> RawCells<'c> {
        RawCells {
            kinds: self.kinds,
            payloads: self.payloads,
        }
    }

    /// The kind and the payload of what the cell at `row` shows, typed or
    /// calculated.
    #[inline]
    pub(in crate::eval) fn cell(self, row: usize) -> (u8, u64) {
        dense_resolved(self.kinds[row], self.payloads[row])
    }

    #[inline]
    pub(in crate::eval) fn value(self, row: usize) -> Value {
        let (kind, payload) = self.cell(row);
        if kind == KIND_NUMBER {
            return Value::number(payload_num(payload));
        }
        self.other_value(kind, payload)
    }

    /// Out of line: most values are numbers, and many loops read values.
    #[inline(never)]
    fn other_value(self, kind: u8, payload: u64) -> Value {
        cell_value_of(kind, payload, |id| match self.texts {
            Texts::Workbook(texts) => string_from_pool_ref(texts, id).map(Value::text),
            Texts::Own(texts) => texts
                .get(usize_from_u32(id))
                .map(|text| Value::Text(Rc::clone(text))),
        })
    }

    /// The payloads, when each is a finite number, or also `TRUE` or `FALSE`
    /// with `reads_booleans`: those are stored as 1 and 0.
    pub(super) fn numbers(self, reads_booleans: bool) -> Option<&'c [u64]> {
        let is_number = |kind: u8| kind == KIND_NUMBER || (reads_booleans && kind == KIND_BOOL);
        let mut cells = self.kinds.iter().zip(self.payloads);
        cells
            .all(|(&kind, &payload)| is_number(kind) && f64::from_bits(payload).is_finite())
            .then_some(self.payloads)
    }

    /// The text that `payload` stands for, without a copy.
    pub(in crate::eval) fn text(self, payload: u64) -> Option<&'c str> {
        match self.texts {
            Texts::Workbook(texts) => string_from_pool_ref(texts, payload_str_id(payload)),
            Texts::Own(texts) => texts
                .get(usize_from_u32(payload_str_id(payload)))
                .map(|text| &**text),
        }
    }
}

/// The rows of one column in a block.
#[derive(Clone, Copy)]
pub(in crate::eval) enum ColumnRows<'c> {
    Each(ValueSlice<'c>),
    Same(&'c Value),
}

impl ColumnRows<'_> {
    pub(in crate::eval) const EMPTY: Self = Self::Same(&Value::Blank);

    #[inline]
    pub(in crate::eval) fn value(self, row: usize) -> Value {
        match self {
            Self::Each(values) => values.value(row),
            Self::Same(value) => value.clone(),
        }
    }
}

/// Calculated values of one column.
#[derive(Clone, Default)]
pub(in crate::eval) struct ColumnValues {
    kinds: Vec<u8>,
    payloads: Vec<u64>,
    texts: Vec<Rc<str>>,
}

impl ColumnValues {
    pub(in crate::eval) fn with_capacity(rows: usize) -> Self {
        Self {
            kinds: Vec::with_capacity(rows),
            payloads: Vec::with_capacity(rows),
            texts: Vec::new(),
        }
    }

    /// The first `count` of `rows`, copied.
    pub(in crate::eval) fn copied(rows: ColumnRows<'_>, count: usize) -> Self {
        // A text's id belongs to the list that it comes from.
        let has_text = |kinds: &[u8]| kinds.contains(&KIND_STRING);
        match rows {
            ColumnRows::Each(values) if !has_text(values.kinds) => Self {
                kinds: values.kinds[..count].to_vec(),
                payloads: values.payloads[..count].to_vec(),
                texts: Vec::new(),
            },
            ColumnRows::Each(_) | ColumnRows::Same(_) => {
                (0..count).map(|row| rows.value(row)).collect()
            }
        }
    }

    pub(super) const fn len(&self) -> usize {
        self.kinds.len()
    }

    #[inline]
    pub(in crate::eval) fn push(&mut self, value: Value) {
        if let Value::Number(number) = value {
            self.kinds.push(KIND_NUMBER);
            self.payloads.push(encode_num(number));
        } else {
            self.push_other(value);
        }
    }

    /// Out of line, as [`ValueSlice::other_value`].
    #[inline(never)]
    fn push_other(&mut self, value: Value) {
        let (kind, payload) = match value {
            Value::Number(number) => (KIND_NUMBER, encode_num(number)),
            Value::Bool(is_true) => (KIND_BOOL, encode_num(f64::from(u8::from(is_true)))),
            Value::Blank => (KIND_EMPTY, 0),
            Value::Error(error) => (KIND_ERROR, u64::from(u32_from_usize(error.slot()))),
            Value::Text(text) => (KIND_STRING, encode_str_id(self.id_of(text))),
        };
        self.kinds.push(kind);
        self.payloads.push(payload);
    }

    /// The id of `text`, which joins the list unless it is the last one there:
    /// `IF(A:A=5,B:B,"")` gives one text again and again.
    fn id_of(&mut self, text: Rc<str>) -> u32 {
        let is_again = |last: &Rc<str>| Rc::ptr_eq(last, &text);
        if !self.texts.last().is_some_and(is_again) {
            self.texts.push(text);
        }
        u32_from_usize(self.texts.len() - 1)
    }

    /// Adds the value of `column` at `row`.
    #[inline]
    pub(super) fn push_from(&mut self, column: &Column, row: usize) {
        match column {
            Column::Each(held) if held.kinds[row] != KIND_STRING => {
                self.kinds.push(held.kinds[row]);
                self.payloads.push(held.payloads[row]);
            }
            Column::Each(_) | Column::Same(_) => self.push(column.value(row)),
        }
    }

    pub(in crate::eval) fn slice(&self, first: usize, count: usize) -> ValueSlice<'_> {
        let rows = first..first + count;
        ValueSlice {
            kinds: &self.kinds[rows.clone()],
            payloads: &self.payloads[rows],
            texts: Texts::Own(&self.texts),
            has_only_numbers: false,
        }
    }

    /// Adds `count` rows of `added`, from its row `first` on.
    pub(super) fn extend_from(&mut self, added: ColumnRows<'_>, count: usize) {
        if let ColumnRows::Each(values) = added {
            // Without texts, whose ids belong to one list, the lists are copied.
            if matches!(values.texts, Texts::Own([])) {
                self.kinds.extend_from_slice(values.kinds);
                self.payloads.extend_from_slice(values.payloads);
                return;
            }
        }

        (0..count).for_each(|row| self.push(added.value(row)));
    }
}

impl FromIterator<Value> for ColumnValues {
    fn from_iter<I: IntoIterator<Item = Value>>(values: I) -> Self {
        let rows = values.into_iter();
        let mut column = Self::with_capacity(rows.size_hint().0);
        rows.for_each(|value| column.push(value));
        column
    }
}

/// One column of a calculated block.
#[derive(Clone)]
pub(super) enum Column {
    Each(ColumnValues),
    /// The same value in every row.
    Same(Value),
}

impl Column {
    #[inline]
    pub(super) fn value(&self, row: usize) -> Value {
        match self {
            Self::Each(values) => values.slice(0, values.len()).value(row),
            Self::Same(value) => value.clone(),
        }
    }

    /// How many values are written out.
    pub(super) const fn len(&self) -> usize {
        match self {
            Self::Each(values) => values.len(),
            Self::Same(_) => 0,
        }
    }
    pub(super) fn text_bytes(&self) -> usize {
        match self {
            Self::Each(values) => values.texts.iter().map(|text| text.len()).sum(),
            Self::Same(value) => text_length(value),
        }
    }

    pub(super) fn rows(&self, first: usize, count: usize) -> ColumnRows<'_> {
        match self {
            Self::Each(values) => ColumnRows::Each(values.slice(first, count)),
            Self::Same(value) => ColumnRows::Same(value),
        }
    }
}
