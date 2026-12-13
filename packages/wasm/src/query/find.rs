//! Find and text matching: the needle a scan compares cells with, the match
//! cache over the string pool, and the `search` export.

use super::*;
use crate::convert::u32_from_usize;

#[wasm_bindgen]
impl CellStore {
    /// Cell coordinates that Find's `query` matches, as a flat
    /// `[row, column, ...]` list. `query` takes Excel's wildcards: `*`, `?` and
    /// `~`. With `formulas`, a formula cell matches by its formula text, as in
    /// Excel's "Look in: Formulas"; otherwise every cell matches by its value.
    /// The list is row-major, then by column number, so search navigation
    /// runs top-to-bottom, left-to-right.
    #[wasm_bindgen(js_name = search)]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "a WebAssembly export: JavaScript passes the sheet, columns, query and three flags as plain arguments, without building an object per call"
    )]
    pub fn search(
        &self,
        sheet: usize,
        columns: &[u32],
        query: &str,
        case_insensitive: bool,
        whole_cell: bool,
        formulas: bool,
    ) -> Vec<u32> {
        let settings = FindSettings {
            case_insensitive,
            whole_cell,
            look_in: if formulas {
                LookIn::Formulas
            } else {
                LookIn::Values
            },
        };
        let Some(find) = FindQuery::new(query, settings) else {
            return Vec::new();
        };

        let Some(data) = self.sheets.get(sheet) else {
            return Vec::new();
        };
        let mut scan = FindScan::new(self, data, &find, columns);
        let rows = data.cells.row_count();
        for start in (0..rows).step_by(SCAN_BLOCK_ROWS) {
            let end = (start + SCAN_BLOCK_ROWS).min(rows);
            scan.mark_block(start..end);
            scan.emit_block(start);
        }
        scan.out
    }
}

/// Rows a Find scan marks before it writes their matches out: 64 words of
/// match bits per column.
const SCAN_BLOCK_ROWS: usize = 64 * BITS_PER_WORD;
const BITS_PER_WORD: usize = u64::BITS as usize;

/// A pool string's answer in [`FindScan::string_hits`]: not read yet, then
/// whether it matches.
const STRING_UNREAD: u8 = 0;
const STRING_MISSES: u8 = 1;
const STRING_MATCHES: u8 = 2;

/// One Find scan over a sheet's columns, a block of rows at a time: each
/// column marks its matching rows in a bitset, then the block's matches are
/// written row by row, so the list comes out row-major without a sort.
struct FindScan<'a> {
    store: &'a CellStore,
    data: &'a SheetData,
    find: &'a FindQuery,
    /// The searched columns that the sheet has, in ascending order. A column
    /// listed twice is searched twice, as before.
    columns: Vec<u32>,
    /// Each pool string's answer, read once per scan.
    string_hits: Vec<u8>,
    /// Match bits of the current block, [`SCAN_BLOCK_ROWS`] bits per column.
    marks: Vec<u64>,
    cache: MatchCache,
    out: Vec<u32>,
}

impl<'a> FindScan<'a> {
    fn new(
        store: &'a CellStore,
        data: &'a SheetData,
        find: &'a FindQuery,
        columns: &[u32],
    ) -> Self {
        let mut columns: Vec<u32> = columns
            .iter()
            .copied()
            .filter(|&column| (column as usize) < data.cells.n_cols())
            .collect();
        columns.sort_unstable();
        let words = columns.len() * (SCAN_BLOCK_ROWS / BITS_PER_WORD);
        Self {
            store,
            data,
            find,
            columns,
            string_hits: vec![STRING_UNREAD; store.strings.len()],
            marks: vec![0; words],
            cache: MatchCache::new(),
            out: Vec::new(),
        }
    }

    /// Marks the matching cells of `rows` in each column.
    fn mark_block(&mut self, rows: Range<usize>) {
        for slot in 0..self.columns.len() {
            let column = self.columns[slot] as usize;
            let words = slot * (SCAN_BLOCK_ROWS / BITS_PER_WORD);
            match self.data.cells.dense_column(column) {
                Some(dense) => self.mark_dense(dense.raw_slices(), column, rows.clone(), words),
                None => self.mark_cells(column, rows.clone(), words),
            }
        }
    }

    /// [`Self::mark_block`] for a dense column, from its kind bytes and
    /// payloads: a literal is answered from them, a formula or calculated
    /// cell takes the cell path.
    fn mark_dense(&mut self, cells: RawCells<'_>, column: usize, rows: Range<usize>, words: usize) {
        let base = column * self.data.cells.row_count();
        let start = rows.start;
        for row in rows {
            let (raw, payload) = (cells.kinds[row], cells.payloads[row]);
            let matched = match self.literal_matches(raw, payload) {
                Some(matched) => matched,
                None => self.cell_matches(base + row),
            };
            let offset = row - start;
            self.marks[words + offset / BITS_PER_WORD] |=
                u64::from(matched) << (offset % BITS_PER_WORD);
        }
    }

    /// [`Self::mark_block`] for a column that is not dense, cell by cell.
    fn mark_cells(&mut self, column: usize, rows: Range<usize>, words: usize) {
        let base = column * self.data.cells.row_count();
        let start = rows.start;
        for row in rows {
            let matched = self.cell_matches(base + row);
            let offset = row - start;
            self.marks[words + offset / BITS_PER_WORD] |=
                u64::from(matched) << (offset % BITS_PER_WORD);
        }
    }

    fn cell_matches(&mut self, index: usize) -> bool {
        let cell = FilterCell {
            data: self.data,
            store: self.store,
            index,
        };
        self.find.cell_matches(cell, &mut self.cache)
    }

    /// The answer for a literal cell of a dense column, from its raw kind
    /// byte and payload; `None` for a formula or calculated cell. A literal
    /// shows its value under either Look in.
    #[inline]
    fn literal_matches(&mut self, raw: u8, payload: u64) -> Option<bool> {
        match raw {
            KIND_STRING => Some(self.string_matches(payload_str_id(payload))),
            KIND_NUMBER => Some(self.find.number_matches(payload_num(payload))),
            KIND_BOOL => Some(
                self.find
                    .matches_text(boolean_text(payload_num(payload) != 0.0)),
            ),
            KIND_EMPTY => Some(false),
            _ => None,
        }
    }

    /// Whether pool string `id` matches, read once per scan.
    #[inline]
    fn string_matches(&mut self, id: u32) -> bool {
        let Some(&known) = self.string_hits.get(id as usize) else {
            return false;
        };
        if known != STRING_UNREAD {
            return known == STRING_MATCHES;
        }
        let matched = string_from_pool_ref(&self.store.strings, id)
            .is_some_and(|text| self.find.matches_text(text));
        self.string_hits[id as usize] = if matched {
            STRING_MATCHES
        } else {
            STRING_MISSES
        };
        matched
    }

    /// Writes the block's matches from `start` out row by row, each row's in
    /// column order, and clears the block's marks.
    fn emit_block(&mut self, start: usize) {
        let words_per_column = SCAN_BLOCK_ROWS / BITS_PER_WORD;
        for word in 0..words_per_column {
            let any = (0..self.columns.len()).fold(0, |any, slot| {
                any | self.marks[slot * words_per_column + word]
            });
            let mut rows = any;
            while rows != 0 {
                let bit = rows.trailing_zeros() as usize;
                rows &= rows - 1;
                let row = u32_from_usize(start + word * BITS_PER_WORD + bit);
                self.emit_row(row, word, bit);
            }
        }
        self.marks.fill(0);
    }

    /// Writes `row`'s matches, at `bit` of `word` in each column's marks.
    fn emit_row(&mut self, row: u32, word: usize, bit: usize) {
        let words_per_column = SCAN_BLOCK_ROWS / BITS_PER_WORD;
        for (slot, &column) in self.columns.iter().enumerate() {
            if self.marks[slot * words_per_column + word] & (1 << bit) != 0 {
                self.out.extend_from_slice(&[row, column]);
            }
        }
    }
}

/// What a text match compares a cell with: the needle, which the caller has
/// lowercased when the match ignores case, and whether it must equal the
/// whole cell. A scan builds it once and passes it to every cell.
#[derive(Clone, Copy)]
pub(crate) struct TextNeedle<'a> {
    pub(crate) text: &'a str,
    pub(crate) case_insensitive: bool,
    pub(crate) whole_cell: bool,
}

impl TextNeedle<'_> {
    /// Whether `hay` matches, as a substring or the whole cell.
    ///
    /// The case-insensitive path is allocation-free for ASCII haystacks — the
    /// overwhelmingly common case for sheet text and formatted numbers —
    /// folding case byte-by-byte in place. It falls back to a heap
    /// `to_lowercase` only for non-ASCII Unicode, where the lowercase mapping
    /// can change length and a byte comparison would be unsound.
    pub(crate) fn matches(self, hay: &str) -> bool {
        let needle = self.text;
        if !self.case_insensitive {
            return if self.whole_cell {
                hay == needle
            } else {
                hay.contains(needle)
            };
        }

        if hay.is_ascii() && needle.is_ascii() {
            let hay_bytes = hay.as_bytes();
            let needle_bytes = needle.as_bytes();
            return if self.whole_cell {
                hay_bytes.eq_ignore_ascii_case(needle_bytes)
            } else {
                ascii_contains_ignore_case(hay_bytes, needle_bytes)
            };
        }

        let lower = hay.to_lowercase();
        if self.whole_cell {
            lower == needle
        } else {
            lower.contains(needle)
        }
    }

    /// Whether a numeric cell's textual form matches. The text is the one
    /// `f64::to_string` gives, written on the stack so a cell does not
    /// allocate.
    pub(crate) fn matches_number(self, value: f64) -> bool {
        // A finite number's text has only digits, `-` and `.`, none of which
        // has a case: a needle with any other character cannot match it, so
        // the number is not written out.
        if value.is_finite() && !self.text.bytes().all(is_number_text_byte) {
            return false;
        }
        self.matches(NumberText::of(value).as_str())
    }
}

/// The answer for a literal cell of a dense column, from its raw kind byte
/// and payload alone; `None` for a formula or calculated cell, which
/// [`cell_matches_text`] reads. Literals never carry the calculated bit, so
/// the raw byte classifies them and their payload is their value.
#[inline]
pub(super) fn literal_matches_text(
    strings: &StringStorage,
    raw: u8,
    payload: u64,
    needle: TextNeedle<'_>,
    cache: &mut MatchCache,
) -> Option<bool> {
    match raw {
        KIND_STRING => Some(cache.matches(strings, payload_str_id(payload), needle)),
        KIND_NUMBER => Some(needle.matches_number(payload_num(payload))),
        KIND_BOOL => Some(needle.matches(boolean_text(payload_num(payload) != 0.0))),
        KIND_EMPTY => Some(false),
        _ => None,
    }
}

/// Case-insensitive ASCII substring test that never allocates. Anchors on the
/// first needle byte so most positions are rejected with a single comparison.
pub(crate) fn ascii_contains_ignore_case(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > hay.len() {
        return false;
    }

    let first = needle[0].to_ascii_lowercase();
    let last_start = hay.len() - needle.len();
    (0..=last_start).any(|i| {
        hay[i].to_ascii_lowercase() == first
            && hay[i..i + needle.len()].eq_ignore_ascii_case(needle)
    })
}

const fn is_number_text_byte(byte: u8) -> bool {
    byte.is_ascii_digit() || byte == b'-' || byte == b'.'
}

/// Number of direct-mapped slots in [`MatchCache`]. A power of two so the slot
/// index is a mask; sized to stay L1-resident while covering common categorical columns.
pub(crate) const MATCH_CACHE_SLOTS: usize = 1024;

/// Direct-mapped cache of string-pool match results for one scan.
///
/// Cells are dictionary-encoded (`str_id` into a shared pool), so a
/// low-cardinality column can reuse matches for cached distinct values.
/// The table is fixed-size and L1-resident: high-cardinality columns simply
/// keep missing and fall through to a direct match, paying only a tag check,
/// so it never allocates per scan or builds an O(pool) table.
pub(crate) struct MatchCache {
    tag: [u32; MATCH_CACHE_SLOTS],
    hit: [bool; MATCH_CACHE_SLOTS],
}

impl MatchCache {
    pub(crate) const fn new() -> Self {
        // `NO_STRING` (u32::MAX) is the empty sentinel: a real pool id never
        // reaches it, so an untouched slot never spuriously reports a hit.
        Self {
            tag: [NO_STRING; MATCH_CACHE_SLOTS],
            hit: [false; MATCH_CACHE_SLOTS],
        }
    }

    /// Match the interned string `id`, reusing a cached result when the slot
    /// still holds this id. `needle` is constant for a given scan.
    /// Inlined so a scan pays only the tag check for a cached id; the text
    /// match stays out of line.
    #[inline]
    pub(super) fn matches(
        &mut self,
        strings: &StringStorage,
        id: u32,
        needle: TextNeedle<'_>,
    ) -> bool {
        let slot = (id as usize) & (MATCH_CACHE_SLOTS - 1);
        if self.tag[slot] == id {
            return self.hit[slot];
        }
        let matched = pool_text_matches(strings, id, needle);
        self.tag[slot] = id;
        self.hit[slot] = matched;
        matched
    }
}

/// Whether the pool text `id` matches `needle`, as [`TextNeedle::matches`]
/// decides.
#[inline(never)]
fn pool_text_matches(strings: &StringStorage, id: u32, needle: TextNeedle<'_>) -> bool {
    string_from_pool_ref(strings, id).is_some_and(|text| needle.matches(text))
}

/// What a Find query compares: plain text, or an Excel wildcard pattern.
enum FindText {
    /// Text without wildcards, lowercased when the search ignores case.
    Plain(String),
    /// A pattern with `*`, `?` or a `~` escape. A search within cell text
    /// has extended it with `*` at both ends.
    Pattern(Wildcard),
}

/// Excel's Find "Look in" choice.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LookIn {
    /// Every cell matches by its value.
    Values,
    /// A formula cell matches by its formula text.
    Formulas,
}

/// Excel's Find options: Match case (unset in `case_insensitive`), Match
/// entire cell contents and Look in.
#[derive(Clone, Copy)]
struct FindSettings {
    case_insensitive: bool,
    whole_cell: bool,
    look_in: LookIn,
}

/// A Find query, parsed once per scan, with its options.
struct FindQuery {
    text: FindText,
    settings: FindSettings,
}

impl FindQuery {
    /// `None` for an empty query, or a pattern that cannot be allocated.
    fn new(query: &str, settings: FindSettings) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        let pattern = Wildcard::parse(query).ok()?;
        let text = if !pattern.has_wildcards() {
            FindText::Plain(if settings.case_insensitive {
                query.to_lowercase()
            } else {
                query.to_owned()
            })
        } else if settings.whole_cell {
            FindText::Pattern(pattern)
        } else {
            FindText::Pattern(pattern.within_text()?)
        };
        Some(Self { text, settings })
    }

    /// The plain text `needle` with this query's case and extent.
    const fn needle<'a>(&self, needle: &'a str) -> TextNeedle<'a> {
        TextNeedle {
            text: needle,
            case_insensitive: self.settings.case_insensitive,
            whole_cell: self.settings.whole_cell,
        }
    }

    /// Whether a number's value text matches, as a value search reads it.
    #[inline]
    fn number_matches(&self, number: f64) -> bool {
        match &self.text {
            FindText::Plain(needle) => self.needle(needle).matches_number(number),
            FindText::Pattern(pattern) => pattern.matches_with_case(
                NumberText::of(number).as_str(),
                !self.settings.case_insensitive,
            ),
        }
    }

    fn matches_text(&self, text: &str) -> bool {
        match &self.text {
            FindText::Plain(needle) => self.needle(needle).matches(text),
            FindText::Pattern(pattern) => {
                pattern.matches_with_case(text, !self.settings.case_insensitive)
            }
        }
    }

    /// Whether `cell` matches: by its formula text when the query looks in
    /// formulas and the cell holds one, otherwise by its value.
    fn cell_matches(&self, cell: FilterCell<'_>, cache: &mut MatchCache) -> bool {
        if self.settings.look_in == LookIn::Formulas {
            if let Some(matched) = with_formula_source(cell, |source| self.matches_text(source)) {
                return matched;
            }
        }
        match &self.text {
            FindText::Plain(needle) => cell_matches_text(cell, self.needle(needle), cache),
            FindText::Pattern(_) => {
                with_value_text(cell, |text| self.matches_text(text)).unwrap_or_default()
            }
        }
    }
}

/// Calls `visit` with the formula text of `cell`, or returns `None` when the
/// cell holds no formula (a value, a reference or a spill).
fn with_formula_source<R>(cell: FilterCell<'_>, visit: impl FnOnce(&str) -> R) -> Option<R> {
    let FilterCell {
        data: sheet,
        store,
        index,
    } = cell;
    if sheet.cells.kind_at(index) != KIND_FORMULA {
        return None;
    }
    let key = key_for_index(sheet, index)?;
    let entry = sheet.formulas.get(key, &store.formula_slots)?;
    entry
        .is_formula()
        .then(|| visit(&entry.source(&store.written_names())))
}

/// Calls `visit` with the text a value search compares for `cell`, the same
/// text [`cell_matches_text`] reads, or returns `None` when the cell is empty
/// or shows a formula's blank result.
fn with_value_text<R>(cell: FilterCell<'_>, visit: impl FnOnce(&str) -> R) -> Option<R> {
    let FilterCell {
        data: sheet,
        store,
        index,
    } = cell;
    let slots = &store.formula_slots;
    match sheet.cells.kind_at(index) {
        KIND_NUMBER => Some(visit(NumberText::of(sheet.cells.num_at(index)).as_str())),
        KIND_BOOL => Some(visit(boolean_text(sheet.cells.num_at(index) != 0.0))),
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots)? {
            FormulaShows::Error(error) => Some(visit(error.sentinel())),
            FormulaShows::Text(id) => string_from_pool_ref(&store.strings, id).map(visit),
            FormulaShows::Bool(value) => Some(visit(boolean_text(value))),
            FormulaShows::Blank => None,
            FormulaShows::Number(number) => Some(visit(NumberText::of(number).as_str())),
        },
        KIND_STRING => {
            string_from_pool_ref(&store.strings, sheet.cells.str_id_at(index)).map(visit)
        }
        KIND_ERROR => cell_error(sheet, index, slots).map(|error| visit(error.sentinel())),
        _ => None,
    }
}

/// Whether `cell` matches `needle` by the text its value shows: a number's
/// or a boolean's text, an error's sentinel, or its string.
pub(super) fn cell_matches_text(
    cell: FilterCell<'_>,
    needle: TextNeedle<'_>,
    cache: &mut MatchCache,
) -> bool {
    let FilterCell {
        data: sheet,
        store,
        index,
    } = cell;
    let strings = &store.strings;
    let slots = &store.formula_slots;
    match sheet.cells.kind_at(index) {
        KIND_NUMBER => needle.matches_number(sheet.cells.num_at(index)),
        KIND_BOOL => needle.matches(boolean_text(sheet.cells.num_at(index) != 0.0)),
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots) {
            Some(FormulaShows::Error(error)) => needle.matches(error.sentinel()),
            Some(FormulaShows::Text(id)) => cache.matches(strings, id, needle),
            Some(FormulaShows::Bool(value)) => needle.matches(boolean_text(value)),
            Some(FormulaShows::Number(number)) => needle.matches_number(number),
            Some(FormulaShows::Blank) | None => false,
        },
        KIND_STRING => cache.matches(strings, sheet.cells.str_id_at(index), needle),
        KIND_ERROR => {
            cell_error(sheet, index, slots).is_some_and(|error| needle.matches(error.sentinel()))
        }
        _ => false,
    }
}
