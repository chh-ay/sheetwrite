//! The search behind the lookup functions: exact, approximate and wildcard
//! matches over a search list, the sorted checks and shared exact indexes a
//! pass keeps per range, and the scans of a paged range.

use super::*;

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

/// The value domain a list lives in. A list whose entries all fall in one
/// domain compares like a total order, so its boundaries are well defined.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum UniformKind {
    Numeric,
    Text,
    Logical,
}

/// What one pass knows about a search list that several formulas read: the
/// sorted flags, the value domain and the exact-match index, each built on
/// first use. A built domain or index may be `None`: the list has no single
/// domain, or no index fits it.
#[derive(Default)]
pub(crate) struct SearchState {
    ascending: Option<Result<bool, FormulaError>>,
    descending: Option<Result<bool, FormulaError>>,
    kind: OnceCell<Option<UniformKind>>,
    pub(super) exact: OnceCell<Option<ExactIndex>>,
}

impl SearchState {
    fn sorted_ok<L: SearchList>(
        &mut self,
        list: &L,
        search_mode: i32,
    ) -> Result<bool, FormulaError> {
        let requires_ascending = search_mode == 2;
        let slot = if requires_ascending {
            &mut self.ascending
        } else {
            &mut self.descending
        };
        *slot.get_or_insert_with(|| monotonicity_walk(list, requires_ascending))
    }

    fn uniform_kind<L: SearchList>(&self, list: &L) -> Option<UniformKind> {
        *self.kind.get_or_init(|| classify(list))
    }

    /// Whether the boundary search can answer for `key`: the list is one
    /// comparison domain, ascending, and the key belongs to that domain.
    fn boundary_gate<L: SearchList>(&mut self, list: &L, key: Entry<'_>) -> bool {
        let Some(kind) = self.uniform_kind(list) else {
            return false;
        };
        key_fits_domain(key, kind) && matches!(self.sorted_ok(list, 2), Ok(true))
    }

    fn exact_index<L: SearchList>(&self, list: &L) -> Option<&ExactIndex> {
        self.exact.get_or_init(|| ExactIndex::build(list)).as_ref()
    }
}

/// Searches `list` with the plain scan's rules. With `shared_state`, the
/// search uses the pass's index where it proves the same answer.
pub(super) fn find_match<L: SearchList>(
    list: &L,
    key_value: &Value,
    match_mode: i32,
    search_mode: i32,
    shared_state: Option<&mut SearchState>,
) -> Result<Option<usize>, FormulaError> {
    if list.len() == 0 {
        return Ok(None);
    }

    // Only a list several formulas read has a state, so its index pays off
    // from the first search; a list read once keeps the plain scan.
    let use_index = shared_state.is_some();
    let key = Entry::of(key_value);
    // MATCH 1 and -1, VLOOKUP, HLOOKUP and LOOKUP: Excel's halving.
    if search_mode.abs() == HALVING_ASCENDING {
        return binary_approximate(list, key, search_mode > 0);
    }
    let mut single = SearchState::default();
    let state = shared_state.unwrap_or(&mut single);
    if search_mode.abs() == 2 && !state.sorted_ok(list, search_mode)? {
        return Ok(None);
    }

    let search_reverse = search_mode < 0;
    if match_mode == WILDCARD_MATCH {
        return wildcard_scan(list, key, search_reverse);
    }
    if let Some(found) = exact_match(list, key, search_reverse, use_index.then_some(&mut *state))? {
        return Ok(Some(found));
    }
    if !matches!(match_mode, -1 | 1) {
        return Ok(None);
    }
    if use_index && state.boundary_gate(list, key) {
        return approximate_boundary(list, key, match_mode);
    }
    approximate_scan(list, key, match_mode)
}

/// Whether `entry` is a value of the key's type: the approximate binary
/// search compares a key only with those, and skips every other entry,
/// errors and empty cells included.
const fn same_type(entry: Entry<'_>, key: Entry<'_>) -> bool {
    match (entry, key) {
        (Entry::Number(number), Entry::Number(_) | Entry::Blank) => number.is_finite(),
        (Entry::Text(_), Entry::Text(_)) | (Entry::Bool(_), Entry::Bool(_)) => true,
        (
            Entry::Blank | Entry::Number(_) | Entry::Text(_) | Entry::Bool(_) | Entry::Error(_),
            _,
        ) => false,
    }
}

/// The approximate binary search of MATCH 1 and -1, VLOOKUP and HLOOKUP
/// with TRUE, LOOKUP, and the same two modes of XMATCH and XLOOKUP, as Excel
/// runs it: halving over the values of the key's type only, so the text
/// `"2"` finds nothing among numbers and `LOOKUP(2,1/(A1:A9="x"),…)` skips
/// the errors. On an `ascending` list it answers the last value not above
/// the key, else the last value not below it, and so the last of equal
/// values. An unsorted list gives where the halving ends, as in Excel.
fn binary_approximate<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    ascending: bool,
) -> Result<Option<usize>, FormulaError> {
    let probe_key = match key {
        Entry::Blank => Entry::Number(0.0),
        Entry::Number(_) | Entry::Text(_) | Entry::Bool(_) | Entry::Error(_) => key,
    };
    let keeps = if ascending {
        Ordering::Greater
    } else {
        Ordering::Less
    };
    let (mut low, mut high) = (0, list.len());
    let mut found = None;
    while low < high {
        let middle = low + (high - low).div_euclid(2);
        let fits = |position: &usize| same_type(list.entry(*position), probe_key);
        let Some(probe) = (low..=middle)
            .rev()
            .find(fits)
            .or_else(|| (middle + 1..high).find(fits))
        else {
            break;
        };
        if compare(list.entry(probe), probe_key)? == keeps {
            high = probe;
        } else {
            found = Some(probe);
            low = probe + 1;
        }
    }
    Ok(found)
}

/// First (or last) exactly equal position. With the pass's `indexed` state,
/// the boundary search answers on an ascending single-domain list and the
/// class index on any other list without an error; the plain scan decides
/// everything else, including its error order.
fn exact_match<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    search_reverse: bool,
    indexed: Option<&mut SearchState>,
) -> Result<Option<usize>, FormulaError> {
    if let Some(state) = indexed {
        if state.boundary_gate(list, key) {
            let lower = first_not_below(list, key)?;
            let upper = first_above(list, key)?;
            let found = (lower < upper).then(|| if search_reverse { upper - 1 } else { lower });
            return Ok(found);
        }
        if let Some(Ok(found)) = state
            .exact_index(list)
            .map(|index| index.find(key, search_reverse))
        {
            return Ok(found);
        }
    }

    if let Entry::Number(number) = key {
        if number.is_finite() {
            if let Some(found) = list.number_scan(number, search_reverse) {
                return found;
            }
        }
    }

    let equal = |position: usize| -> Result<bool, FormulaError> {
        Ok(compare(list.entry(position), key)? == Ordering::Equal)
    };
    if search_reverse {
        for position in (0..list.len()).rev() {
            if equal(position)? {
                return Ok(Some(position));
            }
        }
    } else {
        for position in 0..list.len() {
            if equal(position)? {
                return Ok(Some(position));
            }
        }
    }
    Ok(None)
}

/// [`exact_match`]'s plain scan for a finite number key over storage, read
/// from the kind bytes without building an entry per cell. It gives the
/// plain scan's answers and errors in the same order: a non-finite number is
/// `#NUM!` and text missing from the pool `#REF!` where the scan reaches
/// them, other text and logical values never equal a number, and a blank
/// equals zero.
#[inline(never)]
pub(super) fn storage_number_scan(
    list: &ListView<'_>,
    key: f64,
    search_reverse: bool,
) -> Result<Option<usize>, FormulaError> {
    let &ListView::Storage {
        kinds,
        payloads,
        strings,
        first,
        step,
        len: count,
    } = list
    else {
        return Ok(None);
    };
    let blank_matches = key == 0.0;
    let equal = |position: usize| -> Result<bool, FormulaError> {
        let index = first + position * step;
        let payload = payloads[index];
        let kind = kinds[index];
        match kind {
            KIND_NUMBER => {
                let number = payload_num(payload);
                if !number.is_finite() {
                    return Err(FormulaError::Num);
                }
                Ok(number == key)
            }
            KIND_STRING => {
                let id = crate::cells::payload_str_id(payload);
                match string_from_pool_ref(strings, id) {
                    Some(_) => Ok(false),
                    None => Err(FormulaError::Ref),
                }
            }
            KIND_BOOL => Ok(false),
            _ => error_or_blank(kind, payload).map_or(Ok(blank_matches), Err),
        }
    };

    if search_reverse {
        for position in (0..count).rev() {
            if equal(position)? {
                return Ok(Some(position));
            }
        }
    } else {
        for position in 0..count {
            if equal(position)? {
                return Ok(Some(position));
            }
        }
    }
    Ok(None)
}

/// Nearest value across the key, on the side `match_mode` asks for, at the
/// first position of the nearest value.
fn approximate_scan<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    match_mode: i32,
) -> Result<Option<usize>, FormulaError> {
    let mut best: Option<usize> = None;
    for position in 0..list.len() {
        let candidate = list.entry(position);
        let ordering = compare(candidate, key)?;
        let is_eligible = if match_mode == -1 {
            ordering == Ordering::Less
        } else {
            ordering == Ordering::Greater
        };
        if !is_eligible {
            continue;
        }

        let replaces = match best {
            None => true,
            Some(current) => {
                let versus = compare(candidate, list.entry(current))?;
                if match_mode == -1 {
                    versus == Ordering::Greater
                } else {
                    versus == Ordering::Less
                }
            }
        };
        if replaces {
            best = Some(position);
        }
    }
    Ok(best)
}

/// The plain scan's pair walk: the first non-monotone pair is `Ok(false)`,
/// the first failed comparison is its error, and a clean walk is `Ok(true)`.
fn monotonicity_walk<L: SearchList>(
    list: &L,
    requires_ascending: bool,
) -> Result<bool, FormulaError> {
    let violation = if requires_ascending {
        Ordering::Greater
    } else {
        Ordering::Less
    };
    for position in 1..list.len() {
        if compare(list.entry(position - 1), list.entry(position))? == violation {
            return Ok(false);
        }
    }
    Ok(true)
}

/// First (or last) wildcard match. A non-text key matches nothing.
fn wildcard_scan<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    search_reverse: bool,
) -> Result<Option<usize>, FormulaError> {
    let Entry::Text(pattern_text) = key else {
        return Ok(None);
    };
    let pattern = WildcardPattern::new(pattern_text)?;
    let matches = |position: usize| {
        list.entry(position)
            .wildcard_text()
            .is_some_and(|text| pattern.matches_text(text))
    };
    Ok(if search_reverse {
        (0..list.len()).rev().find(|&position| matches(position))
    } else {
        (0..list.len()).find(|&position| matches(position))
    })
}

/// Nearest value across the key on an ascending, single-domain list. Equal
/// neighbours are contiguous there, so the first position not below the key
/// and the first position above it bound the equal run; without an equal
/// entry the answer is the first position of the nearest value.
fn approximate_boundary<L: SearchList>(
    list: &L,
    key: Entry<'_>,
    match_mode: i32,
) -> Result<Option<usize>, FormulaError> {
    let lower = first_not_below(list, key)?;
    let upper = first_above(list, key)?;
    if match_mode == -1 {
        if lower == 0 {
            return Ok(None);
        }
        return Ok(Some(first_not_below(list, list.entry(lower - 1))?));
    }
    if upper == list.len() {
        return Ok(None);
    }
    Ok(Some(upper))
}

fn first_not_below<L: SearchList>(list: &L, probe: Entry<'_>) -> Result<usize, FormulaError> {
    let (mut low, mut high) = (0, list.len());
    while low < high {
        let middle = low + (high - low).div_euclid(2);
        if compare(list.entry(middle), probe)? == Ordering::Less {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Ok(low)
}

fn first_above<L: SearchList>(list: &L, probe: Entry<'_>) -> Result<usize, FormulaError> {
    let (mut low, mut high) = (0, list.len());
    while low < high {
        let middle = low + (high - low).div_euclid(2);
        if compare(list.entry(middle), probe)? == Ordering::Greater {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(low)
}

/// Whether the key belongs to the list's value domain. A key from another
/// domain can compare below one entry and above its neighbour, which breaks
/// the boundary search, so those keys use another path.
fn key_fits_domain(key: Entry<'_>, kind: UniformKind) -> bool {
    match key {
        Entry::Blank => true,
        Entry::Number(number) => kind == UniformKind::Numeric && !number.is_nan(),
        Entry::Text(_) => kind == UniformKind::Text,
        Entry::Bool(_) => kind == UniformKind::Logical,
        Entry::Error(_) => false,
    }
}

/// The domain every entry shares, or `None` when the list mixes domains or
/// holds an error or NaN. Blanks belong to every domain.
fn classify<L: SearchList>(list: &L) -> Option<UniformKind> {
    let mut found: Option<UniformKind> = None;
    for position in 0..list.len() {
        let kind = match list.entry(position) {
            Entry::Blank => continue,
            Entry::Number(number) if !number.is_nan() => UniformKind::Numeric,
            Entry::Text(_) => UniformKind::Text,
            Entry::Bool(_) => UniformKind::Logical,
            Entry::Number(_) | Entry::Error(_) => return None,
        };
        match found {
            None => found = Some(kind),
            Some(existing) if existing == kind => {}
            Some(_) => return None,
        }
    }
    found
}

/// Exact-match classes. Two entries share a class and value exactly when
/// the lookup order calls them equal within one type; blank equals `0`,
/// `""` and `FALSE` across types, so a key looks in each class it can equal.
const CLASS_BLANK: u8 = 0;
const CLASS_EMPTY_TEXT: u8 = 1;
const CLASS_NUMBER: u8 = 2;
const CLASS_TEXT: u8 = 3;
const CLASS_BOOL: u8 = 4;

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
    /// The index of `list`, or `None` for a list with an error or NaN, whose
    /// scan order must decide.
    fn build<L: SearchList>(list: &L) -> Option<Self> {
        let mut entries = Vec::with_capacity(list.len());
        // Folded texts end to end, in list order, with their positions.
        let mut folded = String::new();
        let mut folded_ends: Vec<u32> = Vec::new();
        let mut text_positions: Vec<u32> = Vec::new();
        for position in 0..list.len() {
            let (class, value) = match list.entry(position) {
                Entry::Error(_) => return None,
                Entry::Number(number) if number.is_nan() => return None,
                Entry::Blank => (CLASS_BLANK, 0),
                Entry::Number(number) => (CLASS_NUMBER, number_value(number)),
                Entry::Text("") => (CLASS_EMPTY_TEXT, 0),
                Entry::Text(text) => {
                    fold_case_into(text, &mut folded);
                    folded_ends.push(folded.len() as u32);
                    text_positions.push(position as u32);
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
        let mut order: Vec<u32> = (0..text_positions.len() as u32).collect();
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
            let position = text_positions[slot as usize] as usize;
            entries[position].value = (text_ends.len() - 1) as u64;
        }
        _ = (order, text_positions, folded_ends);

        let mut order: Vec<u32> = (0..entries.len() as u32).collect();
        merge_sort(&mut order, &mut |left_index, right_index| {
            let (left, right) = (entries[left_index as usize], entries[right_index as usize]);
            (left.class, left.value).cmp(&(right.class, right.value))
        });
        let sorted_entries = order.iter().map(|&index| entries[index as usize]).collect();
        Some(Self {
            entries: sorted_entries,
            text_bytes,
            text_ends,
        })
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

    /// The first (or last) position equal to `key`, or [`Unclassified`] for a
    /// key the index does not classify (an error or NaN), which keeps the
    /// plain scan.
    fn find(&self, key: Entry<'_>, search_reverse: bool) -> Result<Option<usize>, Unclassified> {
        let mut found: Option<usize> = None;
        let mut consider = |class: u8, value: u64| {
            let start = self
                .entries
                .partition_point(|entry| (entry.class, entry.value) < (class, value));
            let end = start
                + self.entries[start..]
                    .partition_point(|entry| (entry.class, entry.value) == (class, value));
            if start == end {
                return;
            }
            let position = if search_reverse {
                self.entries[end - 1].position
            } else {
                self.entries[start].position
            } as usize;
            found = Some(match found {
                None => position,
                Some(current) if search_reverse => current.max(position),
                Some(current) => current.min(position),
            });
        };

        match key {
            Entry::Blank => {
                consider(CLASS_BLANK, 0);
                consider(CLASS_NUMBER, 0);
                consider(CLASS_EMPTY_TEXT, 0);
                consider(CLASS_BOOL, 0);
            }
            Entry::Bool(false) => {
                consider(CLASS_BOOL, 0);
                consider(CLASS_BLANK, 0);
            }
            Entry::Bool(true) => consider(CLASS_BOOL, 1),
            Entry::Text("") => {
                consider(CLASS_EMPTY_TEXT, 0);
                consider(CLASS_BLANK, 0);
            }
            Entry::Text(text) => {
                let mut folded = String::new();
                fold_case_into(text, &mut folded);
                if let Some(rank) = self.text_rank(folded.as_bytes()) {
                    consider(CLASS_TEXT, rank as u64);
                }
            }
            Entry::Number(number) if !number.is_nan() => {
                consider(CLASS_NUMBER, number_value(number));
                if number == 0.0 {
                    consider(CLASS_BLANK, 0);
                }
            }
            Entry::Number(_) | Entry::Error(_) => return Err(Unclassified),
        }
        Ok(found)
    }

    pub(super) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<IndexEntry>(self.entries.len(), self.entries.capacity());
        stats.add_vec::<u8>(self.text_bytes.len(), self.text_bytes.capacity());
        stats.add_vec::<u32>(self.text_ends.len(), self.text_ends.capacity());
    }
}

/// A lookup key the exact-match index does not classify: an error or NaN.
struct Unclassified;

/// Appends `text` case-folded to `folded`, with the fast path for ASCII.
/// Folded texts compare by bytes exactly as `compare_text_case_insensitive`
/// compares their sources.
fn fold_case_into(text: &str, folded: &mut String) {
    if text.is_ascii() {
        let start = folded.len();
        folded.push_str(text);
        folded[start..].make_ascii_lowercase();
    } else {
        folded.push_str(&text.to_lowercase());
    }
}

/// A number's index value: its bits, with `-0` folded into `0`.
fn number_value(number: f64) -> u64 {
    if number == 0.0 {
        0
    } else {
        number.to_bits()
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
