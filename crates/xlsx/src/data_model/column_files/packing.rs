//! Packs the columns of a new data model as Excel stores them ([MS-XLDM] 2.3, 2.4 and 2.7).

use std::borrow::Cow;
use std::rc::Rc;

use sheetwrite_base::compare_texts;
use sheetwrite_base::number_conversion::{
    f64_from_i64, u32_from_usize, u64_from_usize, usize_from_u32,
};
use sheetwrite_document::{PackedColumn, PackedValues, StoredColumnType};

use super::{HANDLE_BYTES, LONGS, NO_HASH_TABLE, PACKED_RUN, PAGE_BEGIN, PAGE_END, REALS, TEXTS};
use crate::data_model::table_store::classes as class;

pub(in crate::data_model) const BLANK_ID: i32 = 2;
pub(in crate::data_model) const SEGMENT_ROWS: usize = 1_048_576;
/// Excel reserves so many words for the runs of a segment.
const RUN_WORDS: usize = 16;
const BIT_WIDTHS: [u32; 14] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 16, 21, 32];

/// A column with a dictionary of only the values that it has.
#[derive(Debug)]
pub(in crate::data_model) struct NewColumn<'c> {
    pub(in crate::data_model) ids: Cow<'c, [i32]>,
    pub(in crate::data_model) values: NewValues<'c>,
    pub(in crate::data_model) has_blanks: bool,
    /// The ids in the order of their values, a blank first.
    pub(in crate::data_model) in_order: Vec<i32>,
}

#[derive(Debug)]
pub(in crate::data_model) enum NewValues<'c> {
    Texts(&'c [Rc<str>]),
    /// Whole numbers, units of currency, and 0 or 1 for FALSE and TRUE.
    Longs(Cow<'c, [i64]>),
    Reals(Cow<'c, [f64]>),
}

/// Up to [`SEGMENT_ROWS`] rows of a column, as its table describes them.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::data_model) struct NewSegment {
    pub(in crate::data_model) row_count: usize,
    pub(in crate::data_model) bits_per_row: u32,
    /// What a packed 0 stands for.
    pub(in crate::data_model) first_id: i32,
    pub(in crate::data_model) highest_id: i32,
    /// [`PackedColumn::FIRST_ID`] if all rows are blank.
    pub(in crate::data_model) lowest_value_id: i32,
    pub(in crate::data_model) has_blanks: bool,
}

impl<'c> NewColumn<'c> {
    pub(in crate::data_model) fn new(column: &'c PackedColumn) -> Self {
        let mut ids = Cow::Borrowed(column.ids());
        let units = column.column_type().units();
        let numbers = match column.values() {
            PackedValues::Texts(texts) => {
                return Self::with_values(ids, NewValues::Texts(texts));
            }
            // A column of blanks has no values that say its type.
            PackedValues::Numbers(_) if column.column_type() == StoredColumnType::Text => {
                return Self::with_values(ids, NewValues::Texts(&[]));
            }
            PackedValues::Numbers(numbers) => Cow::Borrowed(&**numbers),
            PackedValues::Longs {
                numbers,
                units: own,
            } => {
                if units == Some(*own) {
                    return Self::with_values(ids, NewValues::Longs(Cow::Borrowed(numbers)));
                }
                let number = |long: &i64| f64_from_i64(*long) / f64::from(*own);
                Cow::Owned(numbers.iter().map(number).collect())
            }
            PackedValues::Scaled { base, magnitude } => {
                let used = used_ids(&ids);
                ids = Cow::Owned(renumbered(&ids, &used));
                let longs = used.iter().map(|id| i64::from(*id) + base);
                if units.is_some_and(|own| f64::from(own).total_cmp(magnitude).is_eq()) {
                    return Self::with_values(ids, NewValues::Longs(longs.collect()));
                }
                Cow::Owned(longs.map(|long| f64_from_i64(long) / magnitude).collect())
            }
        };

        let values = match units {
            Some(own) => {
                let long = |number: &f64| whole((number * f64::from(own)).round());
                NewValues::Longs(numbers.iter().map(long).collect())
            }
            None => NewValues::Reals(numbers),
        };
        Self::with_values(ids, values)
    }

    fn with_values(ids: Cow<'c, [i32]>, values: NewValues<'c>) -> Self {
        let has_blanks = ids.iter().any(|id| *id < PackedColumn::FIRST_ID);
        let mut in_order = Vec::with_capacity(values.count() + 1);
        in_order.extend(has_blanks.then_some(BLANK_ID));
        let mut by_value: Vec<usize> = (0..values.count()).collect();
        match &values {
            NewValues::Texts(texts) => {
                by_value.sort_by(|one, other| compare_texts(&texts[*one], &texts[*other]));
            }
            NewValues::Longs(numbers) => by_value.sort_by_key(|place| numbers[*place]),
            NewValues::Reals(numbers) => {
                by_value.sort_by(|one, other| numbers[*one].total_cmp(&numbers[*other]));
            }
        }
        in_order.extend(by_value.into_iter().map(id_of));

        Self {
            ids,
            values,
            has_blanks,
            in_order,
        }
    }

    /// Also counts the ids below the first value.
    pub(in crate::data_model) fn id_count(&self) -> usize {
        self.values.count() + index_of(PackedColumn::FIRST_ID)
    }

    /// The place of each id in the order of the values.
    pub(in crate::data_model) fn places(&self) -> Vec<i32> {
        let mut places = vec![0; self.id_count()];
        for (place, id) in (0..).zip(&self.in_order) {
            places[index_of(*id)] = place;
        }
        places
    }
}

impl NewValues<'_> {
    pub(in crate::data_model) fn count(&self) -> usize {
        match self {
            Self::Texts(texts) => texts.len(),
            Self::Longs(numbers) => numbers.len(),
            Self::Reals(numbers) => numbers.len(),
        }
    }

    /// The number of its kind in a dictionary, and in the store of its table.
    pub(in crate::data_model) const fn dictionary_number(&self) -> i32 {
        match self {
            Self::Longs(_) => LONGS,
            Self::Reals(_) => REALS,
            Self::Texts(_) => TEXTS,
        }
    }

    pub(in crate::data_model) fn dictionary_class(&self) -> String {
        let values = match self {
            Self::Longs(_) => "XM_Long",
            Self::Reals(_) => "XM_Real",
            Self::Texts(_) => "XM_String",
        };
        format!("{}<{values}>", class::DICTIONARY)
    }

    pub(in crate::data_model) fn fit_in_32_bits(&self) -> bool {
        match self {
            Self::Longs(numbers) => numbers.iter().all(|number| i32::try_from(*number).is_ok()),
            Self::Texts(_) | Self::Reals(_) => false,
        }
    }
}

fn used_ids(ids: &[i32]) -> Vec<i32> {
    let values = ids.iter().copied();
    let mut used: Vec<i32> = values.filter(|id| *id >= PackedColumn::FIRST_ID).collect();
    used.sort_unstable();
    used.dedup();
    used
}

fn renumbered(ids: &[i32], used: &[i32]) -> Vec<i32> {
    let new_id = |id: &i32| used.binary_search(id).map_or(BLANK_ID, id_of);
    ids.iter().map(new_id).collect()
}

/// The id of the value at `place`.
pub(in crate::data_model) fn id_of(place: usize) -> i32 {
    PackedColumn::FIRST_ID + u32_from_usize(place).cast_signed()
}

pub(in crate::data_model) const fn index_of(id: i32) -> usize {
    usize_from_u32(id.cast_unsigned())
}

/// The rows of a column, and what its table says of each segment.
#[derive(Debug)]
pub(in crate::data_model) struct PackedRows {
    pub(in crate::data_model) file: Vec<u8>,
    pub(in crate::data_model) segments: Vec<NewSegment>,
}

pub(in crate::data_model) fn packed_rows(ids: &[i32]) -> PackedRows {
    let mut file = Vec::new();
    let mut segments = Vec::new();
    for rows in segments_of(ids) {
        let lowest = rows.iter().copied().min().unwrap_or(BLANK_ID);
        let highest = rows.iter().copied().max().unwrap_or(BLANK_ID);
        let value_ids = rows.iter().copied().filter(|id| *id != BLANK_ID);
        let segment = NewSegment {
            row_count: rows.len(),
            bits_per_row: bits_for(lowest.abs_diff(highest)),
            first_id: lowest,
            highest_id: highest,
            lowest_value_id: value_ids.min().unwrap_or(PackedColumn::FIRST_ID),
            has_blanks: rows.contains(&BLANK_ID),
        };

        push_runs(&mut file, rows.len());
        push_packed(&mut file, rows, segment.first_id, segment.bits_per_row);
        segments.push(segment);
    }
    PackedRows { file, segments }
}

/// The rows of the column that counts them. The file has only their number.
pub(in crate::data_model) fn row_numbers_file(row_count: usize) -> Vec<u8> {
    let mut file = Vec::new();
    for rows in segment_sizes(row_count) {
        push_runs(&mut file, rows);
        push_i64(&mut file, 0);
    }
    file
}

/// Excel cuts all columns of a table after the same rows. A table without rows has one segment.
pub(in crate::data_model) fn segment_sizes(row_count: usize) -> Vec<usize> {
    let whole = row_count.div_euclid(SEGMENT_ROWS);
    let rest = row_count - whole * SEGMENT_ROWS;
    let mut sizes = vec![SEGMENT_ROWS; whole];
    if rest > 0 || whole == 0 {
        sizes.push(rest);
    }
    sizes
}

fn segments_of(ids: &[i32]) -> impl Iterator<Item = &[i32]> {
    let mut rest = ids;
    segment_sizes(ids.len()).into_iter().map(move |size| {
        let (segment, after) = rest.split_at(size);
        rest = after;
        segment
    })
}

fn bits_for(range: u32) -> u32 {
    let enough = |bits: &u32| u64::from(range) < 1_u64 << bits;
    BIT_WIDTHS.into_iter().find(enough).unwrap_or(u32::BITS)
}

/// One run, which says that all rows are packed. Excel doesn't need more.
fn push_runs(file: &mut Vec<u8>, row_count: usize) {
    push_size(file, RUN_WORDS);
    let end = file.len() + RUN_WORDS * size_of::<u64>();
    push_i32(file, PACKED_RUN);
    push_i32(file, u32_from_usize(row_count).cast_signed());
    file.resize(end, 0);
}

/// Each value less `first`, from the low bits of a word up. No value lies across two words, and
/// Excel has one word more than it fills.
fn push_packed(file: &mut Vec<u8>, values: &[i32], first: i32, bits: u32) {
    let per_word = 64_usize.div_euclid(usize_from_u32(bits));
    let word_count = values.len().div_euclid(per_word) + 1;
    push_i64(file, u64_from_usize(word_count).cast_signed());

    let end = file.len() + word_count * size_of::<u64>();
    file.reserve_exact(end - file.len());
    for rows in values.chunks(per_word) {
        let mut word = 0;
        for (value, shift) in rows.iter().zip((0..).step_by(usize_from_u32(bits))) {
            word |= u64::from(value.wrapping_sub(first).cast_unsigned()) << shift;
        }
        file.extend_from_slice(&u64::to_le_bytes(word));
    }
    file.resize(end, 0);
}

fn push_i32(file: &mut Vec<u8>, value: i32) {
    file.extend_from_slice(&value.to_le_bytes());
}

fn push_i64(file: &mut Vec<u8>, value: i64) {
    file.extend_from_slice(&value.to_le_bytes());
}

fn push_size(file: &mut Vec<u8>, size: usize) {
    push_i64(file, u64_from_usize(size).cast_signed());
}

/// The order of a column's values, which pivots list them in: one record for each id, in segments
/// with a record for each value.
#[derive(Debug, Clone, Copy)]
pub(in crate::data_model) struct OrderLayout {
    pub(in crate::data_model) record_count: usize,
    pub(in crate::data_model) records_per_segment: usize,
}

impl OrderLayout {
    pub(in crate::data_model) fn of(column: &NewColumn<'_>) -> Self {
        Self {
            record_count: column.id_count(),
            records_per_segment: column.in_order.len().max(1),
        }
    }

    pub(in crate::data_model) fn segment_sizes(self) -> impl Iterator<Item = usize> {
        let starts = (0..self.record_count).step_by(self.records_per_segment);
        starts.map(move |start| self.records_per_segment.min(self.record_count - start))
    }

    fn file(self, records: &[i32]) -> Vec<u8> {
        let mut file = Vec::new();
        for segment in records.chunks(self.records_per_segment) {
            push_packed(&mut file, segment, 0, u32::BITS);
        }
        file
    }
}

/// The id at each place in the order; 0 past the last one.
pub(in crate::data_model) fn ids_by_place_file(column: &NewColumn<'_>) -> Vec<u8> {
    let mut records = column.in_order.clone();
    records.resize(column.id_count(), 0);
    OrderLayout::of(column).file(&records)
}

/// The place of each id. The unused id 1 has the number of places, as in Excel's files.
pub(in crate::data_model) fn places_by_id_file(column: &NewColumn<'_>) -> Vec<u8> {
    let mut records = column.places();
    records[1] = u32_from_usize(column.in_order.len()).cast_signed();
    OrderLayout::of(column).file(&records)
}

/// For each id of a foreign key, the row with this primary key, or -1. Also gives the bits that a
/// row takes.
pub(in crate::data_model) fn relationship_file(rows: &[i32]) -> (Vec<u8>, u32) {
    let highest = rows.iter().copied().max().unwrap_or(0).max(0);
    let bits = bits_for(highest.cast_unsigned() + 1);
    let mut file = Vec::new();
    push_packed(&mut file, rows, -1, bits);
    (file, bits)
}

/// `values` with nothing left out: 32 bits for each.
pub(in crate::data_model) fn members_file(values: &[i32], first: i32) -> Vec<u8> {
    let mut file = Vec::new();
    push_packed(&mut file, values, first, u32::BITS);
    file
}

const HASH_BIN_BYTES: i32 = 64;

pub(in crate::data_model) fn dictionary_file(values: &NewValues<'_>) -> Vec<u8> {
    let mut file = Vec::new();
    match values {
        NewValues::Texts(texts) => {
            push_dictionary_head(&mut file, values, 8);
            push_texts(&mut file, texts);
        }

        NewValues::Longs(numbers) => {
            let is_narrow = values.fit_in_32_bits();
            push_dictionary_head(&mut file, values, if is_narrow { 8 } else { 16 });
            push_size(&mut file, numbers.len());
            push_i32(&mut file, if is_narrow { 4 } else { 8 });
            for number in &**numbers {
                let bytes = number.to_le_bytes();
                file.extend_from_slice(if is_narrow { &bytes[..4] } else { &bytes });
            }
        }

        NewValues::Reals(numbers) => {
            push_dictionary_head(&mut file, values, 16);
            push_size(&mut file, numbers.len());
            push_i32(&mut file, 8);
            for number in &**numbers {
                file.extend_from_slice(&number.to_le_bytes());
            }
        }
    }
    file
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "the model's whole numbers are i64"
)]
const fn whole(number: f64) -> i64 {
    number as i64
}

fn push_dictionary_head(file: &mut Vec<u8>, values: &NewValues<'_>, entry_bytes: i32) {
    let is_text = matches!(values, NewValues::Texts(_));
    push_i32(file, values.dictionary_number());
    push_i32(file, if is_text { 1 } else { -1 });
    push_i32(file, entry_bytes);
    push_i32(file, HASH_BIN_BYTES);
    push_i32(file, (HASH_BIN_BYTES - 12).div_euclid(entry_bytes));
    push_i64(file, NO_HASH_TABLE);
}

fn push_texts(file: &mut Vec<u8>, texts: &[Rc<str>]) {
    // Each ends with a 0. A handle is the place of its first unit, and the page.
    let mut units = Vec::new();
    let mut handles = Vec::with_capacity(texts.len());
    let mut longest = 0;
    for text in texts {
        let start = units.len();
        handles.push(u64_from_usize(start));
        units.extend(text.encode_utf16());
        longest = longest.max(units.len() - start);
        units.push(0);
    }

    push_size(file, texts.len());
    // Excel calls the whole store compressed, also if none of its pages is.
    file.push(1);
    push_size(file, longest);
    push_i64(file, 1);

    // The only page: no mask, no blanks, its first handle, its texts, not compressed.
    push_i64(file, 0);
    file.push(0);
    push_i64(file, 0);
    push_size(file, texts.len());
    file.push(0);
    push_i32(file, PAGE_BEGIN.cast_signed());
    push_i64(file, 0);
    push_size(file, units.len());
    push_size(file, units.len() * size_of::<u16>());
    file.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
    push_i32(file, PAGE_END.cast_signed());

    push_size(file, texts.len());
    push_i32(file, HANDLE_BYTES);
    file.extend(handles.iter().flat_map(|handle| handle.to_le_bytes()));
}
