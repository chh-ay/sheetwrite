//! Searches of a lookup list, and the index a pass keeps for a shared one.

use super::*;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::analysis::lookup_pattern_matches_family;
use crate::families::{self, Module};
use crate::sorting::{key_index, number_key, sort_u64};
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
    pub(super) exact: OnceCell<ExactIndex>,
    pub(super) letters: OnceCell<LetterIndex>,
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

fn scan<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    (fallback, occurrence): (Fallback, Occurrence),
    shared: Option<&SearchState>,
) -> Option<usize> {
    let equal = match (shared, key) {
        (Some(state), _) if state.is_sorted(list, SortOrder::Ascending) => {
            return sorted_scan(list, key, fallback, occurrence);
        }
        (Some(state), _) => state
            .exact
            .get_or_init(|| ExactIndex::build(list))
            .find(key, occurrence),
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
            .get_or_init(|| LetterIndex::build(list))
            .candidates(wanted)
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
    let side = match fallback {
        Fallback::Nothing => return None,
        Fallback::NextSmaller => Ordering::Less,
        Fallback::NextLarger => Ordering::Greater,
    };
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

/// Excel's halving steps, which also decide the answer in an unsorted list.
fn binary_search<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    fallback: Fallback,
    order: SortOrder,
) -> Option<usize> {
    let mut found = None;
    let (mut start, mut end) = (0, list.len());
    while start < end {
        let middle = start + (end - start - 1).div_euclid(2);
        let ordering = order.compare(list.entry(middle), key);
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
    let after = Some(start).filter(|&next| next < list.len());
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

/// Exact-match classes: an entry equals a key of its own type only.
const CLASS_BLANK: u8 = 0;
const CLASS_NUMBER: u8 = 1;
const CLASS_TEXT: u8 = 2;
const CLASS_BOOL: u8 = 3;

/// One list position under its class and value. A number value is its bits
/// with `-0` as `0`, text the rank of its key, and a logical 0 or 1.
#[derive(Clone, Copy)]
struct IndexEntry {
    class: u8,
    value: u64,
    position: u32,
}

/// Every position sorted by class, value and position, so an equal run is
/// contiguous and its ends are its first and last position. Text is ranked
/// once by its text key, so the main sort compares integers only.
pub(super) struct ExactIndex {
    entries: Vec<IndexEntry>,
    /// The distinct text keys in rank order, end to end.
    text_bytes: Vec<u8>,
    /// The end of each rank's text in `text_bytes`.
    text_ends: Vec<u32>,
}

impl ExactIndex {
    fn build<L: SearchList>(list: &L) -> Self {
        let mut entries = Vec::with_capacity(list.len());
        // Text keys end to end, in list order, with their entries.
        let mut keys = Vec::new();
        let mut key_ends: Vec<u32> = Vec::new();
        let mut text_entries: Vec<u32> = Vec::new();
        for position in 0..list.len() {
            let (class, value) = match list.entry(position) {
                Entry::Error(_) => continue,
                Entry::Blank => (CLASS_BLANK, 0),
                Entry::Number(number) => (CLASS_NUMBER, number_key(number)),
                Entry::Text(text) => {
                    push_text_key(text, &mut keys);
                    key_ends.push(keys.len() as u32);
                    text_entries.push(entries.len() as u32);
                    (CLASS_TEXT, 0)
                }
                Entry::Bool(value) => (CLASS_BOOL, u64::from(value)),
            };
            entries.push(IndexEntry {
                class,
                value,
                position: position as u32,
            });
        }

        let text = |slot_id: u32| {
            let slot = slot_id as usize;
            let start = slot.checked_sub(1).map_or(0, |previous| key_ends[previous]);
            &keys[start as usize..key_ends[slot] as usize]
        };
        let mut order: Vec<u32> = (0..text_entries.len() as u32).collect();
        merge_sort(&mut order, &mut |left, right| text(left).cmp(text(right)));

        let mut text_bytes = Vec::new();
        let mut text_ends: Vec<u32> = Vec::new();
        for &slot in &order {
            let bytes = text(slot);
            let last_start = text_ends
                .len()
                .checked_sub(2)
                .map_or(0, |previous| text_ends[previous] as usize);
            if text_ends.is_empty() || &text_bytes[last_start..] != bytes {
                text_bytes.extend_from_slice(bytes);
                text_ends.push(text_bytes.len() as u32);
            }
            let entry = text_entries[slot as usize] as usize;
            entries[entry].value = (text_ends.len() - 1) as u64;
        }
        _ = (order, text_entries, key_ends);

        let mut order: Vec<u32> = (0..entries.len() as u32).collect();
        merge_sort(&mut order, &mut |left_index, right_index| {
            let (left, right) = (entries[left_index as usize], entries[right_index as usize]);
            (left.class, left.value).cmp(&(right.class, right.value))
        });
        let sorted_entries = order.iter().map(|&index| entries[index as usize]).collect();
        Self {
            entries: sorted_entries,
            text_bytes,
            text_ends,
        }
    }

    /// The rank of a text key, by binary search over the ranks.
    fn text_rank(&self, wanted: &[u8]) -> Option<usize> {
        let text = |rank: usize| {
            let start = rank
                .checked_sub(1)
                .map_or(0, |previous| self.text_ends[previous]);
            &self.text_bytes[start as usize..self.text_ends[rank] as usize]
        };
        let (mut low, mut high) = (0, self.text_ends.len());
        while low < high {
            let middle = low + (high - low).div_euclid(2);
            match text(middle).cmp(wanted) {
                Ordering::Less => low = middle + 1,
                Ordering::Greater => high = middle,
                Ordering::Equal => return Some(middle),
            }
        }
        None
    }

    fn find(&self, key: Entry<'_>, occurrence: Occurrence) -> Option<usize> {
        let run = self.equal_run(key);
        let found = match occurrence {
            Occurrence::First => run.first(),
            Occurrence::Last => run.last(),
        };
        found.map(|entry| usize_from_u32(entry.position))
    }

    /// The entries equal to `key`, by position.
    fn equal_run(&self, key: Entry<'_>) -> &[IndexEntry] {
        let wanted = match key {
            Entry::Blank => (CLASS_BLANK, 0),
            Entry::Number(number) => (CLASS_NUMBER, number_key(number)),
            Entry::Text(text) => {
                let mut text_key = Vec::with_capacity(text.len());
                push_text_key(text, &mut text_key);
                let Some(rank) = self.text_rank(&text_key) else {
                    return &[];
                };
                (CLASS_TEXT, rank as u64)
            }
            Entry::Bool(value) => (CLASS_BOOL, u64::from(value)),
            Entry::Error(_) => return &[],
        };
        let class_and_value = |entry: &IndexEntry| (entry.class, entry.value);
        let start = self
            .entries
            .partition_point(|entry| class_and_value(entry) < wanted);
        let rest = &self.entries[start..];
        &rest[..rest.partition_point(|entry| class_and_value(entry) == wanted)]
    }

    pub(super) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<IndexEntry>(self.entries.len(), self.entries.capacity());
        stats.add_vec::<u8>(self.text_bytes.len(), self.text_bytes.capacity());
        stats.add_vec::<u32>(self.text_ends.len(), self.text_ends.capacity());
    }
}

/// The position of every text, sorted by the low half of its [`case_hash`],
/// which stands above the position in one integer.
pub(super) struct LetterIndex {
    entries: Vec<u64>,
}

impl LetterIndex {
    fn build<L: SearchList>(list: &L) -> Self {
        let mut entries: Vec<u64> = (0..list.len())
            .filter_map(|position| match list.entry(position) {
                Entry::Text(text) => {
                    Some(case_hash(text) << u32::BITS | u64::from(u32_from_usize(position)))
                }
                Entry::Blank | Entry::Number(_) | Entry::Bool(_) | Entry::Error(_) => None,
            })
            .collect();
        sort_u64(&mut entries);
        Self { entries }
    }

    /// The positions whose text has the hash of `wanted`, in list order: those
    /// with the same letters and, rarely, another text.
    fn candidates(&self, wanted: &str) -> impl Iterator<Item = usize> + '_ {
        let first = case_hash(wanted) << u32::BITS;
        let last = first | u64::from(u32::MAX);
        let start = self.entries.partition_point(|&entry| entry < first);

        self.entries[start..]
            .iter()
            .take_while(move |&&entry| entry <= last)
            .map(|&entry| usize_from_u32(key_index(u128::from(entry))))
    }

    pub(super) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<u64>(self.entries.len(), self.entries.capacity());
    }
}

/// A stable bottom-up merge sort. One copy serves every comparator, so the
/// index adds no generic sort to the module.
fn merge_sort(items: &mut [u32], compare: &mut dyn FnMut(u32, u32) -> Ordering) {
    let count = items.len();
    let mut scratch = vec![0u32; count];
    let mut width = 1;
    while width < count {
        let mut start = 0;
        while start < count {
            let middle = (start + width).min(count);
            let end = (start + 2 * width).min(count);
            merge_runs(items, &mut scratch, (start, middle, end), compare);
            start = end;
        }
        items.copy_from_slice(&scratch);
        width *= 2;
    }
}

/// Merges the sorted runs `start..middle` and `middle..end` of `items` into
/// the same positions of `scratch`, the left run first among equal items.
#[inline]
fn merge_runs(
    items: &[u32],
    scratch: &mut [u32],
    (start, middle, end): (usize, usize, usize),
    compare: &mut dyn FnMut(u32, u32) -> Ordering,
) {
    let (mut left, mut right, mut write) = (start, middle, start);
    while left < middle && right < end {
        if compare(items[right], items[left]).is_lt() {
            scratch[write] = items[right];
            right += 1;
        } else {
            scratch[write] = items[left];
            left += 1;
        }
        write += 1;
    }
    scratch[write..write + middle - left].copy_from_slice(&items[left..middle]);
    write += middle - left;
    scratch[write..write + end - right].copy_from_slice(&items[right..end]);
}
