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
use std::rc::Rc;

use crate::cells::{payload_num, CellStorage, RawCells};
use crate::sheet_handle::SheetHandle;
use crate::types::{
    string_from_pool_ref, FormulaError, FormulaResult, StringStorage, Value, KIND_BOOL, KIND_ERROR,
    KIND_NUMBER, KIND_STRING,
};

use super::analysis::{lookup_pattern_end_family, lookup_pattern_family, LookupPattern};
use super::argument::{Argument, Reference};
use super::criteria::WildcardPattern;
use super::info::error_number;
use super::lift::LiftedCall;
use super::settled_columns::SettledColumns;
use super::value::{case_hash, differ_only_in_case, number_from_value};
use sheetwrite_base::compare_texts;

mod search;
#[cfg(test)]
mod search_tests;

use search::{
    find_match, find_stored_number, Fallback, Occurrence, PagedList, Search, SearchState,
};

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
pub(super) enum ListPart {
    /// The whole range in row-major order (`MATCH`, `XMATCH`, `XLOOKUP`).
    Whole = 0,
    /// Column 0, top to bottom (`VLOOKUP`).
    FirstColumn = 1,
    /// Row 0, left to right (`HLOOKUP`).
    FirstRow = 2,
}

impl ListPart {
    /// The distance between two entries of this part, and their number, in cells
    /// that stand column after column, each `column_length` long.
    const fn in_columns(self, rows: usize, columns: usize, column_length: usize) -> (usize, usize) {
        match self {
            Self::FirstColumn => (1, rows),
            Self::FirstRow => (column_length, columns),
            Self::Whole if rows == 1 => (column_length, columns),
            Self::Whole => (1, rows * columns),
        }
    }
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

/// Search states per range group: one for each part.
const LIST_PARTS: usize = 3;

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

/// The search states of one pass, by range group and list part. `slots` maps
/// a key to its state and is valid only where `states` holds that key, so a
/// pass clears only `states`.
#[derive(Default)]
pub(crate) struct LookupStates {
    slots: Vec<u32>,
    states: Vec<(u32, LookupRangeState)>,
    /// Whether a state holds settled columns.
    has_settled: bool,
}

/// What one pass knows about a lookup range: its storage check and the
/// search state of its list.
#[derive(Default)]
pub(crate) struct LookupRangeState {
    /// The results of a range with formulas, kept under [`ListPart::Whole`].
    settled: Option<Rc<SettledColumns>>,
    pub(super) source: Option<FormulaResult<Option<StorageRange>>>,
    pub(super) search: SearchState,
}

impl LookupStates {
    /// The state of `group` and `part`, created on first use. `groups` is
    /// the index's group count.
    pub(super) fn get(
        &mut self,
        group: usize,
        groups: usize,
        part: ListPart,
    ) -> &mut LookupRangeState {
        let key = group * LIST_PARTS + part as usize;
        let slots = groups * LIST_PARTS;
        if self.slots.len() != slots {
            self.slots.resize(slots, 0);
            self.slots.shrink_to_fit();
        }

        let slot = self.slots[key] as usize;
        if self
            .states
            .get(slot)
            .is_none_or(|(stored, _)| *stored as usize != key)
        {
            self.slots[key] = self.states.len() as u32;
            self.states.push((key as u32, LookupRangeState::default()));
        }
        let slot = self.slots[key] as usize;
        &mut self.states[slot].1
    }

    /// The settled columns kept for `group`.
    pub(super) fn settled(&mut self, group: usize, groups: usize) -> Option<&Rc<SettledColumns>> {
        if !self.has_settled {
            return None;
        }
        self.get(group, groups, ListPart::Whole).settled.as_ref()
    }

    /// Keeps the settled columns of `group` until a settled result changes.
    pub(super) fn keep_settled(
        &mut self,
        group: usize,
        groups: usize,
        columns: Rc<SettledColumns>,
    ) {
        self.get(group, groups, ListPart::Whole).settled = Some(columns);
        self.has_settled = true;
    }

    /// Drops the settled columns, with every state, since the searches of a list
    /// with formulas rest on them.
    pub(crate) fn forget_settled(&mut self) {
        if self.has_settled {
            self.clear();
        }
    }

    /// Drops this pass's states; the slot array stays for the next pass.
    pub(crate) fn clear(&mut self) {
        self.states.clear();
        self.has_settled = false;
    }

    /// Frees the state list's capacity after a wide pass. [`Self::clear`]
    /// keeps it.
    pub(crate) fn release(&mut self) {
        self.states = Vec::new();
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<u32>(self.slots.len(), self.slots.capacity());
        stats.add_vec::<(u32, LookupRangeState)>(self.states.len(), self.states.capacity());
        for (_, state) in &self.states {
            let indexes = [&state.search.equal, &state.search.letters];
            for index in indexes.into_iter().filter_map(OnceCell::get) {
                index.add_memory_stats(stats);
            }
            if let Some(columns) = &state.settled {
                columns.add_memory_stats(stats);
            }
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

use super::matrix::{optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_BYTES};
use super::{bool_from_value, EvalAt, EvalPass};
use crate::calc::{Ast, Func};
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FORMULA_RECURSION_LIMIT, LITERAL_KIND_BITS};

/// A lookup argument: a range read in place, or the values of anything else.
enum LookupArg {
    Storage {
        range: StorageRange,
        /// The pass state of a range several formulas read.
        shared: Option<(usize, usize)>,
        written: WrittenShape,
    },
    /// The settled results of a range several formulas read.
    Settled {
        columns: Rc<SettledColumns>,
        group: (usize, usize),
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

/// The shape of a lookup argument as the formula writes it: `A:A` has 1,048,576
/// rows, however many the sheet stores.
#[derive(Clone, Copy)]
struct WrittenShape {
    rows: usize,
    columns: usize,
}

impl WrittenShape {
    const fn of(range: CellRange) -> Self {
        Self {
            rows: (range.row_end - range.row_start) as usize + 1,
            columns: (range.col_end - range.col_start) as usize + 1,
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

impl LookupArg {
    fn shape(&self) -> (usize, usize) {
        match self {
            Self::Storage { range, .. } => (range.rows, range.columns),
            Self::Settled { columns, .. } => (columns.rows, columns.columns),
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

    /// The value at row-major `row` and `column`, with `EvalMatrix::get`'s bounds.
    fn cell(&self, store: &CellStore, row: usize, column: usize) -> Option<Value> {
        let (rows, columns) = self.shape();
        if row >= rows || column >= columns {
            return None;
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
            Self::Settled {
                columns: settled, ..
            } => {
                let RawCells { kinds, payloads } = settled.raw();
                let index = column * rows + row;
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
                let lookup = self.lookup_arg(&arguments[1], at.deeper(), ListPart::Whole, pass)?;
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

                let lookup = self.lookup_arg(&arguments[1], at.deeper(), ListPart::Whole, pass)?;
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
                let WrittenShape { rows, columns } = result.written();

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

        let lookup = self.lookup_arg(&arguments[1], at.deeper(), ListPart::Whole, pass)?;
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
                shared,
                written,
            } => {
                let cells = &self.sheets[range.sheet].cells;
                let (step, count) = part.in_columns(range.rows, range.columns, range.row_count);
                let state = shared.map(|(group, groups)| {
                    &pass.results.lookup_states().get(group, groups, part).search
                });
                let Some(sources) = cells.dense_sources() else {
                    let list = PagedList {
                        cells,
                        strings: &self.strings,
                        first: range.first,
                        step,
                        len: count,
                        written_len: written.len(part),
                    };
                    return find_match(&list, key, search, state, pattern);
                };
                let entries = (range.first, step, count);
                let list = self.raw_list(sources.raw(), entries, written.len(part));
                find_match(&list, key, search, state, pattern)
            }
            LookupArg::Settled {
                columns,
                group: (group, groups),
                written,
            } => {
                let (step, count) = part.in_columns(columns.rows, columns.columns, columns.rows);
                let list = self.raw_list(columns.raw(), (0, step, count), written.len(part));
                let state = &pass
                    .results
                    .lookup_states()
                    .get(*group, *groups, part)
                    .search;
                find_match(&list, key, search, Some(state), pattern)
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
            let shared = self
                .graph
                .index()
                .and_then(|index| index.shared_range_group(range));
            let source = match shared {
                Some((group, groups)) => {
                    let state = pass.results.lookup_states().get(group, groups, part);
                    *state
                        .source
                        .get_or_insert_with(|| self.storage_range(range, depth))
                }
                None => self.storage_range(range, depth),
            };
            if let Some(range) = source? {
                return Ok(LookupArg::Storage {
                    range,
                    shared,
                    written,
                });
            }
            if let (Some(group), Some(columns)) = (shared, self.settled_columns(range, depth, pass))
            {
                return Ok(LookupArg::Settled {
                    columns,
                    group,
                    written,
                });
            }
        }

        let mut matrix = match reference {
            Some(range) => self.eval_range_matrix(range, pass, depth)?,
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
        let written = reference.map_or(WrittenShape { rows, columns }, WrittenShape::of);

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
    /// is not fully loaded, or a depth past the literal fast path.
    fn storage_range(
        &self,
        range: CellRange,
        depth: usize,
    ) -> Result<Option<StorageRange>, FormulaError> {
        let sheet = range.sheet;
        let Some(data) = self.sheets.get(sheet.index()) else {
            return Err(FormulaError::Ref);
        };
        if data.cells.row_count() == 0
            || data.cells.n_cols() == 0
            || range.row_start as usize >= data.cells.row_count()
            || range.col_start as usize >= data.cells.n_cols()
        {
            return Err(FormulaError::Ref);
        }

        let row_start = range.row_start as usize;
        let col_start = range.col_start as usize;
        let row_end = (range.row_end as usize).min(data.cells.row_count() - 1);
        let col_end = (range.col_end as usize).min(data.cells.n_cols() - 1);
        let rows = row_end - row_start + 1;
        let columns = col_end - col_start + 1;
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
        for column in col_start..=col_end {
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

        let list = self.lookup_arg(
            &arguments[1],
            EvalAt::new(sheet, depth + 1),
            ListPart::Whole,
            pass,
        )?;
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
            return result.value(self, found).ok_or(FormulaError::Na);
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
}
