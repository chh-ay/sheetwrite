//! Shared value model: cell kind tags, cell keys, formula errors and values,
//! read sets, formula entries and the string pool.

use crate::calc::{
    bind_sheet_refs, follow_edit, follow_edit_back, has_unresolved_local_sheets,
    invalidate_sheet_refs, refresh_sheet_spans, refresh_table_refs, relink_sheet_refs,
    rename_sheet_refs, resolve_structured_refs, Ast, Func, LostReferences, NameId, ParseFeatures,
    RangeFlags, RefFlags, SheetRef, SheetResolver, SheetSpanRef, SpanPlacer, StructuralEdit,
    TableRefresh, UnresolvedStructuredRef, WrittenNames,
};
use crate::cell_move::{move_cell_refs, CellMove};
use crate::change::SourceBefore;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::place::{read_shifted, reference_shift, shifted_cell, shifted_range};
use crate::eval::{expand_let_reachable_ast, intersection_range, read_envelopes};
use crate::formula_rewrite::{write_references, write_references_as, Spelling};
use crate::memory::MemoryOwnerStats;
use crate::sheet_handle::SheetHandle;
use crate::store::names::{shapes, InPlace, NameFacts, NameScope};
use std::borrow::Cow;
use std::rc::Rc;

// TypeScript mirrors these values in packages/core/src/store/wire-tags.ts;
// packages/core/test/wire-tags.test.ts checks that the two agree.
pub(crate) const KIND_EMPTY: u8 = 0;
pub(crate) const KIND_NUMBER: u8 = 1;
pub(crate) const KIND_STRING: u8 = 2;
pub(crate) const KIND_BOOL: u8 = 3;
/// An error value: a typed error constant such as `#N/A` as a cell's source,
/// or a formula's error result as a resolved value. The payload is the
/// [`FormulaError::slot`].
pub(crate) const KIND_ERROR: u8 = 4;
pub(crate) const KIND_FORMULA: u8 = 8;

/// The bits the literal kinds use: every literal kind is at most this value,
/// and every other kind (a formula, or a calculated slot) sets a higher bit,
/// so one OR over a run of kind bytes tells whether it holds only literals.
pub(crate) const LITERAL_KIND_BITS: u8 = 0b111;
const _: () = assert!(
    KIND_EMPTY | KIND_NUMBER | KIND_STRING | KIND_BOOL | KIND_ERROR == LITERAL_KIND_BITS
        && KIND_FORMULA & !LITERAL_KIND_BITS != 0,
    "literal kinds fit in LITERAL_KIND_BITS and the formula kind does not"
);

/// Whether `kind` is a source kind a cell can hold: a literal or a formula.
/// Transfers check every kind they import with it.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) const fn is_source_kind(kind: u8) -> bool {
    kind <= KIND_ERROR || kind == KIND_FORMULA
}

pub(crate) const NO_STRING: u32 = u32::MAX;
/// Bounds dependency/evaluation recursion; deeper formulas resolve to `#NUM!`.
pub(crate) const FORMULA_RECURSION_LIMIT: usize = 256;
/// Bounds the cells one formula copies from ranges into a list; past it the
/// formula resolves to `#NUM!`. Excel has no such limit; this one bounds the
/// memory of the copy (24 MB per million cells on WASM), four whole columns at
/// Excel's 1,048,576-row limit. Reductions and criteria functions that read
/// ranges in place (`SUM`, `COUNTIFS`, ...) don't copy, so it doesn't apply.
pub(crate) const RANGE_CELL_LIMIT: u64 = 4 * crate::calc::SHEET_ROWS as u64;
/// The most arguments one function call takes. Excel's specifications and
/// limits give 255; Excel refuses a formula with more, and so does the
/// parser.
pub(crate) const MAX_FUNCTION_ARGS: usize = 255;

pub(crate) type CellKey = (u32, u32);

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct AbsCellKey {
    pub(crate) sheet: SheetHandle,
    pub(crate) row: u32,
    pub(crate) column: u32,
}

impl AbsCellKey {
    pub(crate) const fn new(sheet: SheetHandle, row: u32, column: u32) -> Self {
        Self { sheet, row, column }
    }

    pub(crate) const fn from_local(sheet: SheetHandle, (row, column): CellKey) -> Self {
        Self::new(sheet, row, column)
    }

    pub(crate) const fn local(self) -> CellKey {
        (self.row, self.column)
    }
}

pub(crate) type EvalResult = Value;

pub(crate) type FormulaResult<T> = Result<T, FormulaError>;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum FormulaError {
    DivZero,
    Ref,
    Num,
    Value,
    Name,
    Na,
    Spill,
    Calc,
    Loading,
    Null,
    /// `#BUSY!`: an async host function has not returned yet, as in Excel.
    Busy,
    /// On or behind a circular reference while iteration is off: no Excel
    /// error, it stops the loop's readers in a pass, and no cell keeps it
    /// past one; the cell shows 0, as in Excel.
    Circular,
}

// Every error value is one byte, so `Value::Error` adds nothing to `Value`.
assert_size!(FormulaError, 1);

/// A count or size past what its integer type holds: Excel shows `#NUM!`, as
/// for any result too large to compute.
impl From<std::num::TryFromIntError> for FormulaError {
    fn from(_: std::num::TryFromIntError) -> Self {
        Self::Num
    }
}

/// A result whose memory cannot be reserved is too large to hold: `#NUM!`.
impl From<std::collections::TryReserveError> for FormulaError {
    fn from(_: std::collections::TryReserveError) -> Self {
        Self::Num
    }
}

impl FormulaError {
    pub(crate) const COUNT: usize = 11;
    /// Marks a circular formula's cell during a pass; no error has the slot.
    pub(crate) const CIRCULAR_PAYLOAD: u64 = 11;

    pub(crate) const fn sentinel(self) -> &'static str {
        match self {
            Self::DivZero => "#DIV/0!",
            Self::Ref => "#REF!",
            Self::Num => "#NUM!",
            Self::Value => "#VALUE!",
            Self::Name => "#NAME?",
            Self::Na => "#N/A",
            Self::Spill => "#SPILL!",
            Self::Calc => "#CALC!",
            Self::Loading => "#GETTING_DATA",
            Self::Null => "#NULL!",
            Self::Busy => "#BUSY!",
            Self::Circular => "0",
        }
    }

    /// Dense index of the error, from 0 to `COUNT - 1`. A calculated error
    /// result stores it as its payload, and [`FormulaEntry`] stores it in its
    /// flags. [`Self::Circular`], which no cell keeps past a pass, takes
    /// `COUNT`, so [`Self::from_slot`] reads no stored payload as it.
    pub(crate) const fn slot(self) -> usize {
        match self {
            Self::DivZero => 0,
            Self::Ref => 1,
            Self::Num => 2,
            Self::Value => 3,
            Self::Name => 4,
            Self::Na => 5,
            Self::Spill => 6,
            Self::Calc => 7,
            Self::Loading => 8,
            Self::Null => 9,
            Self::Busy => 10,
            Self::Circular => Self::COUNT,
        }
    }

    pub(crate) const fn from_slot(slot: u64) -> Option<Self> {
        match slot {
            0 => Some(Self::DivZero),
            1 => Some(Self::Ref),
            2 => Some(Self::Num),
            3 => Some(Self::Value),
            4 => Some(Self::Name),
            5 => Some(Self::Na),
            6 => Some(Self::Spill),
            7 => Some(Self::Calc),
            8 => Some(Self::Loading),
            9 => Some(Self::Null),
            10 => Some(Self::Busy),
            _ => None,
        }
    }

    /// The error a `KIND_ERROR` payload names. Every writer stores a valid
    /// slot; a payload that names none reads as `#VALUE!`. A pass marks a
    /// circular cell with [`Self::Circular`]'s slot until it ends.
    pub(crate) const fn of_payload(payload: u64) -> Self {
        match Self::from_slot(payload) {
            Some(error) => error,
            None if payload == Self::CIRCULAR_PAYLOAD => Self::Circular,
            None => Self::Value,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Number(f64),
    Text(Rc<str>),
    Bool(bool),
    Blank,
    Error(FormulaError),
}

// Every cell value, argument and array element is a `Value`: a larger
// `Value` grows every evaluation buffer. Change these only with a measurement.
assert_size!(Value, wasm32: 16, native: 24);
// A LET slot holds an `Option<EvalResult>`; `None` fits in `Value`'s spare
// tags, so a slot costs no more than its value.
assert_size!(Option<EvalResult>, wasm32: 16, native: 24);

impl Value {
    pub(crate) const fn number(value: f64) -> Self {
        if value.is_finite() {
            Self::Number(crate::convert::flush_subnormal(value))
        } else {
            Self::Error(FormulaError::Num)
        }
    }

    pub(crate) fn text(text: impl Into<Rc<str>>) -> Self {
        Self::Text(text.into())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct CellRange {
    pub(crate) sheet: SheetHandle,
    pub(crate) row_start: u32,
    pub(crate) col_start: u32,
    pub(crate) row_end: u32,
    pub(crate) col_end: u32,
}

impl CellRange {
    pub(crate) const fn new(
        sheet: SheetHandle,
        row_start: u32,
        col_start: u32,
        row_end: u32,
        col_end: u32,
    ) -> Self {
        Self {
            sheet,
            row_start,
            col_start,
            row_end,
            col_end,
        }
    }

    pub(crate) const fn contains(self, cell: AbsCellKey) -> bool {
        cell.sheet.raw() == self.sheet.raw()
            && within(cell.row, self.row_start, self.row_end)
            && within(cell.column, self.col_start, self.col_end)
    }
}

const fn within(value: u32, start: u32, end: u32) -> bool {
    start <= value && value <= end
}

/// Cell and range references captured from one formula AST.
///
/// Mutators add changed cells to a per-sheet dirty set. A transaction-barrier
/// recompute grows that set through these read-sets until every dependent
/// formula cell has been found, then evaluates only that affected subgraph.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReadSet {
    pub(crate) cells: Vec<AbsCellKey>,
    pub(crate) ranges: Vec<CellRange>,
}

impl ReadSet {
    /// The reads of the formula `ast` on `names.sheet` at its own cell; its
    /// defined names are read through `names` for the cell being bound.
    /// The formula is read as written, under no enclosing shift: a
    /// conditional format's shift moves only the trees it evaluates.
    pub(crate) fn from_ast(ast: &Ast, names: NameScope<'_>) -> Self {
        let mut out = Self::default();
        out.collect(ast, names, (0, 0));
        out
    }

    /// Add the reads of `ast`, its relative references moved by `shift`: the
    /// enclosing reference shift, or a defined name's while its formula is
    /// read in place. The shift travels as an argument, not a thread-local
    /// read per reference.
    fn collect(&mut self, ast: &Ast, names: NameScope<'_>, shift: (u32, u32)) {
        let placed_cell = |sheet: SheetHandle, row: u32, column: u32, flags: RefFlags| {
            let (placed_row, placed_col) = shifted_cell(shift, row, column, flags);
            AbsCellKey {
                sheet,
                row: placed_row,
                column: placed_col,
            }
        };
        let placed_range =
            |sheet: SheetHandle, start: (u32, u32), end: (u32, u32), flags: RangeFlags| {
                shifted_range(shift, sheet, start, end, flags)
            };
        match ast {
            Ast::LetSlot { expression, .. } => self.collect(expression, names, shift),
            Ast::DefinedName(id, _) => self.collect_name(*id, names, shift),
            Ast::Cell(row, column, flags) => {
                self.push_cell(placed_cell(names.sheet, *row, *column, *flags));
            }
            Ast::AbsCell(sheet, row, column, flags) => {
                self.push_cell(placed_cell(sheet.handle, *row, *column, *flags));
            }
            Ast::Range(r0, c0, r1, c1, flags) => {
                self.push_range(placed_range(names.sheet, (*r0, *c0), (*r1, *c1), *flags));
            }
            Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
                self.push_range(placed_range(sheet.handle, (*r0, *c0), (*r1, *c1), *flags));
            }
            Ast::Structured(reference) => self.push_range(CellRange::new(
                reference.sheet,
                reference.row_start,
                reference.column,
                reference.row_end,
                reference.column,
            )),
            Ast::SheetSpan(span) => self.push_span(span, shift),
            // AREAS reads the shape of its reference, never its cells, so a
            // dependency on them would only invent cycles and wasted work.
            // A runtime reference inside it is volatile and refreshes anyway.
            Ast::Func(Func::Areas, ..) => {}
            Ast::Func(Func::SumIf | Func::AverageIf, arguments, _) if arguments.len() == 3 => {
                self.collect_conditional_sum(arguments, names, shift);
            }
            Ast::Func(Func::Intersect, operands, _) => {
                self.collect_intersection(operands, names, shift);
            }
            // The range operator covers every cell between its operands'
            // reads, read or not (`crate::eval::read_envelopes`).
            Ast::Func(Func::RangeOp, operands, _) => {
                let mut reads = Self::default();
                reads.collect_all(operands, names, shift);
                read_envelopes(&reads).for_each(|envelope| self.push_range(envelope));
            }
            Ast::Func(_, arguments, _) => self.collect_all(arguments, names, shift),
            Ast::UnknownFunc(call) => self.collect_all(&call.args, names, shift),
            Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
                self.collect(left, names, shift);
                self.collect(right, names, shift);
            }
            Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
                self.collect(inner, names, shift);
            }
            Ast::SheetCell(..)
            | Ast::SheetRange(..)
            | Ast::InvalidRef
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Name(_)
            | Ast::LetName { .. }
            | Ast::UnresolvedStructured(_)
            | Ast::Num(_)
            | Ast::Array(_) => {}
            #[cfg(feature = "analysis")]
            Ast::Parameter { .. } | Ast::RegexPattern(_) => {}
            #[cfg(feature = "analysis")]
            Ast::Lambda(definition) => self.collect(&definition.body, names, shift),
        }
    }

    /// Add the reads of each of `children`; see [`Self::collect`].
    fn collect_all(&mut self, children: &[Ast], names: NameScope<'_>, shift: (u32, u32)) {
        for child in children {
            self.collect(child, names, shift);
        }
    }

    /// Add the range of a 3-D reference on each sheet of its span, its
    /// relative references moved by `shift`.
    fn push_span(&mut self, span: &SheetSpanRef, shift: (u32, u32)) {
        for &sheet in &span.sheets {
            self.push_range(shifted_range(
                shift,
                sheet,
                (span.row_start, span.col_start),
                (span.row_end, span.col_end),
                span.flags,
            ));
        }
    }

    /// Add the reads of the three `args` of SUMIF or AVERAGEIF. Besides its
    /// arguments, it reads as many sum cells as the criteria range has,
    /// whatever size the sum range is written with.
    fn collect_conditional_sum(
        &mut self,
        arguments: &[Ast],
        names: NameScope<'_>,
        shift: (u32, u32),
    ) {
        self.collect_all(arguments, names, shift);
        if let (Some(criteria), Some(sum)) = (
            crate::eval::static_range(&arguments[0], names),
            crate::eval::static_range(&arguments[2], names),
        ) {
            self.push_range(crate::eval::sum_range_extent(
                sum,
                criteria.row_end - criteria.row_start + 1,
                criteria.col_end - criteria.col_start + 1,
            ));
        }
    }

    /// Add the reads of an intersection. Static operands read only the
    /// shared cells; an empty intersection is a constant #NULL! and reads
    /// nothing. Any other operands add their own reads.
    fn collect_intersection(&mut self, operands: &[Ast], names: NameScope<'_>, shift: (u32, u32)) {
        match intersection_range(operands, names) {
            Ok(range) => self.push_range(range),
            Err(FormulaError::Null) => {}
            Err(_) => self.collect_all(operands, names, shift),
        }
    }

    /// Add the reads of the defined name `id`. A formula read in place
    /// moves its references by its own shift, which the walks of
    /// [`crate::eval::static_range`] read from the reference shift.
    fn collect_name(&mut self, id: NameId, names: NameScope<'_>, shift: (u32, u32)) {
        match names.in_place(id) {
            Some(InPlace::Range(range)) => return self.push_range(range),
            Some(InPlace::Formula(expression)) => return self.collect(expression, names, shift),
            Some(InPlace::Shifted(expression, own)) => {
                return read_shifted(own, || self.collect(expression, names, own));
            }
            None => {}
        }
        let read = names.read(id);
        if let Some(range) = read.range() {
            self.push_range(range);
        } else {
            read.with_formula(|expression| self.collect(expression, names, reference_shift()));
        }
    }

    pub(crate) fn push_cell(&mut self, cell: AbsCellKey) {
        if !self.cells.contains(&cell) {
            self.cells.push(cell);
        }
    }

    pub(crate) fn push_range(&mut self, range: CellRange) {
        if !self.ranges.contains(&range) {
            self.ranges.push(range);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FormulaValueKind {
    Number,
    Text,
    Bool,
    Blank,
}

/// Values, cell references and operators only, with no function, range,
/// name, array or LET anywhere in the tree.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node is not plain"
)]
fn ast_is_plain(ast: &Ast) -> bool {
    match ast {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Missing
        | Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::InvalidRef => true,
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            ast_is_plain(left) && ast_is_plain(right)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => ast_is_plain(inner),
        _ => false,
    }
}

/// Whether `ast` calls a volatile function, in a formula that uses no
/// defined name. It passes itself to `any_child` as a plain function: with
/// no name scope to capture, the walk keeps no closure in memory. Inline,
/// so the check of the top node costs no call in each parse of a formula.
#[inline]
fn ast_is_volatile(ast: &Ast) -> bool {
    calls_volatile(ast) || ast.any_child(&mut ast_is_volatile)
}

const fn calls_volatile(ast: &Ast) -> bool {
    matches!(
        ast,
        Ast::Func(
            Func::Today
                | Func::Now
                | Func::Offset
                | Func::Indirect
                | Func::Sheet
                | Func::Sheets
                | Func::Info,
            ..
        )
    ) || matches!(ast, Ast::Func(func, ..) if func.draws_random())
}

/// [`ast_is_volatile`] of a formula that may use a defined name: a name's
/// formula counts by its facts ([`NameFacts`]).
pub(crate) fn ast_with_names_is_volatile(ast: &Ast, names: NameScope<'_>) -> bool {
    any_with_names(ast, names, calls_volatile, NameFacts::VOLATILE)
}

/// Whether a node of `ast` satisfies `node`, or `fact` holds for the
/// formula of a defined name it uses, by the name's facts for the sheet of
/// `names`. One walk serves each check that looks through names; `node` is
/// a function item, so each check gets its own copy with the node test
/// inline.
fn any_with_names(
    ast: &Ast,
    names: NameScope<'_>,
    node: impl Fn(&Ast) -> bool + Copy,
    fact: NameFacts,
) -> bool {
    if node(ast) {
        return true;
    }
    if let Ast::DefinedName(id, _) = ast {
        return names.facts(*id).has(fact);
    }
    ast.any_child(&mut |child| any_with_names(child, names, node, fact))
}

/// Whether the formula's own tree has a LET. A defined name's LET is in the
/// name's formula, which evaluates it there. Inline, as
/// [`ast_is_volatile`] is: each rewrite of a formula asks.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node is checked through its children"
)]
#[inline]
fn ast_contains_let(ast: &Ast) -> bool {
    match ast {
        Ast::Func(Func::Let, ..) => true,
        _ => ast.any_child(&mut ast_contains_let),
    }
}

/// Whether `ast` has a spill or runtime reference, in a formula that uses
/// no defined name; a plain function, as [`ast_is_volatile`] is.
fn ast_contains_spill_ref(ast: &Ast) -> bool {
    calls_spill_ref(ast) || ast.any_child(&mut ast_contains_spill_ref)
}

const fn calls_spill_ref(ast: &Ast) -> bool {
    matches!(
        ast,
        Ast::Func(
            Func::AnchorArray | Func::Offset | Func::Indirect | Func::RangeOp | Func::TrimRef(_),
            ..
        )
    )
}

/// [`ast_contains_spill_ref`] of a formula that may use a defined name: a
/// name's formula counts by its facts.
pub(crate) fn ast_with_names_contains_spill_ref(ast: &Ast, names: NameScope<'_>) -> bool {
    any_with_names(ast, names, calls_spill_ref, NameFacts::SPILL_REFS)
}

/// Whether the formula `ast` has a spill or runtime reference, through the
/// formulas of its defined names when it `uses_names`.
fn formula_has_spill_refs(ast: &Ast, names: NameScope<'_>, uses_names: bool) -> bool {
    if uses_names {
        ast_with_names_contains_spill_ref(ast, names)
    } else {
        ast_contains_spill_ref(ast)
    }
}

/// Whether the formula `ast` calls a volatile function, through the
/// formulas of its defined names when it `uses_names`.
fn formula_is_volatile(ast: &Ast, names: NameScope<'_>, uses_names: bool) -> bool {
    if uses_names {
        ast_with_names_is_volatile(ast, names)
    } else {
        ast_is_volatile(ast)
    }
}

/// The reads and volatility of `ast`, a formula's tree as
/// [`let_reachable`] gives it; `uses_names` whether the formula may use a
/// defined name.
fn formula_metadata(ast: &Ast, names: NameScope<'_>, uses_names: bool) -> (ReadSet, bool) {
    (
        ReadSet::from_ast(ast, names),
        formula_is_volatile(ast, names, uses_names),
    )
}

/// `ast` with the LET bindings that references reach written in place, as
/// the read and volatility walks see it: `ast` itself without a LET
/// (`contains_let` is [`ast_contains_let`] of it) or when expansion fails.
fn let_reachable(ast: &Ast, contains_let: bool) -> Cow<'_, Ast> {
    let expanded = if contains_let {
        expand_let_reachable_ast(ast).ok()
    } else {
        None
    };
    expanded.map_or(Cow::Borrowed(ast), Cow::Owned)
}

/// The reads of `ast` after an edit rewrote its references. A rewrite of
/// references changes no function call and no name, so the formula's
/// volatility stays as it was and is not worked out again.
fn rewritten_reads(ast: &Ast, names: NameScope<'_>) -> ReadSet {
    ReadSet::from_ast(&let_reachable(ast, ast_contains_let(ast)), names)
}

/// Stored derived-cell metadata: parsed formulas and plain references share the
/// same Rust-owned read-set/dependency graph, while retaining distinct
/// persistence kinds at the ABI boundary.
#[derive(Clone, Debug)]
pub(crate) struct FormulaEntry {
    pub(crate) ast: Option<Ast>,
    /// The formula text as the user wrote it. After an edit rewrites the
    /// references of the tree, its references are out of date until
    /// [`FormulaEntry::source`] writes them again; read it through that.
    source: String,
    pub(crate) reads: ReadSet,
    // Low nibble: source-error slot + 1 (zero means none). Upper bits are
    // independent predicates. Keep this private to prevent invalid encodings.
    flags: u16,
}

// One per stored formula, in every workbook's formula table.
#[cfg(target_arch = "wasm32")]
const _: () = assert!(
    size_of::<FormulaEntry>() == 64,
    "FormulaEntry changed size: measure, then update this number"
);
#[cfg(not(target_arch = "wasm32"))]
const _: () = assert!(
    size_of::<FormulaEntry>() == 104,
    "FormulaEntry changed size: measure, then update this number"
);

/// The cell that `ast`, one cell reference of a formula on `formula_sheet`,
/// names.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other formula has no target cell"
)]
fn referenced_cell(ast: &Ast, formula_sheet: SheetHandle) -> Option<AbsCellKey> {
    match ast {
        Ast::Cell(row, column, _) => Some(AbsCellKey {
            sheet: formula_sheet,
            row: *row,
            column: *column,
        }),
        Ast::AbsCell(sheet, row, column, _) => Some(AbsCellKey {
            sheet: sheet.handle,
            row: *row,
            column: *column,
        }),
        _ => None,
    }
}

impl FormulaEntry {
    const ERROR_MASK: u16 = 0x0f;
    const VOLATILE: u16 = 1 << 4;
    const SPILL_REFS: u16 = 1 << 5;
    const PRODUCES_ARRAY: u16 = 1 << 6;
    const REFERENCE: u16 = 1 << 7;
    const CALLS_SUBTOTAL: u16 = 1 << 8;
    /// An edit changed the references of the tree after `source` was set.
    const STALE_REFERENCES: u16 = 1 << 9;
    /// The tree holds a table reference, bound or not.
    const TABLE_REFS: u16 = 1 << 10;
    /// The tree may use a defined name: a bare name or an unknown function.
    const NAME_REFS: u16 = 1 << 11;
    #[cfg(feature = "analysis")]
    const CALLS_PIVOT_DATA: u16 = 1 << 12;

    /// Whether the tree holds a table reference, so its tables list it
    /// among their users.
    pub(crate) const fn uses_tables(&self) -> bool {
        self.flags & Self::TABLE_REFS != 0
    }

    /// Whether the tree may use a defined name, so a name change looks at it.
    pub(crate) const fn uses_names(&self) -> bool {
        self.flags & Self::NAME_REFS != 0
    }

    /// The formula text: the text the user wrote, with each reference that
    /// an edit has changed since written from the tree. An edit only marks
    /// the text, so a rename or a row edit over many formulas writes none of
    /// them; the text is written when it is read. Out of line: many readers.
    #[inline(never)]
    pub(crate) fn source(&self, names: &WrittenNames<'_>) -> Cow<'_, str> {
        match &self.ast {
            Some(ast) if self.flags & Self::STALE_REFERENCES != 0 => {
                Cow::Owned(write_references(&self.source, ast, names))
            }
            _ => Cow::Borrowed(&self.source),
        }
    }

    /// The text of the entry after `rewrite` changes a copy of its tree, for
    /// a formula that is about to be written where other references apply.
    pub(crate) fn source_with(
        &self,
        names: &WrittenNames<'_>,
        rewrite: impl FnOnce(&mut Ast) -> bool,
    ) -> String {
        let Some(ast) = &self.ast else {
            return self.source.clone();
        };
        let mut rewritten = ast.clone();
        rewrite(&mut rewritten);
        write_references(&self.source, &rewritten, names)
    }

    /// Capture a history entry with current source text. Its stale bit is
    /// cleared, so history can read and export its text without the names.
    pub(crate) fn captured(&self, names: &WrittenNames<'_>) -> Self {
        Self {
            ast: self.ast.clone(),
            source: self.source(names).into_owned(),
            reads: self.reads.clone(),
            flags: self.flags & !Self::STALE_REFERENCES,
        }
    }

    /// The text of an entry from [`Self::captured`], which is already
    /// written out, so it needs no sheet or table names.
    pub(crate) fn captured_source(&self) -> &str {
        debug_assert_eq!(
            self.flags & Self::STALE_REFERENCES,
            0,
            "a captured entry has written text"
        );
        &self.source
    }

    /// Parse rejection or an unresolved local sheet; binding can clear the latter.
    pub(crate) fn source_error(&self) -> Option<FormulaError> {
        let encoded = self.flags & Self::ERROR_MASK;

        encoded
            .checked_sub(1)
            .and_then(|slot| FormulaError::from_slot(u64::from(slot)))
    }

    pub(crate) fn set_source_error(&mut self, error: Option<FormulaError>) {
        self.flags =
            (self.flags & !Self::ERROR_MASK) | error.map_or(0, |known| (known.slot() + 1) as u16);
    }

    pub(crate) const fn volatile(&self) -> bool {
        self.flags & Self::VOLATILE != 0
    }

    pub(crate) const fn set_volatile(&mut self, volatile: bool) {
        self.set_flag(Self::VOLATILE, volatile);
    }

    /// Mark the entry as a plain reference ([`Self::reference`]), as a
    /// transferred formula records it.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) const fn set_reference(&mut self, reference: bool) {
        self.set_flag(Self::REFERENCE, reference);
    }

    /// Whether the tree has a spill reference (ANCHORARRAY) or a runtime
    /// reference (OFFSET, INDIRECT). Both kinds share this flag and the
    /// spill-resolution path, so the entry needs no extra field, and
    /// formulas without these calls skip that path.
    pub(crate) const fn has_spill_refs(&self) -> bool {
        self.flags & Self::SPILL_REFS != 0
    }

    pub(crate) const fn set_has_spill_refs(&mut self, has_spill_refs: bool) {
        self.set_flag(Self::SPILL_REFS, has_spill_refs);
    }

    pub(crate) const fn produces_array(&self) -> bool {
        self.flags & Self::PRODUCES_ARRAY != 0
    }

    pub(crate) const fn set_produces_array(&mut self, produces_array: bool) {
        self.set_flag(Self::PRODUCES_ARRAY, produces_array);
    }

    /// Whether the formula calls SUBTOTAL or AGGREGATE. Such a formula reads
    /// the hidden rows of the sheets it reads, and a SUBTOTAL or AGGREGATE
    /// over its cell skips it, as Excel does to avoid double counting.
    pub(crate) const fn calls_subtotal(&self) -> bool {
        self.flags & Self::CALLS_SUBTOTAL != 0
    }

    /// Whether the formula calls GETPIVOTDATA. It reads pivot output that
    /// no reference names, so a pivot update recalculates it.
    #[cfg(feature = "analysis")]
    pub(crate) const fn calls_pivot_data(&self) -> bool {
        self.flags & Self::CALLS_PIVOT_DATA != 0
    }

    const fn set_flag(&mut self, flag: u16, enabled: bool) {
        self.flags = (self.flags & !flag) | if enabled { flag } else { 0 };
    }

    /// `features` are the parse's: only a tree that may hold a detached
    /// sheet reference is walked for a missing local sheet, only one with a
    /// table reference is listed among its tables' users, and only one that
    /// may use a defined name is looked at when a name changes. The formula
    /// is on `names.sheet`, and its defined names are read through `names`.
    pub(crate) fn parsed_source(
        mut ast: Ast,
        names: NameScope<'_>,
        source: String,
        features: ParseFeatures,
    ) -> Self {
        let missing_local = features.detached_sheets && has_unresolved_local_sheets(&ast);
        // A formula of values, cells and operators has no function, range,
        // name or array: every flag below stays clear, and its reads are the
        // only metadata that needs a walk.
        if ast_is_plain(&ast) {
            let reads = ReadSet::from_ast(&ast, names);
            let mut entry = Self {
                ast: Some(ast),
                source,
                reads,
                flags: 0,
            };
            entry.set_flag(Self::NAME_REFS, features.names);
            entry.set_source_error(missing_local.then_some(FormulaError::Ref));
            return entry;
        }

        // Shape checks read each name's shape from its use.
        if features.names {
            shapes::mark(&mut ast, names);
        }
        let contains_let = ast_contains_let(&ast);
        let (reads, volatile) =
            formula_metadata(&let_reachable(&ast, contains_let), names, features.names);

        let mut entry = Self {
            ast: None,
            source,
            reads,
            flags: 0,
        };

        entry.set_volatile(volatile);
        entry.set_has_spill_refs(formula_has_spill_refs(&ast, names, features.names));
        entry.set_produces_array(crate::eval::ast_produces_array(
            &ast,
            crate::eval::Shapes::top(names),
        ));
        entry.set_flag(
            Self::CALLS_SUBTOTAL,
            crate::eval::ast_calls_subtotal(&ast, names),
        );
        #[cfg(feature = "analysis")]
        entry.set_flag(
            Self::CALLS_PIVOT_DATA,
            (features.pivot_data || features.names)
                && crate::eval::analysis::ast_calls_pivot_data(&ast, names),
        );
        entry.set_flag(Self::TABLE_REFS, features.table_refs);
        entry.set_flag(Self::NAME_REFS, features.names);
        // The flags and reads above come from the tree as written; resolving
        // LET names afterwards changes how it evaluates, not what it reads.
        if contains_let && !entry.has_spill_refs() {
            crate::eval::resolve_let_names(&mut ast, names);
        }
        entry.set_source_error(missing_local.then_some(FormulaError::Ref));
        entry.ast = Some(ast);

        entry
    }

    /// An entry read from a same-build transfer, which carries its read set
    /// and cached flags. Only the tree is prepared again (name shapes, LET
    /// names) with the flags that come from the parse; the caller sets the
    /// carried flags. Deriving the reads again would discard runtime reads.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn transferred_source(
        mut ast: Option<Ast>,
        source: String,
        reads: ReadSet,
        features: ParseFeatures,
        names: NameScope<'_>,
    ) -> Self {
        if let Some(tree) = ast.as_mut().filter(|_| features.names) {
            shapes::mark(tree, names);
        }
        if let Some(tree) = ast.as_mut().filter(|candidate| {
            ast_contains_let(candidate) && !formula_has_spill_refs(candidate, names, features.names)
        }) {
            crate::eval::resolve_let_names(tree, names);
        }
        let mut entry = Self {
            ast,
            source,
            reads,
            flags: 0,
        };
        entry.set_flag(Self::TABLE_REFS, features.table_refs);
        entry.set_flag(Self::NAME_REFS, features.names);
        entry.set_flag(
            Self::CALLS_SUBTOTAL,
            entry
                .ast
                .as_ref()
                .is_some_and(|tree| crate::eval::ast_calls_subtotal(tree, names)),
        );
        #[cfg(feature = "analysis")]
        entry.set_flag(
            Self::CALLS_PIVOT_DATA,
            (features.pivot_data || features.names)
                && entry
                    .ast
                    .as_ref()
                    .is_some_and(|tree| crate::eval::analysis::ast_calls_pivot_data(tree, names)),
        );
        entry
    }

    /// A cell that only refers to `target`, as a sort or a move leaves it.
    pub(crate) fn reference(target: AbsCellKey) -> Self {
        let ast = Ast::AbsCell(
            SheetRef {
                handle: target.sheet,
            },
            target.row,
            target.column,
            RefFlags::default(),
        );
        Self {
            ast: Some(ast),
            source: String::new(),
            reads: ReadSet {
                cells: vec![target],
                ranges: Vec::new(),
            },
            flags: Self::REFERENCE,
        }
    }

    pub(crate) const fn is_formula(&self) -> bool {
        !self.is_reference()
    }

    pub(crate) const fn is_reference(&self) -> bool {
        self.flags & Self::REFERENCE != 0
    }

    /// The cell a plain reference on `formula_sheet` shows; `None` for a
    /// formula, and for a reference whose cell an edit removed.
    pub(crate) fn reference_target(&self, formula_sheet: SheetHandle) -> Option<AbsCellKey> {
        if !self.is_reference() {
            return None;
        }
        referenced_cell(self.ast.as_ref()?, formula_sheet)
    }

    pub(crate) fn error(source: &str, error: FormulaError) -> Self {
        let mut entry = Self {
            ast: None,
            source: source.to_owned(),
            reads: ReadSet::default(),
            flags: 0,
        };
        entry.set_source_error(Some(error));

        entry
    }

    /// Applies `rewrite`, which changes only references, to the entry's
    /// tree. When it reports a change, the reads follow the new tree, and the
    /// source text is marked so that its references are written from the tree
    /// when it is read; the rest stays as the user wrote it, as in Excel.
    /// Returns whether anything changed. Out of line, so the edits that call
    /// it share one copy.
    #[inline(never)]
    fn rewrite_ast(
        &mut self,
        names: NameScope<'_>,
        rewrite: impl FnOnce(&mut Ast) -> bool,
    ) -> bool {
        let Some(ast) = &mut self.ast else {
            return false;
        };
        if !rewrite(ast) {
            return false;
        }

        self.reads = rewritten_reads(ast, names);

        // A plain reference has no source text: its tree is the target.
        let has_text = self.flags & Self::REFERENCE == 0;
        self.set_flag(Self::STALE_REFERENCES, has_text);
        true
    }

    /// Bind only retained detached sheet references. The text stays as typed;
    /// [`Self::rebound`] builds the replacement.
    pub(crate) fn bind_sheets(
        &mut self,
        names: NameScope<'_>,
        resolve: &SheetResolver<'_>,
        place: &SpanPlacer<'_>,
    ) -> Option<Self> {
        let ast = self.ast.as_mut()?;
        if !bind_sheet_refs(ast, resolve, place) {
            return None;
        }
        self.rebound(names)
    }

    /// Bind the table references that no table bound when the formula in
    /// cell `at` was written, to the tables of `names`. Like
    /// [`Self::bind_sheets`], the text stays as typed.
    pub(crate) fn bind_tables(&mut self, at: AbsCellKey, names: NameScope<'_>) -> Option<Self> {
        let ast = self.ast.as_mut()?;
        let tables = names.tables();
        let bind =
            |reference: &UnresolvedStructuredRef, sheet: SheetHandle, row: u32, column: u32| {
                tables.bind(reference.written(), AbsCellKey { sheet, row, column })
            };
        if !resolve_structured_refs(ast, at.sheet, at.row, at.column, &bind) {
            return None;
        }
        self.rebound(names)
    }

    /// Refresh the entry's references to table slot `table` after an edit of
    /// the table, with `refresh` (see [`refresh_table_refs`]). The text then
    /// names the table and its columns as they are now.
    pub(crate) fn refresh_table(
        &mut self,
        table: u16,
        names: NameScope<'_>,
        refresh: &TableRefresh<'_>,
    ) -> Option<Self> {
        let ast = self.ast.as_mut()?;
        if !refresh_table_refs(ast, table, refresh) {
            return None;
        }
        let mut replacement = self.rebound(names)?;
        let has_text = replacement.flags & Self::REFERENCE == 0;
        replacement.set_flag(Self::STALE_REFERENCES, has_text);
        Some(replacement)
    }

    /// The entry rebuilt around its edited tree, with its text and its
    /// reference and stale-text bits; also what a defined name change gives
    /// a formula that reads the name. Moves the tree and source into the
    /// replacement, leaving the old read set for the graph edit.
    pub(crate) fn rebound(&mut self, names: NameScope<'_>) -> Option<Self> {
        let ast = self.ast.take()?;
        let features = ParseFeatures {
            names: self.uses_names(),
            table_refs: self.uses_tables(),
            detached_sheets: true,
            #[cfg(feature = "analysis")]
            pivot_data: self.calls_pivot_data(),
            ..ParseFeatures::default()
        };
        let mut replacement =
            Self::parsed_source(ast, names, std::mem::take(&mut self.source), features);
        replacement.flags |= self.flags & (Self::REFERENCE | Self::STALE_REFERENCES);
        Some(replacement)
    }

    /// Follows a row or column edit; the references that the edit back does
    /// not restore go to `lost`. Returns whether any reference changed.
    pub(crate) fn follow_edit(
        &mut self,
        edit: &impl StructuralEdit,
        names: NameScope<'_>,
        lost: &mut LostReferences,
    ) -> bool {
        self.rewrite_ast(names, |ast| follow_edit(ast, edit, lost))
    }

    /// What the cell of this entry on `sheet` held before the edit that lost
    /// `lost`: the references `edit` puts back, and the lost ones as they were.
    /// `None` only for an entry without a tree, which no edit changes.
    pub(crate) fn source_before(
        &self,
        edit: &impl StructuralEdit,
        lost: &LostReferences,
        sheet: SheetHandle,
        names: &WrittenNames<'_>,
    ) -> Option<SourceBefore> {
        let mut ast = self.ast.clone()?;
        follow_edit_back(&mut ast, edit);
        lost.put_back(&mut ast);
        if self.is_reference() {
            return referenced_cell(&ast, sheet).map(SourceBefore::Reference);
        }
        Some(SourceBefore::Formula(write_references(
            &self.source,
            &ast,
            names,
        )))
    }

    /// Follow the rename of the sheet `handle` to `name`. A name qualified
    /// by that sheet (`Sheet2!Rate`) keeps reading it and is written with
    /// the new name.
    pub(crate) fn rename_sheet(
        &mut self,
        handle: SheetHandle,
        name: &str,
        names: NameScope<'_>,
    ) -> bool {
        let uses_names = self.uses_names();
        self.rewrite_ast(names, |ast| {
            rename_sheet_refs(ast, handle, name)
                | (uses_names && names.table().uses_qualifying_sheet(ast, handle))
        })
    }

    /// Writes the references of a text that an edit marked as the workbook
    /// spells its names now, after a rename that changed only the case of one.
    /// [`Self::source`] does so by itself after any other rename.
    pub(crate) fn respell(&mut self, names: &WrittenNames<'_>) {
        let stale = self.flags & Self::STALE_REFERENCES != 0;
        if let Some(ast) = self.ast.as_ref().filter(|_| stale) {
            self.source = write_references_as(&self.source, ast, names, Spelling::Current);
            self.set_flag(Self::STALE_REFERENCES, false);
        }
    }

    /// Make the references to the removed sheet `handle` `#REF!`, as Excel
    /// does; a name qualified by it reads and is written as `#REF!` too.
    /// Only a formula that may use a name is walked for qualified names.
    pub(crate) fn invalidate_sheet(&mut self, handle: SheetHandle, names: NameScope<'_>) -> bool {
        let uses_names = self.uses_names();
        self.rewrite_ast(names, |ast| {
            invalidate_sheet_refs(ast, handle)
                | (uses_names && names.table().uses_qualifying_sheet(ast, handle))
        })
    }

    /// Follow a block of cells that moved; see [`move_cell_refs`]. The
    /// formula is on `names.sheet`.
    pub(crate) fn move_cells(&mut self, names: NameScope<'_>, edit: &CellMove) -> bool {
        self.rewrite_ast(names, |ast| move_cell_refs(ast, names.sheet, edit))
    }

    /// Point the entry's references to a sheet of another workbook at the
    /// link sheet `handle` (`Some`), or back to unresolved references when
    /// the link sheet `key` names goes away (`None`).
    pub(crate) fn relink_sheet(
        &mut self,
        key: &str,
        handle: Option<SheetHandle>,
        names: NameScope<'_>,
        sheet_names: &[String],
    ) -> bool {
        let Some(ast) = &mut self.ast else {
            return false;
        };
        if !relink_sheet_refs(ast, key, handle, sheet_names) {
            return false;
        }

        // A relinked reference writes the same text, so the source stays as
        // the user wrote it instead of being written again from the tree.
        self.reads = rewritten_reads(ast, names);
        true
    }

    /// Re-places the entry's 3-D references in the tab `order`;
    /// `sheet_names` holds the sheet name of each handle. Returns whether
    /// anything changed.
    pub(crate) fn refresh_sheet_spans(
        &mut self,
        order: &[SheetHandle],
        sheet_names: &[String],
        names: NameScope<'_>,
    ) -> bool {
        self.rewrite_ast(names, |ast| refresh_sheet_spans(ast, order, sheet_names))
    }

    /// Heap allocations owned by this formula entry. The inline entry is
    /// accounted by the workbook's formula slot array.
    pub(crate) fn heap_memory_stats(&self, out: &mut MemoryOwnerStats) {
        out.add_payload(self.source.len(), self.source.capacity());
        out.add_payload(
            self.reads
                .cells
                .len()
                .saturating_mul(size_of::<AbsCellKey>()),
            self.reads
                .cells
                .capacity()
                .saturating_mul(size_of::<AbsCellKey>()),
        );
        out.add_payload(
            self.reads
                .ranges
                .len()
                .saturating_mul(size_of::<CellRange>()),
            self.reads
                .ranges
                .capacity()
                .saturating_mul(size_of::<CellRange>()),
        );
        if let Some(ast) = &self.ast {
            ast.heap_memory_stats(out);
        }
    }
}

// The largest stored error code is `COUNT` (see `FormulaEntry::flags`), so it
// must fit in the mask.
const _: () = assert!(
    FormulaError::COUNT <= FormulaEntry::ERROR_MASK as usize,
    "every formula error code fits in the error bits of FormulaEntry"
);

pub(crate) fn cell_key(row: usize, column: usize) -> Option<CellKey> {
    Some((u32::try_from(row).ok()?, u32::try_from(column).ok()?))
}

pub(crate) enum InternSlot {
    One(u32),
    Many(Vec<u32>),
}

/// The intern map's keys are already 64-bit string hashes; re-hashing them
/// through `SipHash` on every probe is unnecessary. This hasher passes the key
/// through untouched.
#[derive(Default)]
pub(crate) struct IdentityHasher(u64);

impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, _: &[u8]) {
        unreachable!("IdentityHasher is only used with u64 keys");
    }

    fn write_u64(&mut self, key: u64) {
        self.0 = key;
    }
}
fn string_hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

const STRING_COLLECTION_FLOOR_BYTES: usize = 256 * 1024;

/// Pool ids by the hash of their text.
#[expect(
    clippy::disallowed_types,
    reason = "keys are already hashes of the text, so the hasher passes them through unchanged"
)]
type InternLookup =
    std::collections::HashMap<u64, InternSlot, std::hash::BuildHasherDefault<IdentityHasher>>;

/// Dictionary-encoded string pool backed by one contiguous UTF-8 arena.
///
/// `Vec<String>` costs a 12-byte header plus a separate heap allocation per
/// entry on wasm32; at a million distinct strings that is tens of megabytes of
/// headers and allocator slack. The arena stores every string back to back in
/// one buffer with an 8-byte `(offset, len)` span per id, keeping pool text
/// cache-contiguous for filter/search scans.
pub(crate) struct StringStorage {
    bytes: Vec<u8>,
    spans: Vec<PoolSpan>,
    lookup: InternLookup,
    pub(crate) epoch: u32,
    pub(crate) next_collection_bytes: usize,
}

#[derive(Clone, Copy)]
struct PoolSpan {
    offset: u32,
    len: u32,
}

/// The result of [`StringStorage::collection`].
pub(crate) struct StringCollection {
    pub(crate) strings: StringStorage,
    /// Each old id's new id, `NO_STRING` for a dropped string.
    pub(crate) remap: Vec<u32>,
}

impl StringStorage {
    pub(crate) fn new() -> Self {
        Self {
            bytes: Vec::new(),
            spans: Vec::new(),
            lookup: InternLookup::default(),
            epoch: 0,
            next_collection_bytes: STRING_COLLECTION_FLOOR_BYTES,
        }
    }

    /// Text for a pool id; `None` when out of range. O(1), allocation-free.
    #[expect(
        unsafe_code,
        reason = "pool text is valid UTF-8 by construction; a checked `str` slice measured 35 instead of 23 native instructions per read"
    )]
    pub(crate) fn get(&self, id: u32) -> Option<&str> {
        let span = self.spans.get(usize_from_u32(id))?;
        let start = usize_from_u32(span.offset);
        let bytes = &self.bytes[start..start + usize_from_u32(span.len)];
        // SAFETY: `push` only appends whole valid UTF-8 strings, and every
        // span covers exactly one pushed string.
        Some(unsafe { std::str::from_utf8_unchecked(bytes) })
    }

    fn push(&mut self, text: &str) -> u32 {
        let id = u32_from_usize(self.spans.len());
        let offset = u32_from_usize(self.bytes.len());
        self.bytes.extend_from_slice(text.as_bytes());
        self.spans.push(PoolSpan {
            offset,
            len: u32_from_usize(text.len()),
        });
        id
    }

    /// The pool id of `text`, without adding it; `None` when the pool does
    /// not hold it. The pool holds each text once, so two cells hold the same
    /// text exactly when they hold the same id.
    pub(crate) fn find(&self, text: &str) -> Option<u32> {
        match self.lookup.get(&string_hash(text))? {
            InternSlot::One(id) => (self.get(*id) == Some(text)).then_some(*id),
            InternSlot::Many(ids) => ids.iter().copied().find(|&id| self.get(id) == Some(text)),
        }
    }

    /// Interns `text`. It repeats the lookup of [`Self::find`] instead of
    /// calling a shared helper: a shared helper made a 100,000-row sparse
    /// page write 10% slower in WASM (36.7 to 40.4 ms).
    pub(crate) fn intern(&mut self, text: &str) -> u32 {
        let hash = string_hash(text);

        let found = match self.lookup.get(&hash) {
            Some(InternSlot::One(id)) => (self.get(*id) == Some(text)).then_some(*id),
            Some(InternSlot::Many(ids)) => {
                ids.iter().copied().find(|&id| self.get(id) == Some(text))
            }
            None => None,
        };
        if let Some(id) = found {
            return id;
        }

        let id = self.push(text);

        match self.lookup.get_mut(&hash) {
            None => {
                self.lookup.insert(hash, InternSlot::One(id));
            }
            Some(slot) => match slot {
                InternSlot::One(previous) => *slot = InternSlot::Many(vec![*previous, id]),
                InternSlot::Many(ids) => ids.push(id),
            },
        }

        id
    }

    pub(crate) const fn len(&self) -> usize {
        self.spans.len()
    }

    pub(crate) const fn retained_bytes(&self) -> usize {
        self.bytes.len() + self.spans.len() * size_of::<PoolSpan>()
    }

    /// A new pool that holds only the strings `marks` marks, with the map
    /// from old ids. `None` when a reservation fails, or, unless `force`,
    /// when a collection would free too little. The caller remaps its roots
    /// only after this returns, so a failed reservation leaves the old pool
    /// and epoch intact.
    pub(crate) fn collection(&self, marks: &[bool], force: bool) -> Option<StringCollection> {
        let live_count = marks.iter().filter(|&&marked| marked).count();
        let live_utf8 = self
            .spans
            .iter()
            .zip(marks)
            .filter(|(_, marked)| **marked)
            .map(|(span, _)| span.len as usize)
            .sum::<usize>();
        let live_bytes = live_utf8 + live_count * size_of::<PoolSpan>();

        if !force
            && (self.retained_bytes() <= live_bytes.saturating_mul(2)
                || self.retained_bytes() - live_bytes < STRING_COLLECTION_FLOOR_BYTES)
        {
            return None;
        }

        let mut replacement = Self::new();
        replacement.bytes.try_reserve_exact(live_utf8).ok()?;
        replacement.spans.try_reserve_exact(live_count).ok()?;
        replacement.lookup.try_reserve(live_count).ok()?;

        let mut remap = Vec::new();
        remap.try_reserve_exact(self.len()).ok()?;
        remap.resize(self.len(), NO_STRING);

        for (id, &marked) in marks.iter().enumerate() {
            if marked {
                remap[id] = replacement.intern(self.get(id as u32)?);
            }
        }

        replacement.epoch = self.epoch.wrapping_add(1);
        replacement.next_collection_bytes = live_bytes
            .saturating_mul(2)
            .saturating_add(STRING_COLLECTION_FLOOR_BYTES);

        Some(StringCollection {
            strings: replacement,
            remap,
        })
    }

    pub(crate) const fn postpone_collection(&mut self) {
        self.next_collection_bytes = self
            .retained_bytes()
            .saturating_mul(2)
            .saturating_add(STRING_COLLECTION_FLOOR_BYTES);
    }

    /// Drops the spare capacity that growth left in the pool, keeping every
    /// id: what [`Self::collection`] releases when no string is dead.
    pub(crate) fn release_slack(&mut self) {
        self.bytes.shrink_to_fit();
        self.spans.shrink_to_fit();
        self.lookup.shrink_to_fit();
    }

    pub(crate) fn index_memory_stats(&self) -> MemoryOwnerStats {
        let mut stats = MemoryOwnerStats::default();
        stats.add_hash_table::<u64, InternSlot>(self.lookup.len(), self.lookup.capacity());

        for slot in self.lookup.values() {
            if let InternSlot::Many(ids) = slot {
                stats.add_vec::<u32>(ids.len(), ids.capacity());
            }
        }

        stats
    }

    /// Lowers the collection threshold to its floor. A destructive bulk
    /// change can leave many dead strings, and no later growth may come to
    /// pass the old threshold.
    pub(crate) const fn request_collection(&mut self) {
        self.next_collection_bytes = STRING_COLLECTION_FLOOR_BYTES;
    }
}

impl StringStorage {
    pub(crate) fn memory_stats(&self) -> (MemoryOwnerStats, MemoryOwnerStats) {
        let mut utf8 = MemoryOwnerStats::default();
        utf8.add_vec::<u8>(self.bytes.len(), self.bytes.capacity());
        let mut spans = MemoryOwnerStats::default();
        spans.add_vec::<PoolSpan>(self.spans.len(), self.spans.capacity());
        (utf8, spans)
    }
}

pub(crate) fn string_from_pool(strings: &StringStorage, pool_id: u32) -> Option<String> {
    string_from_pool_ref(strings, pool_id).map(str::to_owned)
}

pub(crate) fn string_from_pool_ref(strings: &StringStorage, pool_id: u32) -> Option<&str> {
    if pool_id == NO_STRING {
        return None;
    }
    strings.get(pool_id)
}
