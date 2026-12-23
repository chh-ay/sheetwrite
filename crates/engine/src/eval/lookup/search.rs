//! Searches of a lookup list, and the index a pass keeps for a shared one.

use std::hash::Hasher;

use super::*;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::analysis::lookup_pattern_matches_family;
use crate::families::{self, Module};
use crate::sorting::{key_index, number_key, sort_u64};
use rustc_hash::FxHasher;
use sheetwrite_base::push_text_key;

/// A paged sheet's range as a search list: entry `i` is the cell
/// `first + i * step`, and the range is known to be loaded literal sources.
pub(super) struct PagedList<'a> {
    pub(super) cells: &'a CellStorage,
    pub(super) strings: &'a StringStorage,
    pub(super) first: usize,
    pub(super) step: usize,
    pub(super) len: usize,
    pub(super) written_len: usize,
}

impl SearchList for PagedList<'_> {
    fn len(&self) -> usize {
        self.len
    }

    fn written_len(&self) -> usize {
        self.written_len
    }

    fn entry(&self, position: usize) -> Entry<'_> {
        paged_entry(self.cells, self.strings, self.first + position * self.step)
    }
}

/// One entry of a paged list, out of line, so the paged copies of the
/// searches stay small.
#[inline(never)]
fn paged_entry<'s>(cells: &CellStorage, strings: &'s StringStorage, index: usize) -> Entry<'s> {
    let (kind, payload) = cells.source_at(index);
    Entry::literal(strings, kind, payload)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Occurrence {
    First,
    Last,
}

impl Occurrence {
    #[inline]
    pub(super) fn find(self, count: usize, mut test: impl FnMut(usize) -> bool) -> Option<usize> {
        match self {
            Self::First => (0..count).find(|&position| test(position)),
            Self::Last => (0..count).rev().find(|&position| test(position)),
        }
    }
}

/// The answer when no entry equals the key.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Fallback {
    Nothing,
    NextSmaller,
    NextLarger,
}

impl Fallback {
    /// How an entry that may answer instead compares to the key.
    const fn side(self) -> Option<Ordering> {
        match self {
            Self::Nothing => None,
            Self::NextSmaller => Some(Ordering::Less),
            Self::NextLarger => Some(Ordering::Greater),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    fn compare(self, left: Entry<'_>, right: Entry<'_>) -> Ordering {
        match self {
            Self::Ascending => compare(left, right),
            Self::Descending => compare(right, left),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Search {
    Scan(Fallback, Occurrence),
    /// MATCH 0, and VLOOKUP and HLOOKUP with FALSE, for a text: the first entry
    /// that differs only in case.
    SameLetters,
    /// A key that is not text matches exactly.
    Wildcard(Occurrence),
    /// XMATCH's and XLOOKUP's match mode 3, for a key that is text.
    Regex(Occurrence),
    /// XMATCH's and XLOOKUP's search modes 2 and -2.
    Binary(Fallback, SortOrder),
    /// MATCH 1, LOOKUP, and VLOOKUP and HLOOKUP with TRUE.
    LastNotAbove,
    /// MATCH -1.
    LastNotBelow,
}

impl Search {
    /// Only exact matches read `*`, `?` and `~` as a pattern.
    pub(super) fn exact_or_wildcard(key: &Value) -> Self {
        match key {
            Value::Text(text) if text.contains(['*', '?', '~']) => {
                Self::Wildcard(Occurrence::First)
            }
            Value::Text(_) => Self::SameLetters,
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
                Self::Scan(Fallback::Nothing, Occurrence::First)
            }
        }
    }

    pub(super) fn of_modes(
        match_mode: Option<Value>,
        search_mode: Option<Value>,
    ) -> FormulaResult<Self> {
        let code = |argument: Option<Value>, default: i32| {
            argument.map_or(Ok(default), |value| integer_arg(&value))
        };
        let match_code = code(match_mode, 0)?;
        let is_regex = match_code == 3;
        if is_regex && !families::is_resident(Module::Text) {
            return Err(FormulaError::Loading);
        }
        let fallback = match match_code {
            0 => Some(Fallback::Nothing),
            -1 => Some(Fallback::NextSmaller),
            1 => Some(Fallback::NextLarger),
            2 | 3 => None,
            _ => return Err(FormulaError::Value),
        };
        let scan = |occurrence| {
            fallback.map_or(
                if is_regex {
                    Self::Regex(occurrence)
                } else {
                    Self::Wildcard(occurrence)
                },
                |wanted| Self::Scan(wanted, occurrence),
            )
        };
        let binary = |order| {
            fallback
                .map(|wanted| Self::Binary(wanted, order))
                .ok_or(FormulaError::Value)
        };
        match code(search_mode, 1)? {
            1 => Ok(scan(Occurrence::First)),
            -1 => Ok(scan(Occurrence::Last)),
            2 => binary(SortOrder::Ascending),
            -2 => binary(SortOrder::Descending),
            _ => Err(FormulaError::Value),
        }
    }
}

#[derive(Default)]
pub(crate) struct SearchState {
    ascending: OnceCell<bool>,
    descending: OnceCell<bool>,
    /// The length up to the last entry that isn't empty.
    filled_len: OnceCell<usize>,
    /// For the equality of `=`.
    pub(super) equal: OnceCell<HashIndex>,
    /// For texts that differ only in case.
    pub(super) letters: OnceCell<HashIndex>,
}

impl SearchState {
    fn filled_len<L: SearchList>(&self, list: &L) -> usize {
        *self.filled_len.get_or_init(|| {
            (0..list.len())
                .rev()
                .find(|&position| !matches!(list.entry(position), Entry::Blank))
                .map_or(0, |last| last + 1)
        })
    }

    fn is_sorted<L: SearchList>(&self, list: &L, order: SortOrder) -> bool {
        let known = match order {
            SortOrder::Ascending => &self.ascending,
            SortOrder::Descending => &self.descending,
        };
        *known.get_or_init(|| {
            (1..list.len()).all(|position| {
                order
                    .compare(list.entry(position - 1), list.entry(position))
                    .is_le()
            })
        })
    }
}

/// `shared` is set for a list that several formulas read: only there do the
/// order check and the index pay off. `pattern` is the key of a
/// [`Search::Regex`] when it is text.
pub(super) fn find_match<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    search: Search,
    shared: Option<&SearchState>,
    pattern: Option<&mut LookupPattern>,
) -> FormulaResult<Option<usize>> {
    let sorted = |order| shared.is_some_and(|state| state.is_sorted(list, order));
    Ok(match search {
        Search::Wildcard(occurrence) => match key {
            Entry::Text(pattern) => return wildcard_scan(list, pattern, occurrence),
            Entry::Blank | Entry::Number(_) | Entry::Bool(_) | Entry::Error(_) => {
                scan(list, key, (Fallback::Nothing, occurrence), shared)
            }
        },
        Search::Regex(occurrence) => {
            pattern.and_then(|program| pattern_scan(list, program, occurrence))
        }
        Search::Scan(fallback, occurrence) => scan(list, key, (fallback, occurrence), shared),
        Search::SameLetters => first_with_same_letters(list, key, shared),
        Search::Binary(fallback, order) => binary_search(list, key, fallback, order),
        Search::LastNotAbove => {
            let walk_limit = if shared.is_some() {
                SHORT_WALK
            } else {
                usize::MAX
            };
            match last_not_above(list, key, list.len(), walk_limit) {
                Ok(found) => found,
                Err(LongWalk) if sorted(SortOrder::Ascending) => {
                    let above = partition_point(list, |entry| compare(entry, key).is_le());
                    above
                        .checked_sub(1)
                        .filter(|&last| list.entry(last).same_type(key))
                }
                Err(LongWalk) => {
                    let filled_len =
                        shared.map_or_else(|| list.len(), |state| state.filled_len(list));
                    last_not_above(list, key, filled_len, usize::MAX).unwrap_or(None)
                }
            }
        }
        Search::LastNotBelow if sorted(SortOrder::Descending) => {
            let start = partition_point(list, |entry| compare(entry, key).is_gt());
            if start < list.len() && compare(list.entry(start), key).is_eq() {
                Some(start)
            } else {
                start
                    .checked_sub(1)
                    .filter(|&last| list.entry(last).same_type(key))
            }
        }
        Search::LastNotBelow => last_not_below(list, key),
    })
}

/// Every entry that passes `leads` must come before every one that fails it.
fn partition_point<L: SearchList>(list: &L, leads: impl Fn(Entry<'_>) -> bool) -> usize {
    let (mut low, mut high) = (0, list.len());
    while low < high {
        let middle = low + (high - low).div_euclid(2);
        if leads(list.entry(middle)) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// The entry that equals `key`, or the nearest one on the side of `fallback`.
///
/// The empty cells past the stored entries are equal to each other, so one of
/// them stands for all: the first or the last, as `occurrence` asks.
fn scan<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    (fallback, occurrence): (Fallback, Occurrence),
    shared: Option<&SearchState>,
) -> Option<usize> {
    let stored = scan_stored(list, key, (fallback, occurrence), shared);
    if list.len() == list.written_len() {
        return stored;
    }

    let side = compare(Entry::Blank, key);
    if !side.is_eq() && fallback.side() != Some(side) {
        return stored;
    }

    let empty = match occurrence {
        Occurrence::First => list.len(),
        Occurrence::Last => list.written_len() - 1,
    };
    let takes_empty = stored.is_none_or(|position| {
        let distance = compare(Entry::Blank, list.entry(position));
        if distance.is_eq() {
            occurrence == Occurrence::Last
        } else {
            side.is_eq() || distance == side.reverse()
        }
    });
    if takes_empty {
        Some(empty)
    } else {
        stored
    }
}

fn scan_stored<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    (fallback, occurrence): (Fallback, Occurrence),
    shared: Option<&SearchState>,
) -> Option<usize> {
    let equal = match (shared, key) {
        (Some(state), _) if state.is_sorted(list, SortOrder::Ascending) => {
            return sorted_scan(list, key, fallback, occurrence);
        }
        (Some(state), _) => {
            let mut candidates = state
                .equal
                .get_or_init(|| HashIndex::build(list, equality_hash))
                .candidates(equality_hash(key, &mut Vec::new()));
            let is_equal = |position: &usize| compare(list.entry(*position), key).is_eq();
            match occurrence {
                Occurrence::First => candidates.find(is_equal),
                Occurrence::Last => candidates.rfind(is_equal),
            }
        }
        (None, Entry::Number(number)) => list.find_number(number, occurrence),
        (None, _) => occurrence.find(list.len(), |position| {
            compare(list.entry(position), key).is_eq()
        }),
    };

    equal.or_else(|| nearest(list, key, fallback, occurrence))
}

/// The list's order is no help here: it calls "straße" and "strasse" equal,
/// and a few letters unequal to their own small form.
fn first_with_same_letters<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    shared: Option<&SearchState>,
) -> Option<usize> {
    let Entry::Text(wanted) = key else {
        return None;
    };
    let is_same = |position: &usize| matches!(list.entry(*position), Entry::Text(text) if differ_only_in_case(text, wanted));
    match shared {
        Some(state) => state
            .letters
            .get_or_init(|| HashIndex::build(list, letters_hash))
            .candidates(letters_hash(key, &mut Vec::new()))
            .find(is_same),
        None => (0..list.len()).find(is_same),
    }
}

/// The entries of an ascending list that equal `wanted`.
fn equal_run<L: SearchList>(list: &L, wanted: Entry<'_>) -> Range<usize> {
    let start = partition_point(list, |entry| compare(entry, wanted).is_lt());
    let end = partition_point(list, |entry| compare(entry, wanted).is_le());
    start..end
}

fn sorted_scan<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    fallback: Fallback,
    occurrence: Occurrence,
) -> Option<usize> {
    let mut found = equal_run(list, key);
    if found.is_empty() {
        let nearest = match fallback {
            Fallback::Nothing => return None,
            Fallback::NextSmaller => found.start.checked_sub(1)?,
            Fallback::NextLarger => Some(found.end).filter(|&next| next < list.len())?,
        };
        found = equal_run(list, list.entry(nearest));
    }
    Some(match occurrence {
        Occurrence::First => found.start,
        Occurrence::Last => found.end - 1,
    })
}

fn nearest<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    fallback: Fallback,
    occurrence: Occurrence,
) -> Option<usize> {
    let side = fallback.side()?;
    let mut best: Option<usize> = None;
    for position in 0..list.len() {
        let candidate = list.entry(position);
        if compare(candidate, key) != side {
            continue;
        }
        let replaces = best.is_none_or(|current| {
            let distance = compare(candidate, list.entry(current));
            distance == side.reverse() || (distance.is_eq() && occurrence == Occurrence::Last)
        });
        if replaces {
            best = Some(position);
        }
    }
    best
}

fn wildcard_scan<L: SearchList>(
    list: &L,
    pattern_text: &str,
    occurrence: Occurrence,
) -> FormulaResult<Option<usize>> {
    let pattern = WildcardPattern::new(pattern_text)?;
    Ok(occurrence.find(
        list.len(),
        |position| matches!(list.entry(position), Entry::Text(text) if pattern.matches_text(text)),
    ))
}

fn pattern_scan<L: SearchList>(
    list: &L,
    pattern: &mut LookupPattern,
    occurrence: Occurrence,
) -> Option<usize> {
    occurrence.find(
        list.len(),
        |position| matches!(list.entry(position), Entry::Text(text) if lookup_pattern_matches_family(pattern, text)),
    )
}

/// The entry at a position of the written list, empty past the stored ones.
fn written_entry<L: SearchList>(list: &L, position: usize) -> Entry<'_> {
    if position < list.len() {
        list.entry(position)
    } else {
        Entry::Blank
    }
}

/// Excel's halving steps, which also decide the answer in an unsorted list.
/// They count the empty cells at the end of the range.
fn binary_search<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    fallback: Fallback,
    order: SortOrder,
) -> Option<usize> {
    let mut found = None;
    let (mut start, mut end) = (0, list.written_len());
    while start < end {
        let middle = start + (end - start - 1).div_euclid(2);
        let ordering = order.compare(written_entry(list, middle), key);
        if ordering.is_eq() {
            found = Some(middle);
        }
        let continues_after = match order {
            SortOrder::Ascending => ordering.is_lt(),
            SortOrder::Descending => ordering.is_le(),
        };
        if continues_after {
            start = middle + 1;
        } else {
            end = middle;
        }
    }
    let before = start.checked_sub(1);
    let after = Some(start).filter(|&next| next < list.written_len());
    found.or(match (fallback, order) {
        (Fallback::Nothing, _) => None,
        (Fallback::NextSmaller, SortOrder::Ascending)
        | (Fallback::NextLarger, SortOrder::Descending) => before,
        (Fallback::NextLarger, SortOrder::Ascending)
        | (Fallback::NextSmaller, SortOrder::Descending) => after,
    })
}

/// Entries that a search of a shared list walks one by one before it asks
/// whether the list is sorted. That check reads the whole list, which costs a
/// short list more than all its searches.
const SHORT_WALK: usize = 32;

/// A search met more entries to walk one by one than its limit.
struct LongWalk;

/// Halves over the entries of the key's type only, so `LOOKUP(2,1/(A1:A9="x"),…)`
/// skips the errors. Every entry from `filled_len` on is empty.
fn last_not_above<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    filled_len: usize,
    walk_limit: usize,
) -> Result<Option<usize>, LongWalk> {
    let mut found = None;
    let (mut start, mut end) = (0, list.written_len());
    while start < end {
        let middle = start + (end - start - 1).div_euclid(2);
        let filled_end = end.min(filled_len);
        let same_type = |position: &usize| list.entry(*position).same_type(key);
        let walk_end = filled_end.min(middle.saturating_add(walk_limit));
        let Some(probe) = (middle..walk_end).find(same_type) else {
            if walk_end < filled_end {
                return Err(LongWalk);
            }

            end = middle;
            continue;
        };

        match compare(list.entry(probe), key) {
            Ordering::Less => {
                found = Some(probe);
                start = probe + 1;
            }
            Ordering::Greater => end = probe,
            Ordering::Equal => return last_of_run(list, probe, key, walk_limit).map(Some),
        }
    }

    Ok(found)
}

/// The last of the entries equal to `key` that follow each other from `first`.
fn last_of_run<L: SearchList>(
    list: &L,
    first: usize,
    key: Entry<'_>,
    walk_limit: usize,
) -> Result<usize, LongWalk> {
    let walk_end = list.len().min(first.saturating_add(walk_limit));
    let last = (first + 1..walk_end)
        .take_while(|&position| compare(list.entry(position), key).is_eq())
        .last()
        .unwrap_or(first);

    if last + 1 == walk_end && walk_end < list.len() {
        return Err(LongWalk);
    }

    Ok(last)
}

/// Excel scans here and does not halve.
fn last_not_below<L: SearchList>(list: &L, key: Entry<'_>) -> Option<usize> {
    let mut found = None;
    for position in 0..list.len() {
        let entry = list.entry(position);
        if !entry.same_type(key) {
            continue;
        }
        match compare(entry, key) {
            Ordering::Greater => found = Some(position),
            Ordering::Equal => return Some(position),
            Ordering::Less => break,
        }
    }
    found
}

#[inline(never)]
pub(super) fn find_stored_number(
    RawCells { kinds, payloads }: RawCells<'_>,
    step: usize,
    key: f64,
    occurrence: Occurrence,
) -> Option<usize> {
    occurrence.find(kinds.len().div_ceil(step), |position| {
        let index = position * step;
        kinds[index] == KIND_NUMBER && payload_num(payloads[index]) == key
    })
}

#[cfg(test)]
thread_local! {
    /// The entries put into indexes, so tests can limit them.
    pub(in crate::eval) static ENTRIES_INDEXED: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// The hash of an entry that lookups can find, the same for all entries that
/// `=` calls equal. `text_key` is room for the key of a text.
fn equality_hash(entry: Entry<'_>, text_key: &mut Vec<u8>) -> Option<u64> {
    let mut hasher = FxHasher::default();
    // Without its type, a blank, 0 and FALSE would share one hash, and a search
    // for 0 would read every blank of the list. The type is never 0, because
    // this hasher ignores zeros at the start.
    hasher.write_u8(entry.rank() + 1);
    match entry {
        Entry::Error(_) => return None,
        Entry::Blank => {}
        Entry::Number(number) => hasher.write_u64(number_key(number)),
        Entry::Bool(value) => hasher.write_u8(u8::from(value)),
        Entry::Text(text) => {
            text_key.clear();
            push_text_key(text, text_key);
            hasher.write(text_key);
        }
    }
    Some(hasher.finish())
}

/// The hash of a text, the same for all texts that differ only in case.
fn letters_hash(entry: Entry<'_>, _: &mut Vec<u8>) -> Option<u64> {
    match entry {
        Entry::Text(text) => Some(case_hash(text)),
        Entry::Blank | Entry::Number(_) | Entry::Bool(_) | Entry::Error(_) => None,
    }
}

/// The positions of a list's entries, sorted by the low half of each entry's
/// hash, which stands above the position in one integer.
pub(super) struct HashIndex {
    entries: Vec<u64>,
}

impl HashIndex {
    /// `hash` runs for every entry, so it is generic and can be inlined.
    fn build<L: SearchList>(
        list: &L,
        hash: impl Fn(Entry<'_>, &mut Vec<u8>) -> Option<u64>,
    ) -> Self {
        let mut text_key = Vec::new();
        let mut entries = Vec::with_capacity(list.len());
        for position in 0..list.len() {
            if let Some(entry_hash) = hash(list.entry(position), &mut text_key) {
                entries.push(entry_hash << u32::BITS | u64::from(u32_from_usize(position)));
            }
        }
        sort_u64(&mut entries);
        #[cfg(test)]
        ENTRIES_INDEXED.with(|count| count.set(count.get() + entries.len()));
        Self { entries }
    }

    /// The positions of the entries with this hash, in list order. Rarely, one
    /// of them is another entry.
    fn candidates(&self, hash: Option<u64>) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let found = hash.map_or(&[][..], |wanted| {
            let first = wanted << u32::BITS;
            let last = first | u64::from(u32::MAX);
            let start = self.entries.partition_point(|&entry| entry < first);
            let end = self.entries.partition_point(|&entry| entry <= last);
            &self.entries[start..end]
        });

        found
            .iter()
            .map(|&entry| usize_from_u32(key_index(u128::from(entry))))
    }

    pub(super) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<u64>(self.entries.len(), self.entries.capacity());
    }
}
