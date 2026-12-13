//! Find and text matching: the needle a scan compares cells with, the match
//! cache over the string pool, and the `search` export.

use super::*;
use crate::cells::values_revision;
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
        let key = FindKey {
            store: std::ptr::from_ref(self).addr(),
            sheet,
            settings,
            revision: values_revision(),
        };
        let mut scan = FindScan::new(self, data, &find, columns);
        let previous = FIND_MEMO
            .take()
            .filter(|memo| memo.narrows(&key, &scan.columns, &find));
        match previous {
            Some(memo) => scan.mark_narrowed(&memo.marks),
            None => {
                for slot in 0..scan.columns.len() {
                    scan.mark_column(slot);
                }
            }
        }
        let found = scan.emit();
        if let FindText::Plain(needle) = &find.text {
            FIND_MEMO.set(Some(FindMemo {
                key,
                columns: scan.columns,
                needle: needle.clone(),
                marks: scan.marks,
            }));
        }
        found
    }
}

thread_local! {
    /// The last Find scan's matches, so the next query can re-read only
    /// them when it narrows this one ([`FindMemo::narrows`]).
    static FIND_MEMO: Cell<Option<FindMemo>> = const { Cell::new(None) };
}

/// What a Find scan's matches hold for: the store and sheet, the settings,
/// and the value revision ([`values_revision`]) they were read at.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FindKey {
    /// The store's address. A store that takes a freed one's address
    /// starts with a new sheet, which takes a new revision.
    store: usize,
    sheet: usize,
    settings: FindSettings,
    revision: u64,
}

/// A Find scan's matches, kept for the next query.
struct FindMemo {
    key: FindKey,
    /// The searched columns, as the scan kept them.
    columns: Vec<u32>,
    /// The plain text searched for, as compared (lowercased when the
    /// search ignores case).
    needle: String,
    /// The scan's match bits, by column and row.
    marks: Vec<u64>,
}

impl FindMemo {
    /// Whether `find`, over `columns` at `key`, finds only cells these
    /// matches hold. Nothing a cell shows changed since (the same value
    /// revision), and both queries are plain text with the same settings,
    /// not the whole cell, the new one holding the old one: a text that
    /// holds the new one holds the old one. A formula whose text changes (a
    /// renamed sheet or table) is recalculated, which takes a new revision
    /// too, so a search in formulas narrows the same way.
    fn narrows(&self, key: &FindKey, columns: &[u32], find: &FindQuery) -> bool {
        let FindText::Plain(needle) = &find.text else {
            return false;
        };
        self.key == *key
            && !key.settings.whole_cell
            && needle.contains(self.needle.as_str())
            && self.columns == columns
    }
}

const BITS_PER_WORD: usize = usize_from_u32(u64::BITS);

/// A pool string's answer in [`FindScan::string_hits`]: not read yet, then
/// whether it matches.
const STRING_UNREAD: u8 = 0;
const STRING_MISSES: u8 = 1;
const STRING_MATCHES: u8 = 2;

/// One Find scan over a sheet's columns: each column, in the order asked
/// for, marks its matching rows in a bitset, then the matches are written
/// row by row, so the list comes out row-major without a sort. Columns are
/// read in the order asked for, as before, so paged storage sees the same
/// page accesses.
struct FindScan<'a> {
    store: &'a CellStore,
    data: &'a SheetData,
    find: &'a FindQuery,
    /// The searched columns that the sheet has, in the order asked for. A
    /// column listed twice is searched and listed twice, as before.
    columns: Vec<u32>,
    /// Each pool string's answer, read once per scan.
    string_hits: Vec<u8>,
    /// Words of match bits per column: one bit per row.
    words_per_column: usize,
    /// Match bits, `words_per_column` words per entry of `columns`.
    marks: Vec<u64>,
    cache: MatchCache,
}

impl<'a> FindScan<'a> {
    fn new(store: &'a CellStore, data: &'a SheetData, find: &'a FindQuery, asked: &[u32]) -> Self {
        let columns: Vec<u32> = asked
            .iter()
            .copied()
            .filter(|&column| usize_from_u32(column) < data.cells.n_cols())
            .collect();
        let words_per_column = data.cells.row_count().div_ceil(BITS_PER_WORD);
        let marks = vec![0; columns.len() * words_per_column];
        Self {
            store,
            data,
            find,
            columns,
            string_hits: vec![STRING_UNREAD; store.strings.len()],
            words_per_column,
            marks,
            cache: MatchCache::new(),
        }
    }

    /// Marks the matching rows of the column at `slot`, run by run: a run
    /// of plain sources is answered from its kind bytes and payloads, any
    /// other cell by the cell path.
    fn mark_column(&mut self, slot: usize) {
        let cells = &self.data.cells;
        let column = usize_from_u32(self.columns[slot]);
        let base = column * cells.row_count();
        let end = base + cells.row_count();
        let mut start = base;
        while start < end {
            let run = cells.run(start, end);
            let rows = run.start - base..run.end - base;
            // A dense column's slices start at row 0, a paged run's at its own.
            let literal = match cells.dense_column(column) {
                Some(dense) => Some((dense.raw_slices(), 0)),
                None => run.clean_sources().map(|sources| (sources, rows.start)),
            };
            match literal {
                Some((sources, first)) => self.mark_sources(slot, sources, first, rows),
                None => self.mark_cells(slot, base, rows),
            }
            start = run.end;
        }
    }

    /// Marks `rows` of the column at `slot` from `sources`, its kind bytes
    /// and payloads from row `first` on. A local page that holds no cell has
    /// empty slices: its rows are empty and match nothing. A formula or
    /// calculated cell takes the cell path.
    fn mark_sources(
        &mut self,
        slot: usize,
        sources: RawCells<'_>,
        first: usize,
        rows: Range<usize>,
    ) {
        let base = usize_from_u32(self.columns[slot]) * self.data.cells.row_count();
        for row in rows {
            let Some(&raw) = sources.kinds.get(row - first) else {
                break;
            };
            let payload = sources.payloads[row - first];
            let matched = match self.literal_matches(raw, payload) {
                Some(matched) => matched,
                None => self.cell_matches(base + row),
            };
            self.mark(slot, row, matched);
        }
    }

    /// Marks `rows` of the column at `slot` cell by cell.
    fn mark_cells(&mut self, slot: usize, base: usize, rows: Range<usize>) {
        for row in rows {
            let matched = self.cell_matches(base + row);
            self.mark(slot, row, matched);
        }
    }

    /// Marks the cells of `previous`, an earlier scan's match bits over the
    /// same columns, that still match.
    fn mark_narrowed(&mut self, previous: &[u64]) {
        let data = self.data;
        let rows = data.cells.row_count();
        for slot in 0..self.columns.len() {
            let column = usize_from_u32(self.columns[slot]);
            let dense = data
                .cells
                .dense_column(column)
                .map(|dense| dense.raw_slices());
            let base = column * rows;
            let mut run: Option<CellRun<'_>> = None;
            let words = &previous[slot * self.words_per_column..][..self.words_per_column];
            let marked = words.iter().enumerate().flat_map(|(word, &bits)| {
                set_bits(bits).map(move |bit| word * BITS_PER_WORD + usize_from_u32(bit))
            });
            for row in marked {
                let matched = self.recheck(dense, &mut run, base, row);
                self.mark(slot, row, matched);
            }
        }
    }

    /// Whether the cell at `row` of the column from `base` matches: from
    /// `dense`, the column's slices, or from the paged run that holds it,
    /// for a literal source; by the cell path otherwise.
    fn recheck(
        &mut self,
        dense: Option<RawCells<'_>>,
        run: &mut Option<CellRun<'a>>,
        base: usize,
        row: usize,
    ) -> bool {
        let index = base + row;
        let literal = if let Some(cells) = dense {
            self.literal_matches(cells.kinds[row], cells.payloads[row])
        } else {
            self.paged_literal_matches(run, base, index)
        };
        literal.unwrap_or_else(|| self.cell_matches(index))
    }

    /// The answer for the paged cell at `index` of the column from `base`
    /// when its source is a literal, read from `run` or the run that now
    /// holds it; `None` for any other cell.
    fn paged_literal_matches(
        &mut self,
        run: &mut Option<CellRun<'a>>,
        base: usize,
        index: usize,
    ) -> Option<bool> {
        let end = base + self.data.cells.row_count();
        let covering = run
            .filter(|current| current.contains(index))
            .unwrap_or_else(|| self.data.cells.run(index, end));
        *run = Some(covering);
        // A calculated value sits only over an empty or formula source, so
        // a literal source is what the cell shows.
        let (kind, payload) = covering.source(index);
        if !matches!(kind, KIND_STRING | KIND_NUMBER | KIND_BOOL) {
            return None;
        }
        self.literal_matches(kind, payload)
    }

    #[inline]
    fn mark(&mut self, slot: usize, row: usize, matched: bool) {
        self.marks[slot * self.words_per_column + row.div_euclid(BITS_PER_WORD)] |=
            u64::from(matched) << row.rem_euclid(BITS_PER_WORD);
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
        let slot = usize_from_u32(id);
        let Some(&known) = self.string_hits.get(slot) else {
            return false;
        };
        if known != STRING_UNREAD {
            return known == STRING_MATCHES;
        }
        let matched = string_from_pool_ref(&self.store.strings, id)
            .is_some_and(|text| self.find.matches_text(text));
        self.string_hits[slot] = if matched {
            STRING_MATCHES
        } else {
            STRING_MISSES
        };
        matched
    }

    /// The marked cells as a flat `[row, column, ...]` list, row by row and
    /// each row's by column number.
    fn emit(&self) -> Vec<u32> {
        let mut order: Vec<usize> = (0..self.columns.len()).collect();
        order.sort_by_key(|&slot| self.columns[slot]);
        let count = self
            .marks
            .iter()
            .map(|word| usize_from_u32(word.count_ones()))
            .sum::<usize>();
        let mut out = Vec::with_capacity(count * 2);
        for word in 0..self.words_per_column {
            let column_word = |slot: usize| self.marks[slot * self.words_per_column + word];
            let any_column = order.iter().fold(0, |any, &slot| any | column_word(slot));
            let first_row = u32_from_usize(word * BITS_PER_WORD);
            // Each row's matches in column order.
            let cells = set_bits(any_column).flat_map(|bit| {
                let in_row = order
                    .iter()
                    .filter(move |&&slot| column_word(slot) & (1 << bit) != 0);
                in_row.map(move |&slot| (first_row + bit, slot))
            });
            for (row, slot) in cells {
                out.extend_from_slice(&[row, self.columns[slot]]);
            }
        }
        out
    }
}

/// The positions of the set bits of `bits`, lowest first.
fn set_bits(bits: u64) -> impl Iterator<Item = u32> {
    let mut left = bits;
    std::iter::from_fn(move || {
        let bit = (left != 0).then(|| left.trailing_zeros())?;
        left &= left - 1;
        Some(bit)
    })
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
        self.number_text_matches(value)
    }

    /// [`Self::matches_number`] for a needle of only number-text bytes, or
    /// a number that is not finite.
    #[inline]
    fn number_text_matches(self, value: f64) -> bool {
        let text = NumberText::of(value);
        if !value.is_finite() {
            return self.matches(text.as_str());
        }
        // Digits, `-` and `.` have no case, so a finite number compares its
        // bytes as they are.
        let (hay, needle) = (text.as_str().as_bytes(), self.text.as_bytes());
        if self.whole_cell {
            return hay == needle;
        }
        contains_bytes(hay, needle)
    }
}

/// Whether `needle` occurs in `hay`, for the short texts of numbers: each
/// start is tested on its first byte, and the rest compared byte by byte,
/// without a call per position.
#[inline]
fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let starts = hay.len().saturating_sub(rest.len());
    (0..starts).any(|start| {
        hay[start] == first
            && rest
                .iter()
                .zip(&hay[start + 1..])
                .all(|(wanted, found)| wanted == found)
    })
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
#[derive(Clone, Copy, PartialEq, Eq)]
struct FindSettings {
    case_insensitive: bool,
    whole_cell: bool,
    look_in: LookIn,
}

/// A Find query, parsed once per scan, with its options.
struct FindQuery {
    text: FindText,
    settings: FindSettings,
    /// Whether the plain text holds only the bytes a finite number's text
    /// can (digits, `-` and `.`): no finite number matches any other.
    number_needle: bool,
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
        let number_needle =
            matches!(&text, FindText::Plain(needle) if needle.bytes().all(is_number_text_byte));
        Some(Self {
            text,
            settings,
            number_needle,
        })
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
            FindText::Plain(_) if number.is_finite() && !self.number_needle => false,
            FindText::Plain(needle) => self.needle(needle).number_text_matches(number),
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

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
