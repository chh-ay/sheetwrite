//! Find's scan of a sheet: each column marks its matching rows in a
//! bitset, from the column's slices where its cells are plain sources, and
//! the matches are written out row by row. The last scan's matches are kept
//! so a query that narrows it re-reads only them.

use super::formats::{with_find_formats, FindFormats, FormattedText};
use super::number_texts::{
    build_formatted_columns, char_mask, with_number_texts, NumberTexts, TextWalk,
};
use super::*;
use crate::cells::{values_revision, CellStorage};
use crate::convert::{u32_from_usize, u32_halves};

const BITS_PER_WORD: usize = usize_from_u32(u64::BITS);

/// A pool string's answer in [`FindScan::string_hits`]: not read yet, then
/// whether it matches.
const STRING_UNREAD: u8 = 0;
const STRING_MISSES: u8 = 1;
const STRING_MATCHES: u8 = 2;

thread_local! {
    /// The last Find scan's matches, so the next query can re-read only
    /// them when it narrows this one ([`FindMemo::narrows`]).
    static FIND_MEMO: Cell<Option<FindMemo>> = const { Cell::new(None) };
}

/// Find's matches of `find` in `columns` of `sheet` of `store`, as a flat
/// `[row, column, ...]` list, row by row and each row's by column number.
pub(super) fn search(
    store: &CellStore,
    sheet: SheetHandle,
    columns: &[u32],
    find: &FindQuery,
) -> Vec<u32> {
    let Some(data) = store.sheets.get(sheet.index()) else {
        return Vec::new();
    };
    with_find_formats(store, sheet, |formats| {
        if let Some(table) = formats {
            find_formatted_texts_family(store, sheet, table, (columns, find));
        }
        let key = FindKey {
            store: std::ptr::from_ref(store).addr(),
            sheet,
            settings: find.settings,
            revision: values_revision(),
            formats: formats.map_or(0, FindFormats::generation),
        };
        with_number_texts(store, sheet, key.formats, |texts| {
            scan_sheet(
                FindScan::new(store, data, find, columns, (texts, formats)),
                key,
            )
        })
    })
}

/// Marks every searched column of `scan`, narrowing from the last scan's
/// matches when `key` allows, then writes the matches out and keeps them.
fn scan_sheet(mut scan: FindScan<'_>, key: FindKey) -> Vec<u32> {
    let find = scan.find;
    let previous = FIND_MEMO
        .take()
        .filter(|memo| memo.narrows(&key, &scan.columns, find));
    let earlier = previous.as_ref().map(|memo| memo.marks.as_slice());
    for slot in 0..scan.columns.len() {
        scan.mark_column(slot, earlier);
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

/// What the find session has written for a sheet: its number texts, and
/// the number formats of its cells and columns.
type SessionTables<'a> = (Option<&'a NumberTexts>, Option<&'a FindFormats>);

/// What a Find scan's matches hold for: the store and sheet, the settings,
/// the value revision ([`values_revision`]) they were read at, and the
/// generation of the number formats they compared ([`FindFormats::generation`]).
#[derive(Clone, Copy, PartialEq, Eq)]
struct FindKey {
    /// The store's address. A store that takes a freed one's address
    /// starts with a new sheet, which takes a new revision.
    store: usize,
    sheet: SheetHandle,
    settings: FindSettings,
    revision: u64,
    formats: u64,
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

/// One Find scan over a sheet's columns: each column, in the order asked
/// for, marks its matching rows in a bitset, then the matches are written
/// row by row, so the list comes out row-major without a sort. Columns are
/// read in the order asked for, as before, so paged storage sees the same
/// page accesses.
struct FindScan<'a> {
    store: &'a CellStore,
    data: &'a SheetData,
    find: &'a FindQuery,
    /// The sheet's built number texts, when the find bar built them.
    texts: Option<&'a NumberTexts>,
    /// The number formats of the sheet's cells and columns, when the host
    /// sent them; a number in one is compared by the text it shows.
    formats: Option<&'a FindFormats>,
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
    fn new(
        store: &'a CellStore,
        data: &'a SheetData,
        find: &'a FindQuery,
        asked: &[u32],
        (texts, formats): SessionTables<'a>,
    ) -> Self {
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
            texts,
            formats,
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
    ///
    /// With `previous`, an earlier scan's match bits over the same columns,
    /// only the rows it marks are read again; a run of numbers with built
    /// texts where it marks many rows is read whole, which is faster and
    /// finds the same.
    fn mark_column(&mut self, slot: usize, previous: Option<&[u64]>) {
        let cells = &self.data.cells;
        let column = usize_from_u32(self.columns[slot]);
        let base = column * cells.row_count();
        let end = base + cells.row_count();
        let earlier =
            previous.map(|marks| &marks[slot * self.words_per_column..][..self.words_per_column]);
        let chars = self.find.plain_chars;
        if let Some(formats) = self
            .formats
            .filter(|formats| find_column_formatted_family(formats, cells, (column, chars)))
        {
            find_formatted_column_family(self, (slot, formats), earlier);
            return;
        }
        let mut start = base;
        while start < end {
            let run = cells.run(start, end);
            let rows = run.start - base..run.end - base;
            start = run.end;
            // A dense column's slices start at row 0, a paged run's at its own.
            let literal = match cells.dense_column(column) {
                Some(dense) => Some((dense.raw_slices(), 0)),
                None => run.clean_sources().map(|sources| (sources, rows.start)),
            };
            match (earlier, literal) {
                (Some(words), _) => self.mark_narrowed(slot, words, literal, rows),
                (None, Some((sources, first))) => self.mark_run(slot, sources, first, rows),
                (None, None) => self.mark_rows(slot, None, rows.clone(), rows),
            }
        }
    }

    /// Marks the rows of `rows`, one run of the column at `slot`, that
    /// `words`, the last scan's match bits of the column, marks and that
    /// still match; `literal` as [`Self::mark_rows`] reads it.
    fn mark_narrowed(
        &mut self,
        slot: usize,
        words: &[u64],
        literal: Option<(RawCells<'_>, usize)>,
        rows: Range<usize>,
    ) {
        let whole = literal
            .filter(|_| !few_marked(words, &rows))
            .and_then(|(sources, first)| plain_numbers(sources, first, &rows));
        if whole.is_some_and(|numbers| self.mark_texts(slot, numbers)) {
            return;
        }
        let marked = rows_marked(words, rows.clone());
        self.mark_rows(slot, literal, rows, marked);
    }

    /// Marks `rows`, rows of one run of the column at `slot`, from
    /// `literal`: the run's kind bytes and payloads from the given row on,
    /// when its cells are plain sources. A local page that holds no cell
    /// has empty slices: its rows are empty and match nothing. A formula or
    /// calculated cell, and every cell of any other run, takes the cell
    /// path.
    fn mark_rows(
        &mut self,
        slot: usize,
        literal: Option<(RawCells<'_>, usize)>,
        run: Range<usize>,
        rows: impl Iterator<Item = usize>,
    ) {
        let column = usize_from_u32(self.columns[slot]);
        let base = column * self.data.cells.row_count();
        let Some((sources, first)) = literal else {
            for row in rows {
                let matched = self.cell_matches(base + row);
                self.mark(slot, row, matched);
            }
            return;
        };
        let mut walk = self
            .texts
            .and_then(|texts| texts.column(column))
            .map(|texts| texts.walk(run.start));
        // Rows past the slices of a run are empty.
        let held = run.start..run.end.min(first + sources.kinds.len());
        for row in rows.take_while(|row| held.contains(row)) {
            let (raw, payload) = (sources.kinds[row - first], sources.payloads[row - first]);
            let matched = match self.literal_matches(raw, payload, (row, walk.as_mut())) {
                Some(matched) => matched,
                None => self.cell_matches(base + row),
            };
            self.mark(slot, row, matched);
        }
    }

    /// Marks every row of `rows`, one run of the column at `slot` whose
    /// cells are plain sources: `sources`, its kind bytes and payloads from
    /// row `first` on. Rows past its slices are empty.
    fn mark_run(&mut self, slot: usize, sources: RawCells<'_>, first: usize, rows: Range<usize>) {
        if let Some(numbers) = plain_numbers(sources, first, &rows) {
            if self.find.misses_finite_numbers() || self.mark_texts(slot, numbers) {
                return;
            }
        }
        let column = usize_from_u32(self.columns[slot]);
        let base = column * self.data.cells.row_count();
        let held = rows.start - first..sources.kinds.len().min(rows.end - first);
        let (kinds, payloads) = (&sources.kinds[held.clone()], &sources.payloads[held]);
        let mut walk = self
            .texts
            .and_then(|texts| texts.column(column))
            .map(|built| built.walk(rows.start));
        for (row, (&raw, &payload)) in (rows.start..).zip(kinds.iter().zip(payloads)) {
            let matched = match self.literal_matches(raw, payload, (row, walk.as_mut())) {
                Some(matched) => matched,
                None => self.cell_matches(base + row),
            };
            self.mark(slot, row, matched);
        }
    }

    /// Marks the rows of `numbers` of the column at `slot`, every one a
    /// finite number, that match, comparing their built texts alone when
    /// the query is plain and the column's texts are built; whether it
    /// could.
    fn mark_texts(&mut self, slot: usize, numbers: Range<usize>) -> bool {
        let column = usize_from_u32(self.columns[slot]);
        let column_texts = self.texts.and_then(|texts| texts.column(column));
        let Some((needle, built)) = self.find.number_needle().zip(column_texts) else {
            return false;
        };
        let query_mask = char_mask(needle.text.as_bytes());
        let words = &mut self.marks[slot * self.words_per_column..][..self.words_per_column];
        let masks = built.masks(numbers.clone());
        if needle.text.len() == 1 && !needle.whole_cell {
            mark_masks(words, numbers.start, masks, query_mask);
        } else {
            let texts = built.texts(numbers.clone());
            let rows = masks.iter().zip(texts);
            mark_masked_texts(words, numbers.start, rows, query_mask, |text| {
                needle.finite_text_matches(text)
            });
        }
        true
    }

    /// Whether the cell at `row` of `column` matches: a number in a number
    /// format by the text it shows (its kept text in `walk`, else written
    /// now), any other cell as [`Self::cell_matches`] reads it. Under Look
    /// in: Formulas a formula cell is found by its formula.
    fn formatted_cell_matches(
        &mut self,
        formats: &FindFormats,
        column: usize,
        (row, walk): (usize, Option<&mut TextWalk<'_>>),
    ) -> bool {
        let cells = &self.data.cells;
        let index = column * cells.row_count() + row;
        let style = cells.style_at(index);
        if !formats.formatted(style, column) {
            return self.cell_matches(index);
        }
        let number = match cells.kind_at(index) {
            KIND_NUMBER => cells.num_at(index),
            KIND_FORMULA if !formats.look_in_formulas() => {
                match resolve_formula_cell(self.data, index, &self.store.formula_slots) {
                    Some(FormulaShows::Number(number)) => number,
                    Some(_) | None => return self.cell_matches(index),
                }
            }
            _ => return self.cell_matches(index),
        };
        if self
            .find
            .plain_chars
            .is_some_and(|chars| formats.rules_out(style, column, chars))
        {
            return false;
        }
        let kept = walk
            .filter(|_| cells.kind_at(index) == KIND_NUMBER)
            .and_then(|reader| reader.text(row))
            .and_then(|bytes| std::str::from_utf8(bytes).ok());
        if let Some(text) = kept {
            return self.find.matches_text(text);
        }
        match formats.text(number, style, column) {
            Some(FormattedText::Shown(text)) => self.find.matches_text(&text),
            Some(FormattedText::Filled) => self.find.matches_fill(),
            None => self.cell_matches(index),
        }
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

    /// The answer for a literal cell of a plain run at `row`, from its raw
    /// kind byte and payload, a number by its built text in `walk` when it
    /// has one; `None` for a formula or calculated cell. A literal shows
    /// its value under either Look in.
    #[inline]
    fn literal_matches(
        &mut self,
        raw: u8,
        payload: u64,
        (row, walk): (usize, Option<&mut TextWalk<'_>>),
    ) -> Option<bool> {
        match raw {
            KIND_STRING => Some(self.string_matches(payload_str_id(payload))),
            KIND_NUMBER => Some(
                self.find
                    .built_number_matches(payload_num(payload), || walk?.text(row)),
            ),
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
        // Each slot keyed by its column number, so the plain `u64` sort the
        // engine already holds orders them; a keyed sort would add its own
        // copy of the sort code (about 6 KB).
        let mut keys: Vec<u64> = (0u32..)
            .zip(&self.columns)
            .map(|(slot, &column)| (u64::from(column) << u32::BITS) | u64::from(slot))
            .collect();
        keys.sort_unstable();
        let mut numbers = Vec::with_capacity(keys.len());
        let mut order = Vec::with_capacity(keys.len());
        for &key in &keys {
            let (column, slot) = u32_halves(key);
            numbers.push(column);
            order.push(usize_from_u32(slot));
        }
        let count = self
            .marks
            .iter()
            .map(|word| usize_from_u32(word.count_ones()))
            .sum::<usize>();
        // Each match is written, then kept by moving past it only when the
        // column's bit is set, so the loop does not branch on it; the last
        // pair written past the matches is cut off.
        let mut out = vec![0; count * 2 + 2];
        let mut written = 0;
        // One word of each column, in column order.
        let mut row_words = vec![0; order.len()];
        for word in 0..self.words_per_column {
            let mut any_column = 0;
            for (held, &slot) in row_words.iter_mut().zip(&order) {
                *held = self.marks[slot * self.words_per_column + word];
                any_column |= *held;
            }
            let first_row = u32_from_usize(word * BITS_PER_WORD);
            // Each row's matches in column order.
            for bit in set_bits(any_column) {
                written = write_row(
                    &mut out,
                    written,
                    (first_row + bit, bit),
                    &row_words,
                    &numbers,
                );
            }
        }
        out.truncate(written);
        out
    }
}

/// Marks every row of the column at `slot` of `scan`, one of whose cells
/// may show a number in a number format of `formats`, cell by cell: such a
/// number by the text it shows, any other cell as the cell path reads it.
/// With `earlier`, only the rows it marks are read again. The text family's
/// code: formats are set only while that family is resident, and the
/// primary module carries none of this path.
#[inline(never)]
fn find_formatted_column_family(
    scan: &mut FindScan<'_>,
    (slot, formats): (usize, &FindFormats),
    earlier: Option<&[u64]>,
) {
    let column = usize_from_u32(scan.columns[slot]);
    let rows = scan.data.cells.row_count();
    let built = scan.texts.and_then(|texts| texts.column(column));
    let mut walk = built.map(|texts| texts.walk(0));
    // A row's kept text is the text it is compared by, formatted or not, so
    // a query of a number's characters reads its mask, and its text only
    // when the mask holds every character. A row without a mask keeps no
    // text (or one without digits) and takes the cell path.
    let find = scan.find;
    let quick = built.zip(find.number_needle()).map(|(texts, needle)| {
        let query_mask = char_mask(needle.text.as_bytes());
        let mask_decides = needle.text.len() == 1 && !needle.whole_cell;
        (texts.masks(0..rows), query_mask, mask_decides, needle)
    });
    let mut mark_row = |scan: &mut FindScan<'_>, row: usize| {
        let matched = match quick {
            Some((masks, query_mask, mask_decides, needle)) if masks[row] != 0 => {
                masks[row] & query_mask == query_mask
                    && (mask_decides
                        || walk
                            .as_mut()
                            .and_then(|reader| reader.text(row))
                            .is_some_and(|text| needle.finite_text_matches(text)))
            }
            _ => scan.formatted_cell_matches(formats, column, (row, walk.as_mut())),
        };
        scan.mark(slot, row, matched);
    };
    match earlier {
        Some(words) => rows_marked(words, 0..rows).for_each(|row| mark_row(scan, row)),
        None => (0..rows).for_each(|row| mark_row(scan, row)),
    }
}

/// Whether a cell of `column` may show a number in a number format: the
/// column has one, or one of its cells carries a style that has one, and
/// the query (of `chars`) holds no character its format can't show. A
/// paged column's styles are not read up front: it may. The text family's
/// code, as formats are set only while it is resident.
#[inline(never)]
fn find_column_formatted_family(
    formats: &FindFormats,
    cells: &CellStorage,
    (column, chars): (usize, Option<u128>),
) -> bool {
    if !formats.column_may_format(column) {
        return false;
    }
    let rows = cells.row_count();
    // A number whose format rules out a character of the query matches no
    // more than its stored number does: that query holds a character no
    // number's own text holds.
    let compared = |style: u32| {
        formats.formatted(style, column)
            && !chars.is_some_and(|query| formats.rules_out(style, column, query))
    };
    if !formats.any_style_shows() {
        return compared(0);
    }
    match cells.dense_column(column) {
        Some(dense) if rows > 0 => dense
            .styles(0..=rows - 1)
            .iter()
            .any(|&style| compared(style)),
        Some(_) => false,
        None => true,
    }
}

/// Before a search of `columns` for `find`: writes the texts of the
/// formatted columns it would format
/// ([`build_formatted_columns`]). The text family's code: formats are set
/// only while that family is resident.
#[inline(never)]
fn find_formatted_texts_family(
    store: &CellStore,
    sheet: SheetHandle,
    formats: &FindFormats,
    (columns, find): (&[u32], &FindQuery),
) {
    let chars = find.plain_chars;
    let needed = |column: usize| {
        columns.contains(&u32_from_usize(column))
            && !chars.is_some_and(|query| formats.rules_out(0, column, query))
    };
    build_formatted_columns(store, sheet, formats, needed);
}

/// Sets the bit of each row from `first` on whose mask in `masks` holds
/// `query_mask`'s one character: a one-character needle matches exactly
/// the texts that hold it.
fn mark_masks(words: &mut [u64], first: usize, masks: &[u16], query_mask: u16) {
    for (row, &mask) in (first..).zip(masks) {
        words[row.div_euclid(BITS_PER_WORD)] |=
            u64::from(mask & query_mask != 0) << row.rem_euclid(BITS_PER_WORD);
    }
}

/// Sets the bit of each row from `first` on whose text `matches`, reading
/// a text only when its mask holds every character of the needle's mask.
fn mark_masked_texts<'t>(
    words: &mut [u64],
    first: usize,
    rows: impl Iterator<Item = (&'t u16, &'t [u8])>,
    query_mask: u16,
    matches: impl Fn(&[u8]) -> bool,
) {
    for (row, (&mask, text)) in (first..).zip(rows) {
        let matched = mask & query_mask == query_mask && matches(text);
        words[row.div_euclid(BITS_PER_WORD)] |= u64::from(matched) << row.rem_euclid(BITS_PER_WORD);
    }
}

/// Writes the matches of `row`, bit `bit` of `row_words`, one word per
/// column of `numbers`, into `out` from `written` on, without branching on
/// each column's bit; returns where the next match goes.
#[inline]
fn write_row(
    out: &mut [u32],
    written: usize,
    (row, bit): (u32, u32),
    row_words: &[u64],
    numbers: &[u32],
) -> usize {
    let mut next = written;
    for (&held, &column) in row_words.iter().zip(numbers) {
        out[next] = row;
        out[next + 1] = column;
        next += 2 * usize_from_u32(u32::from(held & (1 << bit) != 0));
    }
    next
}

/// The rows of `rows`, one run of plain sources (`sources`, its kind bytes
/// and payloads from row `first` on), that its slices hold, when every one
/// is a finite number; rows past its slices are empty.
fn plain_numbers(sources: RawCells<'_>, first: usize, rows: &Range<usize>) -> Option<Range<usize>> {
    const EXPONENT: u64 = 0x7ff0_0000_0000_0000;
    let held = rows.start - first..sources.kinds.len().min(rows.end - first);
    let numbers = sources.kinds[held.clone()]
        .iter()
        .all(|&kind| kind == KIND_NUMBER)
        && sources.payloads[held.clone()]
            .iter()
            .all(|&bits| bits & EXPONENT != EXPONENT);
    numbers.then(|| rows.start..rows.start + held.len())
}

/// Whether `words`, one bit per row of a column, marks few enough of
/// `rows` (an eighth, counted by whole words) that reading only those is
/// faster than reading them all.
fn few_marked(words: &[u64], rows: &Range<usize>) -> bool {
    let first_word = rows.start.div_euclid(BITS_PER_WORD);
    let last_word = rows.end.div_ceil(BITS_PER_WORD).min(words.len());
    let marked: usize = words[first_word..last_word]
        .iter()
        .map(|word| usize_from_u32(word.count_ones()))
        .sum();
    marked * 8 < rows.len()
}

/// The rows of `rows` that `words`, one bit per row of a column, marks.
fn rows_marked(words: &[u64], rows: Range<usize>) -> impl Iterator<Item = usize> + '_ {
    let first_word = rows.start.div_euclid(BITS_PER_WORD);
    let last_word = rows.end.div_ceil(BITS_PER_WORD).min(words.len());
    (first_word..last_word)
        .flat_map(move |word| {
            set_bits(words[word]).map(move |bit| word * BITS_PER_WORD + usize_from_u32(bit))
        })
        .filter(move |row| rows.contains(row))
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
