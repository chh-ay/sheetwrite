//! The search behind the lookup functions: one order over every kind of
//! value, the ways the functions search a list by it, the exact indexes a
//! pass keeps per range, and the scans of a paged range.

use super::*;
use crate::eval::value::fold_case_into;
use crate::sorting::number_key;

/// A paged sheet's range as a search list: entry `i` is the cell
/// `first + i * step`, and the range is known to be loaded literal sources.
pub(super) struct PagedList<'a> {
    pub(super) cells: &'a CellStorage,
    pub(super) strings: &'a StringStorage,
    pub(super) first: usize,
    pub(super) step: usize,
    pub(super) len: usize,
}

impl SearchList for PagedList<'_> {
    fn len(&self) -> usize {
        self.len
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

/// Which of several entries a scan answers with.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Occurrence {
    First,
    Last,
}

impl Occurrence {
    /// The first (or last) of `count` positions that passes `test`.
    #[inline]
    pub(super) fn find(self, count: usize, mut test: impl FnMut(usize) -> bool) -> Option<usize> {
        match self {
            Self::First => (0..count).find(|&position| test(position)),
            Self::Last => (0..count).rev().find(|&position| test(position)),
        }
    }
}

/// What a lookup answers when no entry equals the key.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Fallback {
    Nothing,
    /// The largest entry below the key.
    NextSmaller,
    /// The smallest entry above the key.
    NextLarger,
}

/// The order a list is expected to be in.
#[derive(Clone, Copy)]
pub(super) enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    /// How `left` stands to `right` in a list of this order.
    fn compare(self, left: Entry<'_>, right: Entry<'_>) -> Ordering {
        match self {
            Self::Ascending => compare(left, right),
            Self::Descending => compare(right, left),
        }
    }
}

/// How a lookup searches its list.
#[derive(Clone, Copy)]
pub(super) enum Search {
    /// Every entry in turn: an exact MATCH, VLOOKUP or HLOOKUP, and the
    /// search modes 1 and -1 of XMATCH and XLOOKUP.
    Scan(Fallback, Occurrence),
    /// Every text entry against the key as a wildcard pattern. A key that is
    /// not text matches exactly.
    Wildcard(Occurrence),
    /// XMATCH's and XLOOKUP's search modes 2 and -2 ([`binary_search`]).
    Binary(Fallback, SortOrder),
    /// MATCH 1, LOOKUP, and VLOOKUP and HLOOKUP with TRUE
    /// ([`last_not_above`]).
    LastNotAbove,
    /// MATCH -1 ([`last_not_below`]).
    LastNotBelow,
}

impl Search {
    /// The search of an exact MATCH, VLOOKUP or HLOOKUP: text with `*`, `?`
    /// or `~` is a wildcard pattern, and any other key matches exactly.
    /// Approximate matches compare a pattern as plain text (Excel
    /// 16.0.20625).
    pub(super) fn exact_or_wildcard(key: &Value) -> Self {
        if matches!(key, Value::Text(text) if text.contains(['*', '?', '~'])) {
            Self::Wildcard(Occurrence::First)
        } else {
            Self::Scan(Fallback::Nothing, Occurrence::First)
        }
    }

    /// The search of XMATCH's and XLOOKUP's match mode and search mode. A
    /// missing argument takes its default, and an argument error is returned
    /// unchanged. A wildcard match has no binary search: `#VALUE!`.
    pub(super) fn of_modes(
        match_mode: Option<Value>,
        search_mode: Option<Value>,
    ) -> FormulaResult<Self> {
        let code = |argument: Option<Value>, default: i32| {
            argument.map_or(Ok(default), |value| option_code(&value))
        };
        let fallback = match code(match_mode, 0)? {
            0 => Some(Fallback::Nothing),
            -1 => Some(Fallback::NextSmaller),
            1 => Some(Fallback::NextLarger),
            2 => None,
            _ => return Err(FormulaError::Value),
        };
        let scan = |occurrence| {
            fallback.map_or(Self::Wildcard(occurrence), |wanted| {
                Self::Scan(wanted, occurrence)
            })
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

/// What one pass knows about a search list that several formulas read, each
/// part built on first use: whether it is sorted, and the exact-match index.
#[derive(Default)]
pub(crate) struct SearchState {
    ascending: OnceCell<bool>,
    descending: OnceCell<bool>,
    pub(super) exact: OnceCell<ExactIndex>,
}

impl SearchState {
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

/// Where `search` finds `key` in `list`. Only a list that several formulas
/// read has a `shared` state, so checking its order and building its index
/// pay off from the first search; a list read once is scanned.
pub(super) fn find_match<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    search: Search,
    shared: Option<&SearchState>,
) -> FormulaResult<Option<usize>> {
    let sorted = |order| shared.is_some_and(|state| state.is_sorted(list, order));
    Ok(match search {
        Search::Wildcard(occurrence) => match key {
            Entry::Text(pattern) => return wildcard_scan(list, pattern, occurrence),
            Entry::Blank | Entry::Number(_) | Entry::Bool(_) | Entry::Error(_) => {
                scan(list, key, (Fallback::Nothing, occurrence), shared)
            }
        },
        Search::Scan(fallback, occurrence) => scan(list, key, (fallback, occurrence), shared),
        Search::Binary(fallback, order) => binary_search(list, key, fallback, order),
        Search::LastNotAbove if sorted(SortOrder::Ascending) => {
            let above = partition_point(list, |entry| compare(entry, key).is_le());
            above
                .checked_sub(1)
                .filter(|&last| list.entry(last).same_type(key))
        }
        Search::LastNotAbove => last_not_above(list, key),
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

/// The first position whose entry fails `leads`, in a list where every entry
/// that passes it comes before every entry that fails it.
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

/// The first or last entry equal to `key`, else the first or last of the
/// entries nearest to it on the side `fallback` asks for.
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

/// [`scan`] of a list in ascending order, where equal entries are neighbours.
fn sorted_scan<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    fallback: Fallback,
    occurrence: Occurrence,
) -> Option<usize> {
    let run = |wanted: Entry<'_>| {
        let start = partition_point(list, |entry| compare(entry, wanted).is_lt());
        let end = partition_point(list, |entry| compare(entry, wanted).is_le());
        start..end
    };
    let mut found = run(key);
    if found.is_empty() {
        let nearest = match fallback {
            Fallback::Nothing => return None,
            Fallback::NextSmaller => found.start.checked_sub(1)?,
            Fallback::NextLarger => Some(found.end).filter(|&next| next < list.len())?,
        };
        found = run(list.entry(nearest));
    }
    Some(match occurrence {
        Occurrence::First => found.start,
        Occurrence::Last => found.end - 1,
    })
}

/// The first or last of the entries nearest to `key` on the side `fallback`
/// asks for, in a list of any order.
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

/// The first or last text entry that matches the wildcard `pattern_text`.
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

/// XMATCH's binary search, halving a list that should be in `order`. It
/// answers the first of equal entries of an ascending list and the last of a
/// descending one, else the entry beside the place where it ends. In a list
/// that is not sorted it gives what these halves give, as Excel does (checked
/// on 1,200 calls over sorted and mixed lists in Excel 16.0.20625).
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

/// The search of MATCH 1, LOOKUP, and VLOOKUP and HLOOKUP with TRUE, halving
/// over the entries of the key's type only, so the text `"2"` finds nothing
/// among numbers and `LOOKUP(2,1/(A1:A9="x"),…)` skips the errors. It answers
/// the last of a run of equal entries, else the last entry below the key.
fn last_not_above<L: SearchList>(list: &L, key: Entry<'_>) -> Option<usize> {
    let mut found = None;
    let (mut start, mut end) = (0, list.len());
    while start < end {
        let middle = start + (end - start - 1).div_euclid(2);
        let Some(probe) = (middle..end).find(|&position| list.entry(position).same_type(key))
        else {
            end = middle;
            continue;
        };
        match compare(list.entry(probe), key) {
            Ordering::Less => {
                found = Some(probe);
                start = probe + 1;
            }
            Ordering::Greater => end = middle,
            Ordering::Equal => {
                let run = (probe + 1..list.len())
                    .take_while(|&position| compare(list.entry(position), key).is_eq());
                return run.last().or(Some(probe));
            }
        }
    }
    found
}

/// The search of MATCH -1, from the first entry over those of the key's type:
/// the first equal entry, else the last one before an entry below the key.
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

/// The first or last cell at `kinds` and `payloads` that holds the number
/// `key`, every `step`-th one of them.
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
/// with `-0` as `0`, text its case-folded rank, and a logical 0 or 1.
#[derive(Clone, Copy)]
struct IndexEntry {
    class: u8,
    value: u64,
    position: u32,
}

/// Every position sorted by class, value and position, so an equal run is
/// contiguous and its ends are its first and last position. Text is ranked
/// once by its case-folded bytes, so the main sort compares integers only.
pub(super) struct ExactIndex {
    entries: Vec<IndexEntry>,
    /// The distinct case-folded texts in rank order, end to end.
    text_bytes: Vec<u8>,
    /// The end of each rank's text in `text_bytes`.
    text_ends: Vec<u32>,
}

impl ExactIndex {
    /// The index of `list` without its errors, which no lookup finds.
    fn build<L: SearchList>(list: &L) -> Self {
        let mut entries = Vec::with_capacity(list.len());
        // Folded texts end to end, in list order, with their entries. They
        // compare by bytes as `compare_text_case_insensitive` compares their
        // sources.
        let mut folded = String::new();
        let mut folded_ends: Vec<u32> = Vec::new();
        let mut text_entries: Vec<u32> = Vec::new();
        for position in 0..list.len() {
            let (class, value) = match list.entry(position) {
                Entry::Error(_) => continue,
                Entry::Blank => (CLASS_BLANK, 0),
                Entry::Number(number) => (CLASS_NUMBER, number_key(number)),
                Entry::Text(text) => {
                    fold_case_into(text, &mut folded);
                    folded_ends.push(folded.len() as u32);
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

        let folded_bytes = folded.into_bytes();
        let text = |slot_id: u32| {
            let slot = slot_id as usize;
            let start = slot
                .checked_sub(1)
                .map_or(0, |previous| folded_ends[previous]);
            &folded_bytes[start as usize..folded_ends[slot] as usize]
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
        _ = (order, text_entries, folded_ends);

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

    /// The rank of a case-folded text, by binary search over the ranks.
    fn text_rank(&self, folded: &[u8]) -> Option<usize> {
        let text = |rank: usize| {
            let start = rank
                .checked_sub(1)
                .map_or(0, |previous| self.text_ends[previous]);
            &self.text_bytes[start as usize..self.text_ends[rank] as usize]
        };
        let (mut low, mut high) = (0, self.text_ends.len());
        while low < high {
            let middle = low + (high - low).div_euclid(2);
            match text(middle).cmp(folded) {
                Ordering::Less => low = middle + 1,
                Ordering::Greater => high = middle,
                Ordering::Equal => return Some(middle),
            }
        }
        None
    }

    /// The first or last position equal to `key`.
    fn find(&self, key: Entry<'_>, occurrence: Occurrence) -> Option<usize> {
        let wanted = match key {
            Entry::Blank => (CLASS_BLANK, 0),
            Entry::Number(number) => (CLASS_NUMBER, number_key(number)),
            Entry::Text(text) => {
                let mut folded = String::new();
                fold_case_into(text, &mut folded);
                (CLASS_TEXT, self.text_rank(folded.as_bytes())? as u64)
            }
            Entry::Bool(value) => (CLASS_BOOL, u64::from(value)),
            Entry::Error(_) => return None,
        };
        let class_and_value = |entry: &IndexEntry| (entry.class, entry.value);
        let end = self
            .entries
            .partition_point(|entry| class_and_value(entry) <= wanted);
        let last = self.entries[..end]
            .last()
            .filter(|entry| class_and_value(entry) == wanted)?;
        let found = match occurrence {
            Occurrence::Last => last,
            Occurrence::First => {
                let start =
                    self.entries[..end].partition_point(|entry| class_and_value(entry) < wanted);
                &self.entries[start]
            }
        };
        Some(found.position as usize)
    }

    pub(super) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<IndexEntry>(self.entries.len(), self.entries.capacity());
        stats.add_vec::<u8>(self.text_bytes.len(), self.text_bytes.capacity());
        stats.add_vec::<u32>(self.text_ends.len(), self.text_ends.capacity());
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
