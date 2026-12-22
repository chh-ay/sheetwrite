//! Sort keys as Excel's sort compares them: the value class of each cell,
//! collated text ranks, custom list places, and the packed keys a
//! multi-column sort orders by.

use super::*;
use crate::convert::{u32_from_usize, u32_halves};

/// The value of a sort key cell, as Excel's sort compares it.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ComparableCell<'a> {
    Number(OrderedNumber),
    Bool(bool),
    /// A string of the pool and its id.
    Text {
        id: u32,
        text: &'a str,
    },
    Error,
    Empty,
}

impl<'a> ComparableCell<'a> {
    pub(crate) fn from_cell(
        sheet: &'a SheetData,
        strings: &'a StringStorage,
        index: usize,
        slots: &FormulaStore,
    ) -> Self {
        match sheet.cells.kind_at(index) {
            KIND_NUMBER => ComparableCell::Number(OrderedNumber(sheet.cells.num_at(index))),
            KIND_BOOL => ComparableCell::Bool(sheet.cells.num_at(index) != 0.0),
            KIND_FORMULA => match resolve_formula_cell(sheet, index, slots) {
                Some(FormulaShows::Error(_)) => ComparableCell::Error,
                Some(FormulaShows::Blank) | None => ComparableCell::Empty,
                Some(FormulaShows::Bool(value)) => ComparableCell::Bool(value),
                Some(FormulaShows::Text(id)) => Self::pool_text(strings, id).unwrap_or_else(|| {
                    ComparableCell::Number(OrderedNumber(sheet.cells.num_at(index)))
                }),
                Some(FormulaShows::Number(number)) => ComparableCell::Number(OrderedNumber(number)),
            },
            KIND_STRING => Self::pool_text(strings, sheet.cells.str_id_at(index))
                .unwrap_or(ComparableCell::Empty),
            KIND_ERROR => ComparableCell::Error,
            _ => ComparableCell::Empty,
        }
    }

    /// Text of pool string `id`, which keeps its id so that a sort collates
    /// each distinct string once.
    fn pool_text(strings: &'a StringStorage, id: u32) -> Option<Self> {
        string_from_pool_ref(strings, id).map(|text| Self::Text { id, text })
    }

    pub(super) fn from_run(
        sheet: &'a SheetData,
        strings: &'a StringStorage,
        run: &CellRun<'_>,
        index: usize,
        slots: &FormulaStore,
    ) -> Self {
        if sheet.cells.is_paged() {
            return Self::from_cell(sheet, strings, index, slots);
        }
        let (source_kind, source_payload) = run.source(index);
        // Spill owners install calculated output in these same dense slots.
        // Read the bounded run directly; ownership needs no per-row hash probe.
        let (kind, payload) = if source_kind == KIND_EMPTY {
            run.resolved(index)
        } else {
            (source_kind, source_payload)
        };
        match kind {
            KIND_NUMBER => Self::Number(OrderedNumber(f64::from_bits(payload))),
            KIND_BOOL => Self::Bool(payload_num(payload) != 0.0),
            KIND_STRING => Self::pool_text(strings, payload_str_id(payload)).unwrap_or(Self::Empty),
            KIND_FORMULA => {
                let Some(key) = key_for_index(sheet, index) else {
                    return Self::Empty;
                };
                if formula_error_at(sheet, key, slots).is_some() {
                    return Self::Error;
                }
                let (kind, payload) = run.resolved(index);
                match kind {
                    KIND_EMPTY => Self::Empty,
                    KIND_BOOL => Self::Bool(payload_num(payload) != 0.0),
                    KIND_STRING => Self::pool_text(strings, payload_str_id(payload))
                        .unwrap_or_else(|| Self::Number(OrderedNumber(payload_num(payload)))),
                    _ => Self::Number(OrderedNumber(payload_num(payload))),
                }
            }
            KIND_ERROR => Self::Error,
            _ => Self::Empty,
        }
    }
}

/// Classes of sort keys, in Excel's ascending order of value types. Text in
/// the key's custom list has the lowest class, because Excel puts
/// it before numbers ascending and, as the reverse, after errors descending.
/// Blank cells have the highest class because they sort last in both
/// directions.
const CLASS_LISTED: u8 = 0;
const CLASS_NUMBER: u8 = 1;
const CLASS_TEXT: u8 = 2;
const CLASS_BOOL: u8 = 3;
const CLASS_ERROR: u8 = 4;
const CLASS_EMPTY: u8 = 5;

/// A pool string whose custom list place is not looked up yet.
const PLACE_UNKNOWN: u32 = u32::MAX;
/// A pool string that matches no entry of the custom list.
const NOT_LISTED: u32 = u32::MAX - 1;

/// One sort key's custom list, as the Sort dialog's Order › Custom List…
/// sets it. Text equal to an entry, ignoring case, sorts by the entry's
/// place in the list; Excel matches whole entries only, so `Sunday` is not
/// `Sun`. Each distinct pool string is looked up once per sort call.
pub(crate) struct CustomList {
    /// The entries in lower case, in the list's order.
    folded_entries: Vec<String>,
    place_by_pool_id: Vec<u32>,
}

impl CustomList {
    pub(crate) fn new(entries: &[String]) -> Self {
        Self {
            folded_entries: entries.iter().map(|entry| entry.to_lowercase()).collect(),
            place_by_pool_id: Vec::new(),
        }
    }

    /// The place of pool string `id` in the list, or `None` when it matches
    /// no entry.
    fn place(&mut self, id: u32, text: &str) -> Option<u32> {
        let slot = usize_from_u32(id);
        if slot >= self.place_by_pool_id.len() {
            self.place_by_pool_id.resize(slot + 1, PLACE_UNKNOWN);
        }

        let mut place = self.place_by_pool_id[slot];
        if place == PLACE_UNKNOWN {
            let folded = text.to_lowercase();
            place = self
                .folded_entries
                .iter()
                .position(|entry| *entry == folded)
                .map_or(NOT_LISTED, u32_from_usize);
            self.place_by_pool_id[slot] = place;
        }
        (place != NOT_LISTED).then_some(place)
    }
}

/// The text key of one distinct string: its span in the arena.
#[derive(Clone, Copy)]
struct CollatedText {
    start: u32,
    end: u32,
}

/// Marks a pool id whose string is not collated yet.
const NOT_COLLATED: u32 = u32::MAX;

/// Sort keys of one sort call while its rows are read. Each key is a class
/// and a 64-bit value in flat arrays. Each distinct pool string is collated
/// once into one byte arena; a flat table indexed by pool id finds the key
/// of a string seen before. A text value holds the index of its string
/// until [`Self::rank`] replaces it by the string's rank.
pub(crate) struct SortKeyBuilder {
    classes: Vec<u8>,
    values: Vec<u64>,
    texts: Vec<CollatedText>,
    text_by_pool_id: Vec<u32>,
    arena: Vec<u8>,
}

impl SortKeyBuilder {
    pub(crate) fn with_capacity(rows: usize) -> Self {
        Self {
            classes: Vec::with_capacity(rows),
            values: Vec::with_capacity(rows),
            texts: Vec::new(),
            text_by_pool_id: Vec::new(),
            arena: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, cell: ComparableCell<'_>) {
        let (class, value) = match cell {
            ComparableCell::Number(number) => (CLASS_NUMBER, number.0.to_bits()),
            ComparableCell::Text { id, text } => (CLASS_TEXT, u64::from(self.collate(id, text))),
            ComparableCell::Bool(value) => (CLASS_BOOL, u64::from(value)),
            ComparableCell::Error => (CLASS_ERROR, 0),
            ComparableCell::Empty => (CLASS_EMPTY, 0),
        };

        self.classes.push(class);
        self.values.push(value);
    }

    /// [`Self::push`] for a key with a custom list: text in the list keeps
    /// its place there instead of a collation rank.
    pub(crate) fn push_listed(&mut self, cell: ComparableCell<'_>, list: &mut CustomList) {
        if let ComparableCell::Text { id, text } = cell {
            if let Some(place) = list.place(id, text) {
                self.classes.push(CLASS_LISTED);
                self.values.push(u64::from(place));
                return;
            }
        }
        self.push(cell);
    }

    /// The index of the collation key of pool string `id`, collated on its
    /// first use.
    fn collate(&mut self, id: u32, text: &str) -> u32 {
        let slot = id as usize;
        if slot >= self.text_by_pool_id.len() {
            self.text_by_pool_id.resize(slot + 1, NOT_COLLATED);
        }

        let known = self.text_by_pool_id[slot];
        if known != NOT_COLLATED {
            return known;
        }

        let start = self.arena.len() as u32;
        push_text_key(text, &mut self.arena);
        let index = self.texts.len() as u32;
        self.texts.push(CollatedText {
            start,
            end: self.arena.len() as u32,
        });
        self.text_by_pool_id[slot] = index;
        index
    }

    /// Sort the distinct strings once and give each its rank in collation
    /// order; equal keys get equal ranks. Rows then compare text by rank, so
    /// the row sort makes no byte comparison. The arena is dropped here.
    pub(crate) fn rank(mut self) -> SortKeys {
        let mut order: Vec<u32> = (0..self.texts.len() as u32).collect();
        sort_indices_by(&mut order, &mut |left, right| {
            self.collation_cmp(left, right)
        });

        let mut ranks = vec![0u32; self.texts.len()];
        let mut rank = 0u32;
        for (position, &text) in order.iter().enumerate() {
            if position > 0 && self.collation_cmp(order[position - 1], text) != Ordering::Equal {
                rank += 1;
            }
            ranks[text as usize] = rank;
        }

        for (class, value) in self.classes.iter().zip(self.values.iter_mut()) {
            if *class == CLASS_TEXT {
                *value = u64::from(ranks[*value as usize]);
            }
        }

        SortKeys {
            classes: self.classes,
            values: self.values,
        }
    }

    fn collation_cmp(&self, left: u32, right: u32) -> Ordering {
        let left_text = self.texts[left as usize];
        let right_text = self.texts[right as usize];
        let left_key = &self.arena[left_text.start as usize..left_text.end as usize];
        let right_key = &self.arena[right_text.start as usize..right_text.end as usize];
        left_key.cmp(right_key)
    }
}

/// The rank of each text in Excel's order, from 0; equal texts share one.
#[must_use]
pub fn text_ranks(texts: &[String]) -> Vec<u32> {
    let mut keys = SortKeyBuilder::with_capacity(texts.len());
    for (index, text) in texts.iter().enumerate() {
        let id = u32_from_usize(index);
        keys.push(ComparableCell::Text { id, text });
    }
    let ranks = keys.rank().values.into_iter();
    ranks.map(|rank| u32_halves(rank).1).collect()
}

/// Ranked sort keys of one sort call: a class and a value per key. A number
/// value holds its `f64` bits, text its collation rank, listed text its
/// place in the custom list, and a logical value 0 or 1.
pub(crate) struct SortKeys {
    classes: Vec<u8>,
    values: Vec<u64>,
}

impl SortKeys {
    /// Key `key` as an integer whose unsigned order is [`Self::compare`]'s
    /// order, shifted left 32 bits to leave room for a tie-break: the class
    /// above a value (a number's order-preserving bits, a text rank, a list
    /// place, 0 or 1 for a logical value, 0 for an error). Descending flips
    /// both, except for blank cells, which stay last. A NaN number (only
    /// `setNumber` can store one) sorts after every other number, where
    /// `compare` calls it equal to all of them.
    pub(crate) fn packed(&self, key: usize, ascending: bool) -> u128 {
        let class = self.classes[key];
        let value = match class {
            CLASS_NUMBER => number_order_bits(f64::from_bits(self.values[key])),
            CLASS_ERROR | CLASS_EMPTY => 0,
            _ => self.values[key],
        };
        let (directed_class, directed_value) = if ascending || class == CLASS_EMPTY {
            (class, value)
        } else {
            (CLASS_ERROR - class, !value)
        };
        (u128::from(directed_class) << 64 | u128::from(directed_value)) << 32
    }

    /// Whether none of `keys` is a number, so [`Self::packed_narrow`] can
    /// pack each of them: only a number's order needs all 64 bits of its
    /// value.
    pub(super) fn is_narrow(&self, keys: Range<usize>) -> bool {
        self.classes
            .get(keys)
            .is_some_and(|classes| !classes.contains(&CLASS_NUMBER))
    }

    /// [`Self::packed`] in 64 bits for a key that is not a number: the class
    /// above a 32-bit value (a text rank, a list place, 0 or 1 for a logical
    /// value, 0 for an error or a blank cell), shifted left
    /// [`NARROW_SLOT_BITS`] to leave room for the tie-break. Its unsigned
    /// order is that of [`Self::packed`].
    pub(super) fn packed_narrow(&self, key: usize, ascending: bool) -> u64 {
        let class = self.classes[key];
        // A text rank counts the distinct strings of one sort call and a
        // list place the entries of one list, so each fits.
        let value = match class {
            CLASS_ERROR | CLASS_EMPTY => 0,
            _ => self.values[key] as u32,
        };
        let (directed_class, directed_value) = if ascending || class == CLASS_EMPTY {
            (class, value)
        } else {
            (CLASS_ERROR - class, !value)
        };
        (u64::from(directed_class) << 32 | u64::from(directed_value)) << NARROW_SLOT_BITS
    }

    /// Excel's sort order of keys `left` and `right`: text in the key's
    /// custom list by its place there, numbers, text, `FALSE` before `TRUE`,
    /// then errors, which are all equal. A descending sort
    /// reverses this order, but blank cells are last in both directions.
    /// The sorts use [`Self::packed`]; tests check it against this.
    #[cfg(test)]
    pub(crate) fn compare(&self, left: usize, right: usize, ascending: bool) -> Ordering {
        let class_left = self.classes[left];
        let class_right = self.classes[right];
        if class_left == CLASS_EMPTY || class_right == CLASS_EMPTY {
            return class_left.cmp(&class_right);
        }

        let order = if class_left != class_right {
            class_left.cmp(&class_right)
        } else if class_left == CLASS_NUMBER {
            let left_number = f64::from_bits(self.values[left]);
            let right_number = f64::from_bits(self.values[right]);
            left_number
                .partial_cmp(&right_number)
                .unwrap_or(Ordering::Equal)
        } else {
            self.values[left].cmp(&self.values[right])
        };

        if ascending {
            order
        } else {
            order.reverse()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OrderedNumber(f64);

impl Eq for OrderedNumber {}

impl Ord for OrderedNumber {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.partial_cmp(&other.0).unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for OrderedNumber {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
