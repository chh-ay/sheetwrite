//! Find and text matching: the needle a scan compares cells with, the match
//! cache over the string pool, and the `search` export.

use super::*;

pub(crate) mod formats;
mod number_texts;
mod scan;

/// What Find keeps between the searches of one store. The host holds one for
/// each store, so that grids on one page can't change each other's.
#[derive(Default)]
pub struct FindSession {
    /// The number formats of each searched sheet; none while the find bar is closed.
    formats: Vec<formats::FindFormats>,
    /// The number texts of the sheet the find bar searches.
    texts: Option<number_texts::NumberTexts>,
    /// The last scan's matches, so that a query that narrows it reads only them.
    last_scan: Option<scan::FindMemo>,
}

impl std::fmt::Debug for FindSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FindSession")
            .finish_non_exhaustive()
    }
}

impl FindSession {
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn search(
        &mut self,
        store: &CellStore,
        sheet: u32,
        columns: &[u32],
        query: &str,
        case_insensitive: bool,
        whole_cell: bool,
        formulas: bool,
    ) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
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

        scan::search(self, store, (handle, columns), &find)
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
        self.finite_text_matches(text.as_str().as_bytes())
    }

    /// Whether `hay`, a finite number's text, matches a needle of only
    /// number-text bytes. Digits, `-` and `.` have no case, so the bytes
    /// compare as they are.
    #[inline]
    fn finite_text_matches(self, hay: &[u8]) -> bool {
        let needle = self.text.as_bytes();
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
    // One byte, as the first keystroke types: every byte is compared,
    // without a branch on each.
    if rest.is_empty() {
        return hay
            .iter()
            .fold(0, |found, &byte| found | u8::from(byte == first))
            != 0;
    }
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
    /// The plain text's ASCII characters ([`formats::ascii_set`]); `None`
    /// for a pattern, whose wildcards make characters optional.
    plain_chars: Option<u128>,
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
        let plain_chars = match &text {
            FindText::Plain(needle) => Some(formats::ascii_set(needle)),
            FindText::Pattern(_) => None,
        };
        Some(Self {
            text,
            settings,
            number_needle,
            plain_chars,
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

    /// The needle of a plain query of only number-text bytes, which a
    /// finite number's text matches byte for byte.
    fn number_needle(&self) -> Option<TextNeedle<'_>> {
        match &self.text {
            FindText::Plain(needle) if self.number_needle => Some(self.needle(needle)),
            FindText::Plain(_) | FindText::Pattern(_) => None,
        }
    }

    /// Whether no finite number can match: a plain query with a character
    /// that no finite number's text has.
    const fn misses_finite_numbers(&self) -> bool {
        matches!(self.text, FindText::Plain(_)) && !self.number_needle
    }

    /// [`Self::number_matches`] for a number whose text `built` may give:
    /// a finite number's text written ahead by the find bar, which a plain
    /// query of number-text bytes compares without writing it again.
    #[inline]
    fn built_number_matches<'t>(
        &self,
        number: f64,
        built: impl FnOnce() -> Option<&'t [u8]>,
    ) -> bool {
        let built_text = match &self.text {
            FindText::Plain(needle) if self.number_needle => built().map(|text| (needle, text)),
            FindText::Plain(_) | FindText::Pattern(_) => None,
        };
        match built_text {
            Some((needle, text)) => self.needle(needle).finite_text_matches(text),
            None => self.number_matches(number),
        }
    }

    /// Whether a cell Excel fills with `#`, a date it cannot show, matches:
    /// as Excel's Find reads it, a plain query of only `#`, as a part of the
    /// cell and never the whole cell, whatever the fill's length.
    fn matches_fill(&self) -> bool {
        matches!(&self.text, FindText::Plain(needle) if needle.bytes().all(|byte| byte == b'#'))
            && !self.settings.whole_cell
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
    Some(visit(&entry.source(&store.written_names())))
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
            FormulaShows::Error(error) => Some(visit(error.shown_text())),
            FormulaShows::Text(id) => string_from_pool_ref(&store.strings, id).map(visit),
            FormulaShows::Bool(value) => Some(visit(boolean_text(value))),
            FormulaShows::Blank => None,
            FormulaShows::Number(number) => Some(visit(NumberText::of(number).as_str())),
        },
        KIND_STRING => {
            string_from_pool_ref(&store.strings, sheet.cells.str_id_at(index)).map(visit)
        }
        KIND_ERROR => cell_error(sheet, index, slots).map(|error| visit(error.shown_text())),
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
            Some(FormulaShows::Error(error)) => needle.matches(error.shown_text()),
            Some(FormulaShows::Text(id)) => cache.matches(strings, id, needle),
            Some(FormulaShows::Bool(value)) => needle.matches(boolean_text(value)),
            Some(FormulaShows::Number(number)) => needle.matches_number(number),
            Some(FormulaShows::Blank) | None => false,
        },
        KIND_STRING => cache.matches(strings, sheet.cells.str_id_at(index), needle),
        KIND_ERROR => {
            cell_error(sheet, index, slots).is_some_and(|error| needle.matches(error.shown_text()))
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
