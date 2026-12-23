//! Lookup argument validation and exact/approximate matching.
//!
//! A lookup range of literal sources is searched where it is stored: each
//! entry is read from its kind byte and payload, and text from the string
//! pool, so no copy of the range is built. When several formulas read one
//! range, its search state lives in pass state, indexed by range group. So do
//! the results of such a range with formulas in it, once they are settled. Any
//! other range is evaluated into values for that one lookup.

use std::cell::OnceCell;
use std::cmp::Ordering;
use std::ops::Range;

use crate::cells::{payload_num, CellStorage, RawCells};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::types::{
    string_from_pool_ref, FormulaError, FormulaResult, StringStorage, Value, KIND_BOOL, KIND_ERROR,
    KIND_NUMBER, KIND_STRING,
};

use super::analysis::{lookup_pattern_end_family, lookup_pattern_family, LookupPattern};
use super::argument::{Argument, Reference};
use super::criteria::{sum_range_extent, WildcardPattern};
use super::info::error_number;
use super::lift::LiftedCall;
use super::settled_columns::SettledRange;
use super::value::{case_hash, differ_only_in_case, number_from_value};
use sheetwrite_base::compare_texts;

mod search;
mod states;
#[cfg(test)]
pub(super) use search::ENTRIES_INDEXED;
#[cfg(test)]
mod search_tests;

pub(crate) use search::SearchState;
use search::{find_match, find_stored_number, Fallback, Occurrence, PagedList, Search};
pub(crate) use states::KnownList;
pub(crate) use states::LookupRangeState;
pub(crate) use states::LookupStates;
pub(crate) use states::RememberedLists;

/// A position, a count or a mode. Excel rounds it down, so `CHOOSE(1.5,…)`
/// picks the first choice and a row of -0.1 is as wrong as one of -1.
pub(super) fn integer_arg(value: &Value) -> Result<i32, FormulaError> {
    let number = number_from_value(value)?.floor();
    if number < f64::from(i32::MIN) || number > f64::from(i32::MAX) {
        return Err(FormulaError::Value);
    }
    Ok(number as i32)
}

/// How far below a whole number Excel still takes a position as that number.
const SHORT_OF_WHOLE: f64 = 1.0 / 4_194_304.0;
/// The same for zero.
const SHORT_OF_ZERO: f64 = 1.0 / 8_388_608.0;

/// The position or size that INDEX, VLOOKUP, HLOOKUP and SEQUENCE read
/// ([`almost_whole`]). CHOOSE and OFFSET cut exactly, with [`integer_arg`].
pub(super) fn position_arg(value: &Value) -> Result<i32, FormulaError> {
    integer_arg(&Value::Number(almost_whole(number_from_value(value)?)))
}

/// `number` rounded down, so -0.5 is -1, but a sum such as 2.9999999 is 3.
/// DATE and TIME read their parts this way too.
pub(super) fn almost_whole(number: f64) -> f64 {
    let below = number.floor();
    let above = below + 1.0;
    let forgiven = if above == 0.0 {
        SHORT_OF_ZERO
    } else {
        SHORT_OF_WHOLE
    };
    if above - number < forgiven {
        above
    } else {
        below
    }
}

/// A 1-based position, rounded down, as a 0-based index.
pub(super) fn positive_index(value: &Value) -> Result<usize, FormulaError> {
    let index = integer_arg(value)?;
    if index <= 0 {
        return Err(FormulaError::Value);
    }
    Ok(index as usize - 1)
}

/// Which part of a lookup range holds the search list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ListPart {
    /// The whole range in row-major order (`MATCH`, `XMATCH`, `XLOOKUP`).
    Whole = 0,
    /// Column 0, top to bottom (`VLOOKUP`).
    FirstColumn = 1,
    /// Row 0, left to right (`HLOOKUP`).
    FirstRow = 2,
}

/// Where XLOOKUP found its key: the position in its lookup array, none when
/// the key is missing, the array's written length, and whether the array is a
/// column, so a return range gives the row at that position.
pub(super) struct XlookupFound {
    position: Option<usize>,
    len: usize,
    down: bool,
}

/// The rows and columns of its return range that XLOOKUP gives.
pub(super) struct XlookupBlock {
    pub(super) rows: Range<usize>,
    pub(super) columns: Range<usize>,
}

impl XlookupFound {
    /// The block of a return range of `rows` by `columns` that belongs to the
    /// key, or `None` for a missing key. A return range that doesn't fit the
    /// lookup array is `#VALUE!` either way.
    pub(super) fn block(
        &self,
        rows: usize,
        columns: usize,
    ) -> Result<Option<XlookupBlock>, FormulaError> {
        // One cell fits any row or column, and returns all of it.
        let is_one_cell = self.len == 1 && (rows == 1 || columns == 1);
        let length = if self.down { rows } else { columns };
        if !is_one_cell && (self.len == 1 || length != self.len) {
            return Err(FormulaError::Value);
        }

        Ok(self.position.map(|position| {
            if is_one_cell {
                XlookupBlock {
                    rows: 0..rows,
                    columns: 0..columns,
                }
            } else if self.down {
                XlookupBlock {
                    rows: position..position + 1,
                    columns: 0..columns,
                }
            } else {
                XlookupBlock {
                    rows: 0..rows,
                    columns: position..position + 1,
                }
            }
        }))
    }
}

#[derive(Clone, Copy)]
struct LookupQuery<'a> {
    key: &'a Value,
    search: Search,
}

impl LookupQuery<'_> {
    /// A key that is no text matches exactly in place of a pattern.
    const fn without_pattern(mut self) -> Self {
        if let Search::Regex(occurrence) = self.search {
            self.search = Search::Scan(Fallback::Nothing, occurrence);
        }
        self
    }
}

/// One list entry, borrowed from storage or from a value.
#[derive(Clone, Copy, Debug)]
enum Entry<'a> {
    Blank,
    Number(f64),
    Text(&'a str),
    Bool(bool),
    Error(FormulaError),
}

/// A typed error cell's error, or `None` for an empty cell: the kinds a lookup
/// list's hot `match` leaves to its default arm. Out of line so that `match`
/// keeps three explicit kinds. A fourth (`KIND_ERROR`) gave the exact
/// number scan a second jump table, and lookups ran 1–4% slower on
/// JavaScriptCore.
#[inline(never)]
fn error_or_blank(kind: u8, payload: u64) -> Option<FormulaError> {
    (kind == KIND_ERROR).then(|| FormulaError::from_calculated_or_value_error(payload))
}

impl<'a> Entry<'a> {
    pub(super) fn of(value: &'a Value) -> Self {
        match value {
            Value::Blank => Self::Blank,
            Value::Number(number) => Self::Number(*number),
            Value::Text(text) => Self::Text(text),
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Error(error) => Self::Error(*error),
        }
    }

    /// A stored literal: the same value `literal_cell_value` builds.
    #[inline]
    fn literal(strings: &'a StringStorage, kind: u8, payload: u64) -> Self {
        match kind {
            KIND_NUMBER => {
                let number = payload_num(payload);
                if number.is_finite() {
                    Self::Number(number)
                } else {
                    Self::Error(FormulaError::Num)
                }
            }
            KIND_STRING => string_from_pool_ref(strings, crate::cells::payload_str_id(payload))
                .map_or(Self::Error(FormulaError::Ref), Self::Text),
            KIND_BOOL => Self::Bool(payload_num(payload) != 0.0),
            _ => error_or_blank(kind, payload).map_or(Self::Blank, Self::Error),
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::Number(_) => 0,
            Self::Text(_) => 1,
            Self::Bool(_) => 2,
            Self::Error(_) => 3,
            Self::Blank => 4,
        }
    }

    const fn same_type(self, other: Self) -> bool {
        self.rank() == other.rank()
    }
}

/// Excel's order for lookups. Only entries of one type are equal, so 0 finds
/// neither an empty cell nor FALSE.
fn compare(left_entry: Entry<'_>, right_entry: Entry<'_>) -> Ordering {
    match (left_entry, right_entry) {
        // No entry is NaN: storage reads one as `#NUM!`.
        (Entry::Number(left), Entry::Number(right)) => {
            left.partial_cmp(&right).unwrap_or(Ordering::Equal)
        }
        (Entry::Text(left), Entry::Text(right)) => compare_texts(left, right),
        (Entry::Bool(left), Entry::Bool(right)) => left.cmp(&right),
        (Entry::Error(left), Entry::Error(right)) => error_number(left).cmp(&error_number(right)),
        _ => left_entry.rank().cmp(&right_entry.rank()),
    }
}

/// What every search reads: a list's length and its entries by position.
/// Each list type gets its own copy of the searches, so the dense loops
/// stay as tight as they are without paged sheets.
trait SearchList {
    fn len(&self) -> usize;

    /// The length as the formula writes it. Entries from `len` on are empty.
    fn written_len(&self) -> usize;

    fn entry(&self, position: usize) -> Entry<'_>;

    /// Dense storage has a faster scan than an entry per position.
    fn find_number(&self, key: f64, occurrence: Occurrence) -> Option<usize> {
        occurrence.find(
            self.len(),
            |position| matches!(self.entry(position), Entry::Number(number) if number == key),
        )
    }
}

/// A search list: a dense range's literal sources read in place, or values.
/// Matching on the list kind per entry keeps one copy of every search.
enum ListView<'a> {
    /// Entry `i` is the slot `first + i * step` of a dense sheet's sources.
    Storage {
        kinds: &'a [u8],
        payloads: &'a [u64],
        strings: &'a StringStorage,
        first: usize,
        step: usize,
        len: usize,
        written_len: usize,
    },
    /// Entry `i` is `values[i * step]`.
    Values {
        values: &'a [Value],
        step: usize,
        len: usize,
        written_len: usize,
    },
}

impl SearchList for ListView<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Storage { len: count, .. } | Self::Values { len: count, .. } => *count,
        }
    }

    fn written_len(&self) -> usize {
        match self {
            Self::Storage { written_len, .. } | Self::Values { written_len, .. } => *written_len,
        }
    }

    #[inline]
    fn entry(&self, position: usize) -> Entry<'_> {
        match self {
            Self::Storage {
                kinds,
                payloads,
                strings,
                first,
                step,
                ..
            } => {
                let index = first + position * step;
                Entry::literal(strings, kinds[index], payloads[index])
            }
            Self::Values { values, step, .. } => Entry::of(&values[position * step]),
        }
    }

    fn find_number(&self, key: f64, occurrence: Occurrence) -> Option<usize> {
        match self {
            Self::Storage {
                kinds,
                payloads,
                first,
                step,
                len: count,
                ..
            } => {
                let cells = *first..first + (count - 1) * step + 1;
                find_stored_number(
                    RawCells {
                        kinds: &kinds[cells.clone()],
                        payloads: &payloads[cells],
                    },
                    *step,
                    key,
                    occurrence,
                )
            }
            Self::Values { values, step, .. } => occurrence.find(
                self.len(),
                |position| matches!(&values[position * step], Value::Number(number) if *number == key),
            ),
        }
    }
}

/// A clamped range of literal sources, on a dense sheet or a loaded paged
/// one, which lookups read in place. `first` is the slot of its top-left
/// cell.
#[derive(Clone, Copy)]
pub(crate) struct StorageRange {
    pub(super) sheet: SheetHandle,
    pub(super) first: usize,
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) row_count: usize,
}

impl StorageRange {
    /// Where the entries of `part` stand in the sheet's cells, column after
    /// column: the first one, the distance between two, and their number.
    const fn entries(&self, part: ListPart) -> (usize, usize, usize) {
        let (step, count) = match part {
            ListPart::FirstColumn => (1, self.rows),
            ListPart::FirstRow => (self.row_count, self.columns),
            ListPart::Whole if self.rows == 1 => (self.row_count, self.columns),
            ListPart::Whole => (1, self.rows * self.columns),
        };
        (self.first, step, count)
    }
}

use super::clipped_range::ClippedRange;
use super::matrix::{optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_BYTES};
use super::shortened::{Reduction, ShortArray};
use super::{bool_from_value, EvalAt, EvalPass};
use crate::calc::{Ast, Func};
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FORMULA_RECURSION_LIMIT, LITERAL_KIND_BITS};

/// A lookup argument: a range read in place, or the values of anything else.
enum LookupArg {
    Storage {
        range: StorageRange,
        known: KnownList,
        written: WrittenShape,
    },
    /// The settled results of a range several formulas read.
    Settled {
        settled: SettledRange,
        known: KnownList,
        written: WrittenShape,
    },
    Values {
        rows: usize,
        columns: usize,
        values: Vec<Value>,
        written: WrittenShape,
        /// One value that is neither a reference nor an array, such as `SUM(A5)`.
        is_plain_value: bool,
    },
}

/// Whether the formula itself says that a call looks for an equal entry, from
/// the first one on.
fn searches_from_top(func: Func, arguments: &[Ast]) -> bool {
    let is = |index: usize, numbers: &[f64]| match arguments.get(index) {
        Some(Ast::Num(number)) => numbers.contains(number),
        Some(Ast::Bool(is_true)) => numbers.contains(&f64::from(u8::from(*is_true))),
        _ => false,
    };
    let is_omitted = |index: usize| matches!(arguments.get(index), None | Some(Ast::Missing));

    match func {
        // Left empty, it is 0; left out, 1.
        Func::Match => is(2, &[0.0]) || matches!(arguments.get(2), Some(Ast::Missing)),
        Func::XMatch | Func::XLookup => {
            let mode = if func == Func::XMatch { 2 } else { 4 };
            (is_omitted(mode) || is(mode, &[0.0, 2.0]))
                && (is_omitted(mode + 1) || is(mode + 1, &[1.0]))
        }
        _ => false,
    }
}

/// The shape of a lookup argument as the formula writes it: `A:A` has 1,048,576
/// rows, however many the sheet stores.
#[derive(Clone, Copy)]
struct WrittenShape {
    rows: usize,
    columns: usize,
    /// The sheet of a reference; computed values are never larger than stored.
    sheet: Option<SheetHandle>,
}

impl WrittenShape {
    const fn of(range: CellRange) -> Self {
        Self {
            rows: (range.row_end - range.row_start) as usize + 1,
            columns: (range.col_end - range.col_start) as usize + 1,
            sheet: Some(range.sheet),
        }
    }

    const fn len(self, part: ListPart) -> usize {
        match part {
            ListPart::FirstColumn => self.rows,
            ListPart::FirstRow => self.columns,
            // `A:XFD` has more cells than a 32-bit `usize` counts.
            ListPart::Whole => self.rows.saturating_mul(self.columns),
        }
    }
}

impl From<ShortArray> for LookupArg {
    fn from(
        ShortArray {
            mut matrix,
            written,
        }: ShortArray,
    ) -> Self {
        Self::Values {
            rows: matrix.rows,
            columns: matrix.columns,
            values: std::mem::take(&mut matrix.values),
            written: WrittenShape {
                rows: written.rows,
                columns: written.columns,
                sheet: None,
            },
            is_plain_value: false,
        }
    }
}

impl LookupArg {
    const fn shape(&self) -> (usize, usize) {
        match self {
            Self::Storage { range, .. } => (range.rows, range.columns),
            Self::Settled { settled, .. } => (settled.rows, settled.columns),
            Self::Values { rows, columns, .. } => (*rows, *columns),
        }
    }

    const fn written(&self) -> WrittenShape {
        match self {
            Self::Storage { written, .. }
            | Self::Settled { written, .. }
            | Self::Values { written, .. } => *written,
        }
    }

    /// The value at `row` and `column`; `None` outside the written shape.
    fn cell(&self, store: &CellStore, row: usize, column: usize) -> Option<Value> {
        let (rows, columns) = self.shape();
        if row >= rows || column >= columns {
            let written = self.written();
            if row >= written.rows || column >= written.columns {
                return None;
            }

            return written.sheet.map(|sheet| store.unstored_cell(sheet));
        }

        match self {
            Self::Storage { range, .. } => {
                let cells = &store.sheets[range.sheet].cells;
                let index = range.first + column * range.row_count + row;
                let (kind, payload) = match cells.dense_sources() {
                    Some(sources) => {
                        let RawCells { kinds, payloads } = sources.raw();
                        (kinds[index], payloads[index])
                    }
                    None => cells.source_at(index),
                };
                Some(super::literal_cell_value(&store.strings, kind, payload))
            }
            Self::Settled { settled, .. } => {
                let RawCells { kinds, payloads } = settled.raw();
                let index = row * columns + column;
                let (kind, payload) = (kinds[index], payloads[index]);
                Some(super::literal_cell_value(&store.strings, kind, payload))
            }
            Self::Values { values, .. } => values.get(row * columns + column).cloned(),
        }
    }

    /// Whether the argument is a plain value, in which `MATCH`, `VLOOKUP` and
    /// `HLOOKUP` find nothing. Text that isn't a number is `#VALUE!` there.
    fn is_plain_value(&self) -> Result<bool, FormulaError> {
        let Self::Values {
            values,
            is_plain_value: true,
            ..
        } = self
        else {
            return Ok(false);
        };

        for value in values {
            number_from_value(value)?;
        }

        Ok(true)
    }

    fn value(&self, store: &CellStore, position: usize) -> Option<Value> {
        let (_, columns) = self.shape();
        self.cell(store, position.div_euclid(columns), position % columns)
    }
}

/// A `VLOOKUP` or `HLOOKUP` call with its key and table read.
struct TableLookup {
    /// The part of the table that holds the keys.
    part: ListPart,
    key: Value,
    table: LookupArg,
    is_plain_value: bool,
}

impl TableLookup {
    /// The value in the 1-based column or row `number`, beside the key in the
    /// `found` row or column.
    fn value(&self, store: &CellStore, number: i32, found: usize) -> Result<Value, FormulaError> {
        let index = usize::try_from(number)
            .ok()
            .and_then(|position| position.checked_sub(1))
            .ok_or(FormulaError::Value)?;

        let cell = if self.part == ListPart::FirstColumn {
            self.table.cell(store, found, index)
        } else {
            self.table.cell(store, index, found)
        };
        cell.ok_or(FormulaError::Ref)
    }
}

impl CellStore {
    /// `INDEX`, `MATCH`, `XMATCH`, `VLOOKUP`, `HLOOKUP` and `XLOOKUP`. See
    /// `eval_func_family` for why families live in out-of-line `*_family`
    /// handlers.
    #[inline(never)]
    pub(super) fn eval_lookup_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        self.eval_lookup(func, arguments, at, pass)
            .unwrap_or_else(Value::Error)
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
    )]
    fn eval_lookup(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        let scalar =
            |ast: &Ast, pass: &mut EvalPass<'_>| self.eval_ast(ast, sheet, pass, depth + 1);
        match func {
            Func::Index => Ok(self.eval_index(arguments, sheet, pass, depth)),
            Func::Match => {
                if !(2..=3).contains(&arguments.len()) {
                    return Err(FormulaError::Value);
                }
                let key = classic_key(scalar(&arguments[0], pass))?;
                let lookup = self.searched_list(func, arguments, at.deeper(), pass)?;
                let (lookup_rows, lookup_cols) = lookup.shape();
                if lookup_rows != 1 && lookup_cols != 1 {
                    return Err(FormulaError::Na);
                }
                let is_plain_value = lookup.is_plain_value()?;
                // Left empty, as in `MATCH(4,A1:A6,)`, it is 0; left out, 1.
                // Only its sign counts: 0.5 and 5 are 1.
                let mode = arguments
                    .get(2)
                    .map(|argument| scalar(argument, pass))
                    .map_or(Ok(1.0), |value| number_from_value(&value))?;
                let search = if mode > 0.0 {
                    Search::LastNotAbove
                } else if mode < 0.0 {
                    Search::LastNotBelow
                } else {
                    Search::exact_or_wildcard(&key)
                };
                if is_plain_value {
                    return Err(FormulaError::Na);
                }

                let query = LookupQuery { key: &key, search };
                self.search_lookup_arg(&lookup, ListPart::Whole, query, pass)
                    .map(position_value)
            }
            Func::XMatch => {
                if !(2..=4).contains(&arguments.len()) {
                    return Err(FormulaError::Value);
                }
                let key = scalar(&arguments[0], pass);
                if let Value::Error(error) = key {
                    return Err(error);
                }
                if matches!(arguments[1], Ast::Missing) {
                    return Err(FormulaError::Value);
                }

                let lookup = self.searched_list(func, arguments, at.deeper(), pass)?;
                let (lookup_rows, lookup_cols) = lookup.shape();
                if lookup_rows != 1 && lookup_cols != 1 {
                    return Err(FormulaError::Value);
                }
                let search = Search::of_modes(
                    optional_ast(arguments, 2).map(|argument| scalar(argument, pass)),
                    optional_ast(arguments, 3).map(|argument| scalar(argument, pass)),
                )?;
                self.search_lookup_arg(
                    &lookup,
                    ListPart::Whole,
                    LookupQuery { key: &key, search },
                    pass,
                )
                .map(position_value)
            }
            Func::VLookup | Func::HLookup => {
                if !(3..=4).contains(&arguments.len()) {
                    return Err(FormulaError::Value);
                }

                let lookup = self.table_lookup(func, arguments, at, pass)?;
                let number = position_arg(&scalar(&arguments[2], pass))?;
                let found = self.search_table(&lookup, arguments.get(3), at, pass)?;
                lookup.value(self, number, found)
            }
            Func::XLookup => {
                let found = self.xlookup_position(arguments, at, pass)?;
                let result = self.lookup_arg(&arguments[2], at.deeper(), ListPart::Whole, pass)?;
                let WrittenShape { rows, columns, .. } = result.written();

                Ok(match found.block(rows, columns)? {
                    Some(block) => result
                        .cell(self, block.rows.start, block.columns.start)
                        .unwrap_or(Value::Error(FormulaError::Ref)),
                    None => optional_ast(arguments, 3)
                        .map_or(Value::Error(FormulaError::Na), |argument| {
                            scalar(argument, pass)
                        }),
                })
            }
            _ => Err(FormulaError::Value),
        }
    }

    /// The key and the table of a `VLOOKUP` or `HLOOKUP` call.
    fn table_lookup(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<TableLookup, FormulaError> {
        let part = if func == Func::VLookup {
            ListPart::FirstColumn
        } else {
            ListPart::FirstRow
        };
        let key = classic_key(self.eval_ast(&arguments[0], at.sheet, pass, at.depth + 1))?;
        let table = self.lookup_arg(&arguments[1], at.deeper(), part, pass)?;
        let is_plain_value = table.is_plain_value()?;

        Ok(TableLookup {
            part,
            key,
            table,
            is_plain_value,
        })
    }

    /// The row where `VLOOKUP`, or the column where `HLOOKUP`, finds its key;
    /// `#N/A` when it finds none.
    fn search_table(
        &self,
        lookup: &TableLookup,
        sorted: Option<&Ast>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<usize, FormulaError> {
        let is_sorted = match sorted {
            Some(argument) => {
                bool_from_value(&self.eval_ast(argument, at.sheet, pass, at.depth + 1))?
            }
            None => true,
        };
        if lookup.is_plain_value {
            return Err(FormulaError::Na);
        }

        let key = &lookup.key;
        let search = if is_sorted {
            Search::LastNotAbove
        } else {
            Search::exact_or_wildcard(key)
        };
        self.search_lookup_arg(
            &lookup.table,
            lookup.part,
            LookupQuery { key, search },
            pass,
        )?
        .ok_or(FormulaError::Na)
    }

    /// `VLOOKUP` or `HLOOKUP` of one key with an array of column or row
    /// `numbers`: one search, then a value for each number. A missing key, or
    /// one number that names no column, is one error for the whole call.
    pub(super) fn lookup_numbers(
        &self,
        call: LiftedCall<'_>,
        numbers: &EvalMatrix,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        if !(3..=4).contains(&call.args.len()) {
            return Err(FormulaError::Value);
        }

        let at = EvalAt::new(call.sheet, call.depth);
        let lookup = self.table_lookup(call.func, call.args, at, pass)?;
        let found = self.search_table(&lookup, call.args.get(3), at, pass)?;
        let values = numbers
            .values
            .iter()
            .map(|number| {
                let whole = position_arg(number).ok().ok_or(FormulaError::Ref)?;
                lookup.value(self, whole, found)
            })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(EvalMatrix::new(numbers.rows, numbers.columns, values))
    }

    /// Where XLOOKUP finds its key in its lookup array, a row or a column,
    /// with the array's length, which its return range must have.
    pub(super) fn xlookup_position(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<XlookupFound, FormulaError> {
        if !(3..=6).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let scalar =
            |ast: &Ast, pass: &mut EvalPass<'_>| self.eval_ast(ast, at.sheet, pass, at.depth + 1);
        let key = scalar(&arguments[0], pass);
        if let Value::Error(error) = key {
            return Err(error);
        }
        if matches!(arguments[1], Ast::Missing | Ast::Lambda(_)) {
            return Err(FormulaError::Value);
        }

        let lookup = self.searched_list(Func::XLookup, arguments, at.deeper(), pass)?;
        let written = lookup.written();
        if written.rows != 1 && written.columns != 1 {
            return Err(FormulaError::Value);
        }

        let search = Search::of_modes(
            optional_ast(arguments, 4).map(|argument| scalar(argument, pass)),
            optional_ast(arguments, 5).map(|argument| scalar(argument, pass)),
        )?;
        let position = self.search_lookup_arg(
            &lookup,
            ListPart::Whole,
            LookupQuery { key: &key, search },
            pass,
        )?;
        Ok(XlookupFound {
            position,
            len: written.len(ListPart::Whole),
            down: written.columns == 1,
        })
    }

    /// XLOOKUP as an array: the row or column of its return range that belongs
    /// to the key, or its fourth argument when the key is missing.
    #[inline(never)]
    pub(super) fn eval_xlookup_array(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let returned = arguments.get(2).ok_or(FormulaError::Value)?;
        let computed = match self.eval_argument(returned, at.deeper(), pass) {
            Argument::Reference(Reference::Range(range)) => {
                let cells = self.xlookup_reference(arguments, range, at, pass);
                return self.argument_matrix(cells, at, pass);
            }
            computed @ (Argument::Reference(Reference::Union(_))
            | Argument::Array(_)
            | Argument::Value(_)) => computed,
        };

        // An error in the key or the lookup array comes before the return
        // range's.
        let found = self.xlookup_position(arguments, at, pass)?;
        let source = self.argument_matrix(computed, at, pass)?;
        let Some(block) = found.block(source.rows, source.columns)? else {
            let fallback = optional_ast(arguments, 3).ok_or(FormulaError::Na)?;
            let cells = self.eval_argument(fallback, at.deeper(), pass);
            return self.argument_matrix(cells, at, pass);
        };

        let values = block
            .rows
            .clone()
            .flat_map(|row| block.columns.clone().map(move |column| (row, column)))
            .filter_map(|(row, column)| source.get(row, column).cloned())
            .collect();
        Ok(EvalMatrix::new(
            block.rows.len(),
            block.columns.len(),
            values,
        ))
    }

    /// The values of an evaluated argument. One value is a 1 × 1 array.
    fn argument_matrix(
        &self,
        argument: Argument,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        match argument {
            Argument::Reference(Reference::Range(range)) => {
                self.eval_range_matrix(range, pass, at.depth + 1)
            }
            Argument::Reference(Reference::Union(_)) => Err(FormulaError::Value),
            Argument::Array(matrix) => Ok(matrix),
            Argument::Value(Value::Error(error)) => Err(error),
            Argument::Value(value) => Ok(EvalMatrix::new(1, 1, vec![value])),
        }
    }

    fn search_lookup_arg(
        &self,
        argument: &LookupArg,
        part: ListPart,
        query: LookupQuery<'_>,
        pass: &mut EvalPass<'_>,
    ) -> Result<Option<usize>, FormulaError> {
        let (Search::Regex(_), Value::Text(text)) = (query.search, query.key) else {
            return self.search_list((argument, part), query.without_pattern(), None, pass);
        };
        let mut pattern = lookup_pattern_family(pass.results, text)?;
        let found = self.search_list((argument, part), query, Some(&mut pattern), pass);

        lookup_pattern_end_family(pass.results, pattern)?;
        found
    }

    /// The list of `count` cells from `first` on, each `step` after the last.
    const fn raw_list<'a>(
        &'a self,
        RawCells { kinds, payloads }: RawCells<'a>,
        (first, step, count): (usize, usize, usize),
        written_len: usize,
    ) -> ListView<'a> {
        ListView::Storage {
            kinds,
            payloads,
            strings: &self.strings,
            first,
            step,
            len: count,
            written_len,
        }
    }

    /// Searches the `part` list of `arg`: in place for a stored range, with
    /// its pass state when several formulas read it.
    fn search_list(
        &self,
        (argument, part): (&LookupArg, ListPart),
        query: LookupQuery<'_>,
        pattern: Option<&mut LookupPattern>,
        pass: &mut EvalPass<'_>,
    ) -> Result<Option<usize>, FormulaError> {
        let search = query.search;
        let key = Entry::of(query.key);
        match argument {
            LookupArg::Storage {
                range,
                known,
                written,
            } => {
                let cells = &self.sheets[range.sheet].cells;
                let entries = range.entries(part);
                let state = pass.results.list_index((*known, part), None);
                let Some(sources) = cells.dense_sources() else {
                    let list = PagedList {
                        cells,
                        strings: &self.strings,
                        first: entries.0,
                        step: entries.1,
                        len: entries.2,
                        written_len: written.len(part),
                    };
                    return find_match(&list, key, search, state, pattern);
                };
                let list = self.raw_list(sources.raw(), entries, written.len(part));
                find_match(&list, key, search, state, pattern)
            }
            LookupArg::Settled {
                settled,
                known,
                written,
            } => {
                let entries = settled.entries(part);
                let list = self.raw_list(settled.raw(), entries, written.len(part));
                let state = pass.results.list_index((*known, part), Some(entries.2));
                find_match(&list, key, search, state, pattern)
            }
            LookupArg::Values {
                rows,
                columns,
                values,
                written,
                ..
            } => {
                // The first column is read in place, every `columns`-th value.
                let (step, count) = match part {
                    ListPart::Whole => (1, values.len()),
                    ListPart::FirstColumn => (
                        *columns,
                        (*rows).min(values.len().div_ceil((*columns).max(1))),
                    ),
                    ListPart::FirstRow => (1, (*columns).min(values.len())),
                };
                if let Some(error) = pending_error(values.iter().step_by(step).take(count)) {
                    return Err(error);
                }

                let list = ListView::Values {
                    values,
                    step,
                    len: count,
                    written_len: written.len(part),
                };
                find_match(&list, key, search, None, pattern)
            }
        }
    }

    /// The list that `MATCH`, `XMATCH` or `XLOOKUP` searches. A search from the
    /// top finds nothing new in many equal entries at the end, so a computed
    /// list comes without them.
    fn searched_list(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<LookupArg, FormulaError> {
        let list = &arguments[1];
        if searches_from_top(func, arguments)
            && range_from_ast(list, self.name_scope(at.sheet)).is_none()
        {
            if let Some(short) = self.shortened_array(Reduction::Repeats, list, at, pass) {
                return Ok(short.into());
            }
        }

        self.lookup_arg(list, at, ListPart::Whole, pass)
    }

    /// The list that `LOOKUP` searches for the last number up to `key`. When
    /// it has no larger one, what stands after the last number doesn't matter:
    /// `LOOKUP(2,1/(A:A<>""),A:A)` finds the last filled row.
    fn last_number_list(
        &self,
        key: &Value,
        list: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<LookupArg, FormulaError> {
        if let Value::Number(largest) = key {
            let short = self.shortened_array(Reduction::Numbers, list, at, pass);
            let is_above =
                |value: &Value| matches!(value, Value::Number(number) if number > largest);
            if let Some(found) = short.filter(|short| !short.matrix.values.iter().any(is_above)) {
                return Ok(found.into());
            }
        }

        self.lookup_arg(list, at, ListPart::Whole, pass)
    }

    /// How this pass finds what it knows about `range`, and whether it reads the
    /// range, or one with the same start, more than once.
    pub(super) fn known_list(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
    ) -> (KnownList, bool) {
        let index = self.graph.index();
        match index.and_then(|known| known.shared_range_group(range)) {
            Some((group, groups)) => (KnownList::Shared(group, groups), true),
            None => (KnownList::Alone(range), pass.results.remember_list(range)),
        }
    }

    /// Reads a lookup argument. A range of literal sources is kept in place,
    /// after the checks `eval_range_matrix` makes; anything else is evaluated
    /// into values for this lookup.
    fn lookup_arg(
        &self,
        ast: &Ast,
        at: EvalAt,
        part: ListPart,
        pass: &mut EvalPass<'_>,
    ) -> Result<LookupArg, FormulaError> {
        let EvalAt { sheet, depth } = at;
        let reference = range_from_ast(ast, self.name_scope(sheet));
        if let Some(range) = reference {
            let written = WrittenShape::of(range);
            let (known, is_repeated) = self.known_list(range, pass);
            let source = match pass.results.list_state(known, part) {
                Some(state) => *state
                    .source
                    .get_or_insert_with(|| self.storage_range(range, depth)),
                None => self.storage_range(range, depth),
            };
            if let Some(range) = source? {
                return Ok(LookupArg::Storage {
                    range,
                    known,
                    written,
                });
            }
            let read_once = || self.settled_range(range, depth, pass);
            if let Some(settled) = is_repeated.then(read_once).flatten() {
                return Ok(LookupArg::Settled {
                    settled,
                    known,
                    written,
                });
            }
        }

        let mut matrix = match reference {
            Some(range) => self.stored_range_matrix(range, pass, depth)?,
            None => match self.eval_dynamic_array(ast, sheet, pass, depth + 1) {
                Some(array) => {
                    let evaluated = array?;
                    evaluated.validate_copies(2)?;
                    evaluated
                }
                // A LAMBDA that isn't called holds nothing to find.
                None if matches!(ast, Ast::Lambda(_)) => EvalMatrix::new(1, 1, vec![Value::Blank]),
                None => match self.eval_ast(ast, sheet, pass, depth + 1) {
                    Value::Error(error) => return Err(error),
                    value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                        EvalMatrix::new(1, 1, vec![value])
                    }
                },
            },
        };
        let is_plain_value = reference.is_none()
            && (matrix.rows, matrix.columns) == (1, 1)
            && self.gives_one_value(ast, at, pass)
            && !self.gives_reference(ast, at, pass);

        let rows = matrix.rows;
        let columns = matrix.columns;
        let values = std::mem::take(&mut matrix.values);
        let computed = WrittenShape {
            rows,
            columns,
            sheet: None,
        };
        let written = reference.map_or(computed, WrittenShape::of);

        Ok(LookupArg::Values {
            rows,
            columns,
            values,
            written,
            is_plain_value,
        })
    }

    /// `range` clamped to the sheet, when every cell is a literal source. A
    /// paged sheet takes [`Self::paged_storage_range`]. The structural, shape
    /// and byte checks and their errors are those of `eval_range_matrix`.
    /// `Ok(None)` is a range with a formula or spill cell, a paged range that
    /// is not fully loaded, one past the sheet's edge, or a depth past the
    /// literal fast path.
    fn storage_range(
        &self,
        range: CellRange,
        depth: usize,
    ) -> Result<Option<StorageRange>, FormulaError> {
        let ClippedRange {
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge,
        } = ClippedRange::of(self, range)?;
        if is_past_edge {
            return Ok(None);
        }

        let sheet = range.sheet;
        let data = &self.sheets[sheet];
        let total = EvalMatrix::validate_reference_shape(rows, columns)?;
        if depth >= FORMULA_RECURSION_LIMIT {
            return Ok(None);
        }
        let Some(sources) = data.cells.dense_sources() else {
            return self.paged_storage_range(sheet, (row_start, col_start), (rows, columns), total);
        };

        let RawCells { kinds, payloads } = sources.raw();
        let mut payload_bytes = total
            .checked_mul(size_of::<Value>())
            .ok_or(FormulaError::Num)?;
        for column in col_start..col_start + columns {
            let column_start = data.cells.index(row_start, column);
            let Some(column_kinds) = kinds.get(column_start..column_start + rows) else {
                return Ok(None);
            };

            // One pass without a branch per cell: every literal kind fits in
            // `LITERAL_KIND_BITS`, so one OR over the column finds any other
            // kind, and a second flag notes whether any cell holds text.
            let (any_kind, any_text) = column_kinds.iter().fold((0, 0), |(any, text), &kind| {
                (any | kind, text | u8::from(kind == KIND_STRING))
            });
            if any_kind & !LITERAL_KIND_BITS != 0 {
                return Ok(None);
            }
            if any_text == 0 {
                continue;
            }

            let column_text = text_bytes(
                &self.strings,
                kinds,
                payloads,
                column_start..column_start + rows,
            )?;
            payload_bytes = payload_bytes
                .checked_add(column_text)
                .ok_or(FormulaError::Num)?;
        }
        if payload_bytes > SPILL_MAX_BYTES {
            return Err(FormulaError::Num);
        }
        super::preview_limits::range(
            data,
            (row_start, col_start),
            (rows, columns),
            super::preview_limits::RangeRead::Typed,
        )?;

        Ok(Some(StorageRange {
            sheet,
            first: data.cells.index(row_start, col_start),
            rows,
            columns,
            row_count: data.cells.row_count(),
        }))
    }
}

impl CellStore {
    /// [`Self::storage_range`] for a paged sheet: every cell loaded, and a
    /// literal source with no calculated value over it. One pass over the
    /// range's runs, so a range several formulas read is checked once.
    #[inline(never)]
    fn paged_storage_range(
        &self,
        sheet: SheetHandle,
        (row_start, col_start): (usize, usize),
        (rows, columns): (usize, usize),
        total: usize,
    ) -> Result<Option<StorageRange>, FormulaError> {
        let data = &self.sheets[sheet];
        let cells = &data.cells;
        if !cells.range_fully_loaded(
            row_start,
            col_start,
            row_start + rows - 1,
            col_start + columns - 1,
        ) {
            return Ok(None);
        }
        let mut payload_bytes = total
            .checked_mul(size_of::<Value>())
            .ok_or(FormulaError::Num)?;
        for column in col_start..col_start + columns {
            let span =
                cells.index(row_start, column)..cells.index(row_start + rows - 1, column) + 1;
            if !add_literal_text(&self.strings, cells, span, &mut payload_bytes)? {
                return Ok(None);
            }
        }
        if payload_bytes > SPILL_MAX_BYTES {
            return Err(FormulaError::Num);
        }
        super::preview_limits::range(
            data,
            (row_start, col_start),
            (rows, columns),
            super::preview_limits::RangeRead::Typed,
        )?;

        Ok(Some(StorageRange {
            sheet,
            first: cells.index(row_start, col_start),
            rows,
            columns,
            row_count: cells.row_count(),
        }))
    }
}

/// An error that a later pass resolves. It stops a lookup, where any other error
/// is an entry that the search passes over.
fn pending_error<'a>(mut values: impl Iterator<Item = &'a Value>) -> Option<FormulaError> {
    values.find_map(|value| match value {
        Value::Error(error @ (FormulaError::Loading | FormulaError::Circular)) => Some(*error),
        Value::Error(_) | Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => None,
    })
}

/// A found 0-based index as `MATCH` and `XMATCH` show it, 1-based, or
/// `#N/A` when nothing matched.
fn position_value(found: Option<usize>) -> Value {
    found.map_or(Value::Error(FormulaError::Na), |index| {
        Value::number((index + 1) as f64)
    })
}

/// The key of every lookup but `XLOOKUP` and `XMATCH`, which look for an empty
/// cell when the key is empty and take long text.
fn classic_key(key: Value) -> Result<Value, FormulaError> {
    match key {
        Value::Error(error) => Err(error),
        Value::Text(text) if super::text::is_long_text(&text) => Err(FormulaError::Value),
        Value::Blank => Ok(Value::Number(0.0)),
        usable @ (Value::Number(_) | Value::Text(_) | Value::Bool(_)) => Ok(usable),
    }
}

/// The bytes of the text in the dense cells at `indices`, whose kind bytes
/// and payloads are `kinds` and `payloads`.
fn text_bytes(
    strings: &StringStorage,
    kinds: &[u8],
    payloads: &[u64],
    indices: Range<usize>,
) -> Result<usize, FormulaError> {
    let mut bytes = 0usize;
    for index in indices {
        if kinds[index] != KIND_STRING {
            continue;
        }
        let id = crate::cells::payload_str_id(payloads[index]);
        if let Some(text) = string_from_pool_ref(strings, id) {
            bytes = bytes.checked_add(text.len()).ok_or(FormulaError::Num)?;
        }
    }
    Ok(bytes)
}

/// Adds the bytes of the text in the paged cells at `span` to `bytes`.
/// Whether every cell there is a literal source with no calculated value
/// over it; the walk stops at the first that is not.
fn add_literal_text(
    strings: &StringStorage,
    cells: &CellStorage,
    span: Range<usize>,
    bytes: &mut usize,
) -> Result<bool, FormulaError> {
    let mut start = span.start;
    while start < span.end {
        let run = cells.run(start, span.end);
        for index in run.start..run.end {
            let (kind, payload) = run.source(index);
            if kind & !LITERAL_KIND_BITS != 0 || run.resolved(index) != (kind, payload) {
                return Ok(false);
            }
            let stored = (kind == KIND_STRING)
                .then(|| string_from_pool_ref(strings, crate::cells::payload_str_id(payload)))
                .flatten();
            if let Some(text) = stored {
                *bytes = bytes.checked_add(text.len()).ok_or(FormulaError::Num)?;
            }
        }
        start = run.end;
    }
    Ok(true)
}

impl CellStore {
    /// `LOOKUP(lookup_value, lookup_vector, [result_vector])` and
    /// `LOOKUP(lookup_value, array)`. The search finds the largest value at
    /// or below `lookup_value` in an ascending list. The array form
    /// searches the first row of an array wider than it is tall, and the
    /// first column otherwise, and returns the value at the same position
    /// in the last row or column.
    #[inline(never)]
    pub(super) fn eval_vector_lookup(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        self.vector_lookup(arguments, sheet, pass, depth)
            .unwrap_or_else(Value::Error)
    }

    fn vector_lookup(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        let key = classic_key(self.eval_ast(&arguments[0], sheet, pass, depth + 1))?;
        if arguments[1..]
            .iter()
            .any(|argument| matches!(argument, Ast::Missing))
        {
            return Err(FormulaError::Value);
        }

        let list_at = EvalAt::new(sheet, depth + 1);
        let list = self.last_number_list(&key, &arguments[1], list_at, pass)?;
        let (rows, columns) = list.shape();
        let is_vector = rows == 1 || columns == 1;

        if !is_vector && arguments.len() == 3 {
            return Err(FormulaError::Na);
        }

        if is_vector {
            let found = self
                .search_lookup_arg(
                    &list,
                    ListPart::Whole,
                    LookupQuery {
                        key: &key,
                        search: Search::LastNotAbove,
                    },
                    pass,
                )?
                .ok_or(FormulaError::Na)?;

            if arguments.len() == 2 {
                return list.value(self, found).ok_or(FormulaError::Na);
            }

            let result = self.lookup_arg(
                &arguments[2],
                EvalAt::new(sheet, depth + 1),
                ListPart::Whole,
                pass,
            )?;
            if let Some(value) = result.value(self, found) {
                return Ok(value);
            }

            let at = EvalAt::new(sheet, depth + 1);
            return self.value_past_results(&arguments[1..], found, at, pass);
        }

        let part = if columns > rows {
            ListPart::FirstRow
        } else {
            ListPart::FirstColumn
        };
        let table = self.lookup_arg(&arguments[1], EvalAt::new(sheet, depth + 1), part, pass)?;
        let found = self
            .search_lookup_arg(
                &table,
                part,
                LookupQuery {
                    key: &key,
                    search: Search::LastNotAbove,
                },
                pass,
            )?
            .ok_or(FormulaError::Na)?;
        let value = match part {
            ListPart::FirstRow => table.cell(self, rows - 1, found),
            ListPart::Whole | ListPart::FirstColumn => table.cell(self, found, columns - 1),
        };

        value.ok_or(FormulaError::Na)
    }

    /// The value at `found`, counted from 0, in a result range that is written
    /// shorter than its list: LOOKUP reads on in the sheet.
    #[cold]
    #[inline(never)]
    fn value_past_results(
        &self,
        lists: &[Ast],
        found: usize,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let names = self.name_scope(at.sheet);
        let [Some(list), Some(results)] =
            [&lists[0], &lists[1]].map(|ast| range_from_ast(ast, names))
        else {
            return Err(FormulaError::Na);
        };

        let read = lookup_result_extent(list, results);
        let offset = u32::try_from(found)?;
        let (row, column) = if read.row_start == read.row_end {
            (read.row_start, read.col_start + offset)
        } else {
            (read.row_start + offset, read.col_start)
        };
        if row > read.row_end || column > read.col_end {
            return Err(FormulaError::Na);
        }

        let cell = CellRange::new(read.sheet, row, column, row, column);
        let matrix = self.eval_range_matrix(cell, pass, at.depth)?;
        matrix.values.first().cloned().ok_or(FormulaError::Na)
    }
}

/// The cells that LOOKUP reads its result from: `results`, made as long as
/// `list` along its line (verified in Excel 16.0.20625). One cell has no
/// direction of its own and continues in that of the list.
pub(crate) fn lookup_result_extent(list: CellRange, results: CellRange) -> CellRange {
    let searched = WrittenShape::of(list);
    let written = WrittenShape::of(results);
    if written.rows > 1 && written.columns > 1 {
        return results;
    }

    let line = if written.rows == written.columns {
        searched
    } else {
        written
    };
    let length = u32_from_usize(
        searched
            .rows
            .max(searched.columns)
            .max(written.rows)
            .max(written.columns),
    );
    if line.rows == 1 {
        sum_range_extent(results, 1, length)
    } else {
        sum_range_extent(results, length, 1)
    }
}
