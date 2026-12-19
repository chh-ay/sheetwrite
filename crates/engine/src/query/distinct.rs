//! Distinct values of one column, in first-seen order, with the counts and
//! styles the `AutoFilter` dropdown shows.

use super::*;

#[derive(Hash, Eq, PartialEq)]
enum DistinctKey<'a> {
    Blank,
    Number(u64),
    Bool(bool),
    Text(&'a str),
}

const STAMP_WORD_BITS: usize = 64;
const STAMP_WORDS_INITIAL: usize = 64;

/// One bit per string-pool id, so a scan that only lists values dedupes
/// dictionary-encoded text without hashing or comparing a single character,
/// in a 32nd of the memory [`PoolIdSlots`] zero-fills.
pub(super) struct PoolIdStamps {
    words: Vec<u64>,
}

impl PoolIdStamps {
    /// No id marked.
    pub(super) const fn new() -> Self {
        Self { words: Vec::new() }
    }

    /// Marks `id`; true when it was not marked yet.
    #[inline]
    pub(super) fn insert(&mut self, id: u32) -> bool {
        let index = id as usize;
        let word = index.div_euclid(STAMP_WORD_BITS);
        if word >= self.words.len() {
            self.grow_to(word);
        }
        let Some(bits) = self.words.get_mut(word) else {
            return false;
        };
        let mask = 1u64 << (index % STAMP_WORD_BITS);
        let fresh = *bits & mask == 0;
        *bits |= mask;
        fresh
    }

    /// Whether `id` is marked.
    #[inline]
    pub(super) fn contains(&self, id: u32) -> bool {
        let index = id as usize;
        self.words
            .get(index.div_euclid(STAMP_WORD_BITS))
            .is_some_and(|bits| bits & (1u64 << (index % STAMP_WORD_BITS)) != 0)
    }

    /// Grows the marks to hold `word`. Out of line, so the scan loops that
    /// call [`Self::insert`] stay small.
    #[cold]
    #[inline(never)]
    fn grow_to(&mut self, word: usize) {
        let doubled = self.words.len().max(STAMP_WORDS_INITIAL) * 2;
        self.words.resize(doubled.max(word + 1), 0);
    }
}

const SLOTS_INITIAL: usize = 4_096;

/// Each string-pool id's slot in a counted distinct scan's output, so text
/// that is already dictionary-encoded dedupes and counts without hashing or
/// comparing a single character. 0 marks an id the scan has not met; slot
/// `s` is stored as `s + 1`.
struct PoolIdSlots {
    slots: Vec<u32>,
}

impl PoolIdSlots {
    const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    /// The slot of `id`. A new id takes `next` unless `full`, when it has none.
    #[inline]
    fn slot(&mut self, id: u32, next: usize, full: bool) -> Option<usize> {
        let index = id as usize;
        if index >= self.slots.len() {
            self.grow_to(index);
        }
        let stored = self.slots.get_mut(index)?;
        if *stored != 0 {
            return Some(*stored as usize - 1);
        }
        if full {
            return None;
        }
        *stored = u32::try_from(next + 1).ok()?;
        Some(next)
    }

    /// Grows the slots to hold `index`. Out of line, so the scan loops that
    /// call [`Self::slot`] stay small.
    #[cold]
    #[inline(never)]
    fn grow_to(&mut self, index: usize) {
        let doubled = self.slots.len().max(SLOTS_INITIAL) * 2;
        self.slots.resize(doubled.max(index + 1), 0);
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Distinct resolved values of a whole column, in first-seen order.
    #[wasm_bindgen(js_name = distinctValues)]
    pub fn distinct_values(&self, sheet: u32, column: usize, limit: usize) -> DistinctColumn {
        self.distinct_values_in_rows(sheet, column, 0, usize::MAX, limit, None, false)
    }

    /// Distinct resolved values of one column over the canonical data rows
    /// `start_row..end_row`, in first-seen order. The range is clipped to the
    /// sheet. With `rows`, only those rows are read, in the order given, and
    /// those outside the range are skipped: an `AutoFilter` lists the rows the
    /// other column filters keep. A zero `limit` returns every value;
    /// otherwise the scan stops at `limit` values. With `counted` it reads on
    /// past them, so each listed value's count covers every row, and it gives
    /// each value's count and first style, as the `AutoFilter` dropdown shows
    /// them; without, those stay empty.
    #[wasm_bindgen(js_name = distinctValuesInRows)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars"
    )]
    pub fn distinct_values_in_rows(
        &self,
        sheet: u32,
        column: usize,
        start_row: usize,
        end_row: usize,
        limit: usize,
        rows: Option<Vec<u32>>,
        counted: bool,
    ) -> DistinctColumn {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return DistinctColumn::default();
        };
        if column >= data.cells.n_cols() {
            return DistinctColumn::default();
        }
        let row_count = data.cells.row_count();
        let range = start_row.min(row_count)..end_row.min(row_count);
        let reach = DistinctLimit {
            values: limit,
            counted,
        };
        let out = match rows {
            Some(listed) => {
                let in_range = listed
                    .iter()
                    .map(|&row| row as usize)
                    .filter(|row| range.contains(row));
                distinct_over(self, data, column, in_range, reach)
            }
            None => distinct_dense(self, data, column, range.clone(), reach)
                .unwrap_or_else(|| distinct_over(self, data, column, range, reach)),
        };
        QUERY_STATS.with(|stats| {
            let mut current = stats.get();
            current[1] = current[1].saturating_add(out.text_lengths.len() as u64);
            stats.set(current);
        });
        out
    }
}

/// A value a distinct scan meets: a pooled text by its id, or any other value
/// by its key.
enum Met<'a> {
    Id(u32),
    Key(DistinctKey<'a>),
}

/// How far a distinct scan reads: `limit` and `counted` of
/// [`CellStore::distinct_values_in_rows`].
#[derive(Clone, Copy)]
struct DistinctLimit {
    values: usize,
    counted: bool,
}

/// The values a distinct scan has listed, and the marks that tell it which
/// values it met before: a slot per pool id when it counts, one bit per pool
/// id when it only lists, and a slot per key for every other value.
struct DistinctScan<'a> {
    store: &'a CellStore,
    data: &'a SheetData,
    reach: DistinctLimit,
    out: DistinctColumn,
    id_slots: PoolIdSlots,
    id_stamps: PoolIdStamps,
    key_slots: FxHashMap<DistinctKey<'a>, usize>,
}

impl<'a> DistinctScan<'a> {
    fn new(store: &'a CellStore, data: &'a SheetData, reach: DistinctLimit) -> Self {
        Self {
            store,
            data,
            reach,
            out: DistinctColumn::default(),
            id_slots: PoolIdSlots::new(),
            id_stamps: PoolIdStamps::new(),
            key_slots: FxHashMap::default(),
        }
    }

    /// Whether a scan that only lists holds `reach.values` values, so it is
    /// done.
    #[inline]
    const fn listed_all(&self) -> bool {
        !self.reach.counted && self.reach.values != 0 && self.out.kinds.len() >= self.reach.values
    }

    /// Meets the cell at `index`, of resolved `kind`, as `met`; true when it
    /// lists a new value. A counted scan counts a value it met before once
    /// more. A new value is listed unless the list is full.
    #[inline]
    fn meet(&mut self, index: usize, kind: u8, met: Met<'a>) -> bool {
        match met {
            Met::Id(id) => self.meet_id(index, kind, id),
            Met::Key(key) => self.meet_key(index, kind, key),
        }
    }

    /// [`Self::meet`] for text with the pool id `id`.
    #[inline]
    fn meet_id(&mut self, index: usize, kind: u8, id: u32) -> bool {
        if !self.reach.counted {
            if !self.id_stamps.insert(id) {
                return false;
            }
            self.list(index, kind);
            return true;
        }
        let next = self.out.kinds.len();
        let full = self.reach.values != 0 && next >= self.reach.values;
        match self.id_slots.slot(id, next, full) {
            Some(slot) if slot < next => {
                self.count_again(slot);
                false
            }
            Some(_) => {
                self.list(index, kind);
                true
            }
            None => false,
        }
    }

    /// [`Self::meet`] for any value but pooled text, by its key.
    #[inline(never)]
    fn meet_key(&mut self, index: usize, kind: u8, key: DistinctKey<'a>) -> bool {
        let next = self.out.kinds.len();
        let full = self.reach.values != 0 && next >= self.reach.values;
        let found = if full {
            self.key_slots.get(&key).copied()
        } else {
            Some(*self.key_slots.entry(key).or_insert(next))
        };
        match found {
            Some(slot) if slot < next => {
                self.count_again(slot);
                false
            }
            Some(_) => {
                self.list(index, kind);
                true
            }
            None => false,
        }
    }

    /// Whether the scan met the text with the pool id `id` before: a listing
    /// scan marked it, or a counted scan gave it a slot.
    #[inline]
    fn has_met(&self, id: u32) -> bool {
        if self.reach.counted {
            self.id_slots
                .slots
                .get(id as usize)
                .is_some_and(|&stored| stored != 0)
        } else {
            stamp_marked(&self.id_stamps.words, id)
        }
    }

    /// The number of leading rows of `kinds` and `payloads` that hold literal
    /// text the scan met before. A counted scan counts them as it passes.
    #[inline]
    fn pass_met_text(&mut self, kinds: &[u8], payloads: &[u64]) -> usize {
        if self.reach.counted {
            count_listed_text_run(kinds, payloads, &self.id_slots.slots, &mut self.out.counts)
        } else {
            marked_text_run(kinds, payloads, &self.id_stamps.words)
        }
    }

    /// [`Self::meet`] for the cell at `index`, resolved first. `None` for text
    /// without a pool id, as [`met_at`] gives.
    #[inline(never)]
    fn meet_cell(&mut self, index: usize) -> Option<bool> {
        let (kind, met) = met_at(self.store, self.data, index, true)?;
        Some(self.meet(index, kind, met))
    }

    /// Counts one more row that holds the value listed at `slot`.
    #[inline]
    fn count_again(&mut self, slot: usize) {
        if let Some(rows_holding) = self.out.counts.get_mut(slot) {
            *rows_holding = rows_holding.saturating_add(1);
        }
    }

    /// Lists the value of the cell at `index`, of resolved `kind`; a counted
    /// scan also keeps its style and a count of one.
    #[inline(never)]
    fn list(&mut self, index: usize, kind: u8) {
        if self.reach.counted {
            self.out.styles.push(self.data.cells.style_at(index));
            self.out.counts.push(1);
        }
        push_entry(&mut self.out, self.store, self.data, index, kind);
    }
}

/// The resolved kind of the cell at `index` and the value it meets a distinct
/// scan as. While `pooled`, text meets it by pool id; `None` for text without
/// one, which has to meet pooled text by content.
#[inline]
fn met_at<'a>(
    store: &'a CellStore,
    data: &SheetData,
    index: usize,
    pooled: bool,
) -> Option<(u8, Met<'a>)> {
    let slots = &store.formula_slots;
    let kind = resolved_kind(data, index, slots);
    let met = match kind {
        CLASS_NUMBER => Met::Key(DistinctKey::Number(
            numeric_cell_value(data, index, slots)
                .unwrap_or_default()
                .to_bits(),
        )),
        CLASS_TEXT if pooled => match data.cells.str_id_at(index) {
            NO_STRING => return None,
            id => Met::Id(id),
        },
        CLASS_TEXT => Met::Key(DistinctKey::Text(
            resolved_text(data, &store.strings, index, slots).unwrap_or_default(),
        )),
        CLASS_BOOL => Met::Key(DistinctKey::Bool(
            boolean_cell_value(data, index, slots).unwrap_or_default(),
        )),
        _ => Met::Key(DistinctKey::Blank),
    };
    Some((kind, met))
}

/// The distinct resolved values of `column` over `rows`, in first-seen order, as
/// far as `reach` reads. A counted scan also gives the style of each one's
/// first cell and how many of the rows read hold it. [`DistinctScan`] says
/// how it marks pool ids. [`distinct_dense`] does the same over a row range
/// of a dense column.
fn distinct_over(
    store: &CellStore,
    data: &SheetData,
    column: usize,
    rows: impl Iterator<Item = usize> + Clone,
    reach: DistinctLimit,
) -> DistinctColumn {
    // Stored text carries a pool id that stands for its value, so the scan
    // dedupes it by id instead of hashing the characters.
    // Text without an id — the sentinel a formula error reports reads back as
    // plain text — still has to meet pooled text by content, so the first
    // such cell restarts the scan on content hashing. The restart is rare and
    // keeps equal text a single entry, in first-seen order, either way.
    let mut pooled = true;
    loop {
        let mut scan = DistinctScan::new(store, data, reach);
        let mut needs_content = false;
        for row in rows.clone() {
            let index = column * data.cells.row_count() + row;
            let Some((kind, met)) = met_at(store, data, index, pooled) else {
                needs_content = true;
                break;
            };
            if scan.meet(index, kind, met) && scan.listed_all() {
                break;
            }
        }
        if !needs_content {
            return scan.out;
        }
        pooled = false;
    }
}

/// [`distinct_over`] for the row range `rows` of a dense column. It reads the
/// raw kind and payload slices. Literal text, the common cell, meets the scan
/// by the pool id in its payload without resolving the cell, and the rows of
/// text the scan met before go through one small loop that only marks or
/// counts them ([`marked_text_run`], [`count_listed_text_run`]); every other
/// row resolves as in [`distinct_over`]. Listing and counting share this
/// function, so the `AutoFilter` dropdown's counted scan runs the code that
/// listing calls (the cell editor's completion, the pivot field list) keep
/// optimized. `None` for a paged column, or when a text cell has no pool id:
/// [`distinct_over`] then scans on content.
fn distinct_dense(
    store: &CellStore,
    data: &SheetData,
    column: usize,
    rows: Range<usize>,
    reach: DistinctLimit,
) -> Option<DistinctColumn> {
    let dense = data.cells.dense_column(column)?;
    let RawCells {
        kinds: column_kinds,
        payloads: column_payloads,
    } = dense.raw_slices();
    let kinds = column_kinds.get(rows.clone())?;
    let payloads = column_payloads.get(rows.clone())?;
    let first = column * data.cells.row_count() + rows.start;
    let mut scan = DistinctScan::new(store, data, reach);
    let mut offset = 0;
    while let (Some(&kind), Some(&payload)) = (kinds.get(offset), payloads.get(offset)) {
        let index = first + offset;
        let listed = if kind == KIND_STRING && payload_is_str(payload) {
            let id = payload_str_id(payload);
            let passed = if scan.has_met(id) {
                scan.pass_met_text(
                    kinds.get(offset..).unwrap_or_default(),
                    payloads.get(offset..).unwrap_or_default(),
                )
            } else {
                0
            };
            if passed > 0 {
                offset += passed;
                continue;
            }
            scan.meet_id(index, KIND_STRING, id)
        } else {
            scan.meet_cell(index)?
        };
        if listed && scan.listed_all() {
            break;
        }
        offset += 1;
    }
    Some(scan.out)
}

/// The number of leading rows that hold literal text whose pool id `marks`
/// has marked: the rows a listing scan passes over. It is a small function on
/// its own, so the WebAssembly engines keep the slices in registers and
/// optimize it early.
#[inline(never)]
fn marked_text_run(kinds: &[u8], payloads: &[u64], marks: &[u64]) -> usize {
    let unmarked = |(&kind, &payload): (&u8, &u64)| {
        kind != KIND_STRING
            || !payload_is_str(payload)
            || !stamp_marked(marks, payload_str_id(payload))
    };
    // Every row is marked text when none stops the run.
    kinds
        .iter()
        .zip(payloads)
        .position(unmarked)
        .unwrap_or(kinds.len())
}

/// The next characters of `chars` that fill `units` UTF-16 code units.
fn take_utf16_units(chars: &mut std::str::Chars<'_>, units: usize) -> String {
    let mut piece = String::new();
    let mut left = units;
    while left > 0 {
        let Some(next) = chars.next() else { break };
        left = left.saturating_sub(next.len_utf16());
        piece.push(next);
    }
    piece
}

/// Whether the [`PoolIdStamps`] words `marks` hold the mark of `id`.
#[inline]
fn stamp_marked(marks: &[u64], id: u32) -> bool {
    let index = id as usize;
    marks
        .get(index.div_euclid(STAMP_WORD_BITS))
        .is_some_and(|&bits| (bits >> (index % STAMP_WORD_BITS)) & 1 != 0)
}

/// The number of leading rows that hold literal text a counted scan listed
/// before, each counted into `counts` at the slot `slots` holds for its pool
/// id (slot `s` stored as `s + 1`): the rows a counted scan only counts. Small
/// on its own for the same reason as [`marked_text_run`].
#[inline(never)]
fn count_listed_text_run(
    kinds: &[u8],
    payloads: &[u64],
    slots: &[u32],
    counts: &mut [u32],
) -> usize {
    for (offset, (&kind, &payload)) in kinds.iter().zip(payloads).enumerate() {
        if kind != KIND_STRING || !payload_is_str(payload) {
            return offset;
        }
        let stored = slots
            .get(payload_str_id(payload) as usize)
            .copied()
            .unwrap_or_default();
        let Some(rows_holding) = (stored as usize)
            .checked_sub(1)
            .and_then(|slot| counts.get_mut(slot))
        else {
            return offset;
        };
        *rows_holding = rows_holding.saturating_add(1);
    }
    kinds.len()
}

/// Lists the value of the cell at `index`, of resolved `kind`, as a new entry.
fn push_entry(
    out: &mut DistinctColumn,
    store: &CellStore,
    data: &SheetData,
    index: usize,
    kind: u8,
) {
    out.kinds.push(kind);
    match kind {
        1 => out
            .numbers
            .push(numeric_cell_value(data, index, &store.formula_slots).unwrap_or_default()),
        3 => out.numbers.push(
            if boolean_cell_value(data, index, &store.formula_slots).unwrap_or_default() {
                1.0
            } else {
                0.0
            },
        ),
        2 => out.push_text(
            resolved_text(data, &store.strings, index, &store.formula_slots).unwrap_or_default(),
        ),
        _ => {}
    }
}

/// Distinct-value scan result for one column: parallel kind/number/text
/// arrays, and from a counted scan the style of each value's first cell and
/// its count, whose buffers are surrendered once through the `take*` accessors.
///
/// The texts are kept end to end in one string with their UTF-16 lengths, so
/// JavaScript decodes them in one call and slices them. Decoding one string
/// per value costs about 40% of the cell editor's completion read of 100,000
/// entries.
#[derive(Debug, Default)]
#[wasm_bindgen]
pub struct DistinctColumn {
    kinds: Vec<u8>,
    numbers: Vec<f64>,
    text: String,
    text_lengths: Vec<u32>,
    styles: Vec<u32>,
    counts: Vec<u32>,
}

impl DistinctColumn {
    /// Lists `text` after the texts already listed.
    fn push_text(&mut self, text: &str) {
        let units = if text.is_ascii() {
            text.len()
        } else {
            text.encode_utf16().count()
        };
        self.text.push_str(text);
        self.text_lengths
            .push(u32::try_from(units).unwrap_or(u32::MAX));
    }
}

#[wasm_bindgen]
impl DistinctColumn {
    /// Surrenders the per-value kind tags (0 blank, 1 number, 2 text or
    /// error, 3 boolean); the column keeps an empty buffer afterwards.
    #[wasm_bindgen(js_name = takeKinds)]
    pub fn take_kinds(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.kinds)
    }

    /// Surrenders the numeric values aligned with the `takeKinds` tags.
    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.numbers)
    }

    /// Surrenders the distinct strings aligned with the `takeKinds` tags, one
    /// string each. [`Self::take_text_joined`] with
    /// [`Self::take_text_lengths`] gives the same texts in one string.
    /// @enginePublic Published `DistinctColumn` API, kept beside the joined form for engine hosts.
    #[wasm_bindgen(js_name = takeTexts)]
    pub fn take_texts(&mut self) -> Vec<String> {
        let text = std::mem::take(&mut self.text);
        let lengths = std::mem::take(&mut self.text_lengths);
        let mut chars = text.chars();
        lengths
            .iter()
            .map(|&units| take_utf16_units(&mut chars, units as usize))
            .collect()
    }

    /// Surrenders the distinct strings aligned with the `takeKinds` tags, end
    /// to end in one string; [`Self::take_text_lengths`] splits it.
    #[wasm_bindgen(js_name = takeTextJoined)]
    pub fn take_text_joined(&mut self) -> String {
        std::mem::take(&mut self.text)
    }

    /// Surrenders the length of each string in [`Self::take_text_joined`], in
    /// UTF-16 code units, as JavaScript's `String.prototype.slice` counts them.
    #[wasm_bindgen(js_name = takeTextLengths)]
    pub fn take_text_lengths(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.text_lengths)
    }

    /// Surrenders the style id of each value's first cell, one per kind tag,
    /// which gives the number format the value shows with. Empty unless the
    /// scan was counted.
    #[wasm_bindgen(js_name = takeStyles)]
    pub fn take_styles(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.styles)
    }

    /// Surrenders how many of the scanned rows hold each value, one per kind
    /// tag. Empty unless the scan was counted.
    #[wasm_bindgen(js_name = takeCounts)]
    pub fn take_counts(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.counts)
    }
}
