//! The `filterRows` rules: picked values, text and number tests, custom
//! and month filters, and the row masks they build for one column.

use super::*;

/// Longest picked-value list still scanned linearly: below this, building a
/// lookup costs more than the comparisons it saves.
const VALUE_SET_LINEAR_MAX: usize = 8;

/// Sentinel the view layer sends for a picked `TRUE`. The `\0` prefix keeps it
/// distinct from a cell that holds the text `TRUE`.
const VALUE_SET_TRUE: &str = "\0TRUE";

/// Sentinel for a picked `FALSE`; see [`VALUE_SET_TRUE`].
const VALUE_SET_FALSE: &str = "\0FALSE";
const VALUE_SET_FALSE_BIT: u8 = 1;
const VALUE_SET_TRUE_BIT: u8 = 2;

/// Picked values of one "values" filter column, prepared once per scan.
///
/// The row loop then answers membership without comparing the cell with every
/// picked value: numeric picks use binary search and text picks use a hash set.
/// A literal text cell is answered by its pool id alone: the pool holds each
/// text once, so the cell holds a picked text exactly when its id is one of
/// the picked texts' ids. `Linear` keeps the scan up to [`VALUE_SET_LINEAR_MAX`].
pub(super) enum ValueSet<'a> {
    Linear,
    Lookup {
        /// Picked numbers as bit patterns, sorted for binary search. `-0.0` is
        /// stored as `0.0` and NaN picks are dropped — exactly the values `f64`
        /// equality can match.
        numbers: Vec<u64>,
        /// The picked texts, built on the first cell that needs them: only
        /// formula results and paged cells are compared as text.
        texts: OnceCell<FxHashSet<&'a str>>,
        /// Pool ids of the picked texts that the string pool holds.
        ids: PoolIdStamps,
        /// Picked booleans, as the two bits above.
        bools: u8,
    },
}

impl<'a> ValueSet<'a> {
    fn build(picked_numbers: &[f64], picked_texts: &[String], strings: &StringStorage) -> Self {
        if picked_numbers.len() + picked_texts.len() <= VALUE_SET_LINEAR_MAX {
            return ValueSet::Linear;
        }

        let mut numbers: Vec<u64> = picked_numbers
            .iter()
            .filter(|value| !value.is_nan())
            .map(|value| (if *value == 0.0 { 0.0 } else { *value }).to_bits())
            .collect();

        numbers.sort_unstable();
        numbers.dedup();

        let mut ids = PoolIdStamps::new();
        let mut bools = 0u8;

        for picked in picked_texts {
            match picked.as_str() {
                VALUE_SET_TRUE => bools |= VALUE_SET_TRUE_BIT,
                VALUE_SET_FALSE => bools |= VALUE_SET_FALSE_BIT,
                _ => {}
            }

            if let Some(id) = strings.find(picked) {
                ids.insert(id);
            }
        }

        ValueSet::Lookup {
            numbers,
            texts: OnceCell::new(),
            ids,
            bools,
        }
    }

    /// Whether `cell`, of resolved `kind` (1 number, 2 text, 3 logical),
    /// holds a picked value. `numbers` and `texts` are the picks the set was
    /// built from.
    fn holds(&self, cell: FilterCell<'_>, kind: u8, numbers: &[f64], texts: &'a [String]) -> bool {
        let FilterCell { data, store, index } = cell;
        let slots = &store.formula_slots;
        match self {
            ValueSet::Linear => match kind {
                CLASS_NUMBER => numeric_cell_value(data, index, slots)
                    .is_some_and(|value| numbers.contains(&value)),
                CLASS_TEXT => resolved_text(data, &store.strings, index, slots)
                    .is_some_and(|text| texts.iter().any(|picked| picked == text)),
                CLASS_BOOL => boolean_cell_value(data, index, slots).is_some_and(|value| {
                    let expected = if value {
                        VALUE_SET_TRUE
                    } else {
                        VALUE_SET_FALSE
                    };
                    texts.iter().any(|picked| picked == expected)
                }),
                _ => false,
            },
            ValueSet::Lookup {
                numbers: picked_numbers,
                texts: picked_texts,
                bools,
                ..
            } => match kind {
                CLASS_NUMBER => numeric_cell_value(data, index, slots).is_some_and(|value| {
                    let normalized = if value == 0.0 { 0.0 } else { value };
                    picked_numbers.binary_search(&normalized.to_bits()).is_ok()
                }),
                CLASS_TEXT => {
                    resolved_text(data, &store.strings, index, slots).is_some_and(|text| {
                        picked_texts
                            .get_or_init(|| texts.iter().map(String::as_str).collect())
                            .contains(text)
                    })
                }
                CLASS_BOOL => boolean_cell_value(data, index, slots)
                    .is_some_and(|value| bools & boolean_bit(value) != 0),
                _ => false,
            },
        }
    }
}

/// The bit of a picked boolean in [`ValueSet::Lookup`].
const fn boolean_bit(value: bool) -> u8 {
    if value {
        VALUE_SET_TRUE_BIT
    } else {
        VALUE_SET_FALSE_BIT
    }
}

/// Filter kinds of [`CellStore::filter_rows_multi`]; its doc says what each keeps.
const FILTER_VALUES: u8 = 0;
pub(super) const FILTER_CONTAINS: u8 = 1;
const FILTER_COMPARE: u8 = 2;
const FILTER_EMPTY: u8 = 3;
const FILTER_NON_EMPTY: u8 = 4;
const FILTER_CUSTOM: u8 = 5;
const FILTER_MONTHS: u8 = 6;

/// The flat filter arguments of [`CellStore::filter_rows_multi`], as
/// JavaScript passes them.
pub(super) struct FilterInput<'a> {
    pub(super) kinds: &'a [u8],
    pub(super) flags: &'a [u8],
    pub(super) nums: &'a [f64],
    pub(super) num_counts: &'a [u32],
    pub(super) text_counts: &'a [u32],
    pub(super) value_nums: &'a [f64],
    pub(super) value_texts: &'a [String],
}

impl<'a> FilterInput<'a> {
    /// One rule per filter, or `None` when a custom filter's criterion does
    /// not parse.
    pub(super) fn rules(&self, strings: &StringStorage) -> Option<Vec<FilterRule<'a>>> {
        let mut rules = Vec::with_capacity(self.kinds.len());
        let (mut num_offset, mut text_offset) = (0usize, 0usize);
        for (i, &kind) in self.kinds.iter().enumerate() {
            let num_count = self.num_counts.get(i).copied().unwrap_or_default() as usize;
            let text_count = self.text_counts.get(i).copied().unwrap_or_default() as usize;
            let numbers = self
                .value_nums
                .get(num_offset..num_offset.saturating_add(num_count))
                .unwrap_or_default();
            let texts = self
                .value_texts
                .get(text_offset..text_offset.saturating_add(text_count))
                .unwrap_or_default();
            let flag = self.flags.get(i).copied().unwrap_or_default();
            rules.push(match kind {
                FILTER_VALUES => FilterRule::Values {
                    keeps_blank: flag & 1 != 0,
                    set: ValueSet::build(numbers, texts, strings),
                    numbers,
                    texts,
                },
                FILTER_CONTAINS => {
                    let needle = self
                        .value_texts
                        .get(text_offset)
                        .map(String::as_str)
                        .unwrap_or_default();
                    let case_insensitive = flag == 0;
                    FilterRule::Contains {
                        needle: contains_needle(needle, case_insensitive),
                        case_insensitive,
                        cache: Box::new(MatchCache::new()),
                    }
                }
                FILTER_COMPARE => FilterRule::Compare {
                    op: flag,
                    value: self.nums.get(i).copied().unwrap_or_default(),
                },
                FILTER_EMPTY => FilterRule::Empty,
                FILTER_NON_EMPTY => FilterRule::NonEmpty,
                // Each text of a custom filter is a COUNTIF criterion.
                FILTER_CUSTOM => FilterRule::Custom {
                    any: flag & 1 != 0,
                    criteria: texts
                        .iter()
                        .map(|text| Criterion::parse(Value::text(text.as_str())).ok())
                        .collect::<Option<Vec<_>>>()?,
                },
                FILTER_MONTHS => FilterRule::Months(numbers),
                _ => FilterRule::Never,
            });
            num_offset = num_offset.saturating_add(num_count);
            text_offset = text_offset.saturating_add(text_count);
        }
        Some(rules)
    }
}

/// What one column filter of [`CellStore::filter_rows_multi`] keeps, parsed
/// once per scan.
pub(super) enum FilterRule<'a> {
    /// The picked values, from `numbers` and `texts`; `keeps_blank` also
    /// keeps empty cells.
    Values {
        keeps_blank: bool,
        set: ValueSet<'a>,
        numbers: &'a [f64],
        texts: &'a [String],
    },
    /// Text that contains `needle`. A match that ignores case gets `needle`
    /// lowercased, as [`matches_needle`] expects and `filterRows` passes it.
    /// The cache is boxed: it is large and the other rules are small.
    Contains {
        needle: Cow<'a, str>,
        case_insensitive: bool,
        cache: Box<MatchCache>,
    },
    /// Numbers compared with `value`; [`compare_number`] maps the `op` code.
    Compare {
        op: u8,
        value: f64,
    },
    Empty,
    NonEmpty,
    /// COUNTIF criteria; with `any` a row meets one of them, else all.
    Custom {
        any: bool,
        criteria: Vec<Criterion>,
    },
    /// Dates in these months (1 to 12) of any year.
    Months(&'a [f64]),
    /// An unknown kind keeps no row.
    Never,
}

/// One cell that a filter or Find reads: the sheet, the store that owns it
/// and the cell's index in the sheet's column-major storage.
#[derive(Clone, Copy)]
pub(super) struct FilterCell<'a> {
    pub(super) data: &'a SheetData,
    pub(super) store: &'a CellStore,
    pub(super) index: usize,
}

impl FilterRule<'_> {
    /// Whether the cell passes, read through the general cell accessors, so
    /// formulas, errors and paged storage resolve as everywhere else.
    fn keeps(&mut self, cell: FilterCell<'_>) -> bool {
        let FilterCell { data, store, index } = cell;
        let slots = &store.formula_slots;
        match self {
            FilterRule::Values {
                keeps_blank,
                set,
                numbers,
                texts,
            } => {
                let kind = resolved_kind(data, index, slots);
                (kind == CLASS_EMPTY && *keeps_blank) || set.holds(cell, kind, numbers, texts)
            }
            FilterRule::Contains {
                needle,
                case_insensitive,
                cache,
            } => cell_matches_text(
                cell,
                TextNeedle {
                    text: needle,
                    case_insensitive: *case_insensitive,
                    whole_cell: false,
                },
                cache,
            ),
            FilterRule::Compare { op, value } => numeric_cell_value(data, index, slots)
                .is_some_and(|number| compare_number(*op, number, *value)),
            FilterRule::Empty => resolved_kind(data, index, slots) == CLASS_EMPTY,
            FilterRule::NonEmpty => resolved_kind(data, index, slots) != CLASS_EMPTY,
            FilterRule::Custom { any, criteria } => {
                let kind = resolved_kind(data, index, slots);
                let test = |criterion: &Criterion| {
                    criterion_matches_cell(data, store, index, kind, criterion)
                };
                if *any {
                    criteria.iter().any(test)
                } else {
                    criteria.iter().all(test)
                }
            }
            FilterRule::Months(months) => numeric_cell_value(data, index, slots)
                .and_then(excel_date_parts)
                .and_then(|date| i32::try_from(date.month).ok())
                .is_some_and(|month| months.contains(&f64::from(month))),
            FilterRule::Never => false,
        }
    }

    /// The answer for a literal cell of a dense column, from its raw kind byte
    /// and payload alone; the same answer [`Self::keeps`] gives. `None` for a
    /// formula or calculated cell, and for rules that always read the cell.
    #[inline]
    fn keeps_literal(&mut self, strings: &StringStorage, raw: u8, payload: u64) -> Option<bool> {
        match self {
            FilterRule::Contains {
                needle,
                case_insensitive,
                cache,
            } => literal_matches_text(
                strings,
                raw,
                payload,
                TextNeedle {
                    text: needle,
                    case_insensitive: *case_insensitive,
                    whole_cell: false,
                },
                cache,
            ),
            FilterRule::Values {
                keeps_blank,
                set:
                    ValueSet::Lookup {
                        numbers,
                        ids,
                        bools,
                        ..
                    },
                ..
            } => match raw {
                KIND_STRING => Some(ids.contains(payload_str_id(payload))),
                KIND_NUMBER => {
                    let value = payload_num(payload);
                    let normalized = if value == 0.0 { 0.0 } else { value };
                    Some(numbers.binary_search(&normalized.to_bits()).is_ok())
                }
                KIND_BOOL => Some(*bools & boolean_bit(payload_num(payload) != 0.0) != 0),
                KIND_EMPTY => Some(*keeps_blank),
                _ => None,
            },
            FilterRule::Values {
                set: ValueSet::Linear,
                ..
            }
            | FilterRule::Compare { .. }
            | FilterRule::Empty
            | FilterRule::NonEmpty
            | FilterRule::Custom { .. }
            | FilterRule::Months(_)
            | FilterRule::Never => None,
        }
    }
}

/// A Contains filter's needle: lower-cased once when the match ignores case.
fn contains_needle(needle: &str, case_insensitive: bool) -> Cow<'_, str> {
    if case_insensitive {
        Cow::Owned(needle.to_lowercase())
    } else {
        Cow::Borrowed(needle)
    }
}

/// `cell op value` for the [`FilterRule::Compare`] op codes.
fn compare_number(op: u8, cell: f64, value: f64) -> bool {
    match op {
        0 => cell > value,
        1 => cell >= value,
        2 => cell < value,
        3 => cell <= value,
        4 => cell == value,
        _ => cell != value,
    }
}

/// The rows of `rows`, or of the whole sheet when `None`, whose cell in `column`
/// passes `rule`, in their order. A dense column answers literal cells from
/// their raw slots; every other cell goes through [`FilterRule::keeps`].
pub(super) fn filter_column(
    store: &CellStore,
    data: &SheetData,
    column: usize,
    rule: &mut FilterRule<'_>,
    rows: Option<Vec<u32>>,
) -> Vec<u32> {
    let row_count = data.cells.row_count();
    let base = column * row_count;
    let cell = |row: usize| FilterCell {
        data,
        store,
        index: base + row,
    };
    let Some(dense) = data.cells.dense_column(column) else {
        return keep_rows(row_count, rows, |row| rule.keeps(cell(row)));
    };

    let RawCells { kinds, payloads } = dense.raw_slices();
    keep_rows(row_count, rows, |row| {
        let literal = match (kinds.get(row), payloads.get(row)) {
            (Some(&raw), Some(&payload)) => rule.keeps_literal(&store.strings, raw, payload),
            _ => None,
        };
        match literal {
            Some(kept) => kept,
            None => rule.keeps(cell(row)),
        }
    })
}

/// The rows that `keeps` accepts: of `0..row_count` when `rows` is `None`,
/// else of `rows`, in their order.
fn keep_rows(
    row_count: usize,
    rows: Option<Vec<u32>>,
    mut keeps: impl FnMut(usize) -> bool,
) -> Vec<u32> {
    let Some(mut kept) = rows else {
        return keep_all_rows(row_count, keeps);
    };
    kept.retain(|&row| keeps(row as usize));
    kept
}

/// Rows of one output mask in [`keep_all_rows`]: one bit of a `u64` each.
const MASK_ROWS: usize = 64;

/// The rows of `0..row_count` that `keeps` accepts, ascending. The answers of
/// each 64 rows go into a bit mask, and only then are the kept rows pushed: a
/// branch on each answer mispredicts on every kept row of a filter that keeps
/// rows scattered over the sheet. On 1,000,000 rows of seven cities, a
/// native contains filter takes about half the time of a branch per row
/// (2.6 ms against 4.9 ms).
pub(super) fn keep_all_rows(row_count: usize, mut keeps: impl FnMut(usize) -> bool) -> Vec<u32> {
    let mut kept = Vec::new();
    for block_start in (0..row_count).step_by(MASK_ROWS) {
        let block_end = (block_start + MASK_ROWS).min(row_count);
        let mut mask = 0u64;
        for row in block_start..block_end {
            mask |= u64::from(keeps(row)) << (row - block_start);
        }
        while mask != 0 {
            kept.push((block_start + mask.trailing_zeros() as usize) as u32);
            mask &= mask - 1;
        }
    }
    kept
}
