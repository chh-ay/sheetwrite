//! Bulk render-window assembly: one boundary crossing per visible window,
//! including the conditional-format rules evaluated against it.

use rustc_hash::FxHashMap;
use sheetwrite_document::{is_within, Formula};

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::statistics::percentile;
use crate::eval::ConditionalPlace;
use crate::formula_slots::{FormulaResults, FormulaStore};
use crate::sheet_handle::SheetHandle;

use crate::calc::{relative_reach, translate_relative_refs, Ast, Func, SHEET_COLS, SHEET_ROWS};
use crate::cells::{payload_num, payload_str_id, DenseColumn, StyledCell};
use crate::sheet::{formula_error_kind, formula_error_with_entry, SheetData};
use crate::store::CellStore;
use crate::types::{
    cell_key, FormulaError, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER,
    KIND_STRING, NO_STRING,
};
use conditional::{cond_matches_for_window, CondWindow, Shown, WindowRows};

mod conditional;
mod made_rules;
mod rules;

pub(crate) use rules::ConditionalRules;

/// Global style id of a cell with no style of its own.
const NO_STYLE_ID: u32 = 0;

/// Matches of one window are reported as one bit per rule, in words of this
/// many bits.
const MASK_BITS: usize = 32;

/// A formula rule's parsed expression, written for the rule range's top-left
/// cell, and its [`relative_reach`]: how far its references can move before
/// one leaves the sheet.
pub(crate) struct FormulaRule {
    ast: Ast,
    reach: (u32, u32),
}

/// Whether `ast` has one value at every cell of a row: no reference moves
/// with the column, and nothing reads the column of the cell it is read for
/// or draws a random number for each cell. Defined names, table
/// references, and custom and LAMBDA calls count as varying, since their
/// content is not read here.
pub(crate) fn same_across_row(ast: &Ast) -> bool {
    match ast {
        Ast::Cell(.., flags) | Ast::AbsCell(.., flags) => flags.col_abs(),
        Ast::Detached(reference) => same_across_row(&reference.target),
        Ast::Range(.., flags) | Ast::AbsRange(.., flags) => {
            flags.start.col_abs() && flags.end.col_abs()
        }
        Ast::SheetSpan(span) => span.flags.start.col_abs() && span.flags.end.col_abs(),
        Ast::Func(Func::Column | Func::Cell | Func::Indirect, ..)
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::UnknownFunc(_)
        | Ast::Lambda(_)
        | Ast::Parameter { .. }
        | Ast::RegexPattern(_) => false,
        Ast::Func(func, ..) if func.draws_random() => false,
        Ast::Func(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. } => !ast.any_child(&mut |child| !same_across_row(child)),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::InvalidRef
        | Ast::LetName { .. }
        | Ast::Array(_) => true,
    }
}

/// A cell a rule covers, and its distance in rows and columns from the cell
/// the rule's formula is written for: negative in an area above or left of
/// a rule's first area.
#[derive(Clone, Copy)]
pub(crate) struct CoveredCell {
    target: (u32, u32),
    shift: (i64, i64),
}

impl CoveredCell {
    pub(crate) const fn target(self) -> (u32, u32) {
        self.target
    }

    /// `written_at` is the cell the formula is written for.
    pub(crate) fn new(target: (u32, u32), written_at: (u32, u32)) -> Self {
        Self {
            target,
            shift: (
                i64::from(target.0) - i64::from(written_at.0),
                i64::from(target.1) - i64::from(written_at.1),
            ),
        }
    }
}

impl FormulaRule {
    /// `None` when the formula is too long or can't be read.
    pub(crate) fn new(store: &CellStore, source: &str, sheet: SheetHandle) -> Option<Self> {
        conditional_formula(store, source, sheet).map(Self::from_ast)
    }

    pub(crate) fn from_ast(ast: Ast) -> Self {
        let reach = relative_reach(&ast);
        Self { ast, reach }
    }

    /// The expression as the cell reads it.
    pub(crate) fn seen_from(&self, cell: CoveredCell) -> Ast {
        translated_formula(&self.ast, cell.shift)
    }

    fn holds(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        cell: CoveredCell,
        results: &mut FormulaResults,
    ) -> bool {
        match self.result_at(store, sheet, cell, results) {
            Value::Bool(holds) => holds,
            Value::Number(number) => number != 0.0,
            Value::Text(_) | Value::Blank | Value::Error(_) => false,
        }
    }

    /// What the formula gives at `cell`. The expression is read in place
    /// with the cell's shift. Where the shift would move a reference out of
    /// the sheet or is negative, or the formula reads a defined name holding
    /// a relative reference, a translated copy keeps the result of placing
    /// the formula at the cell: `#REF!` for the moved reference, the name
    /// where it was.
    pub(crate) fn result_at(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        cell: CoveredCell,
        results: &mut FormulaResults,
    ) -> Value {
        let CoveredCell { target, shift } = cell;
        results.clear();
        let in_place = match (u32::try_from(shift.0), u32::try_from(shift.1)) {
            (Ok(rows), Ok(columns))
                if rows.saturating_add(self.reach.0) <= SHEET_ROWS
                    && columns.saturating_add(self.reach.1) <= SHEET_COLS =>
            {
                Some((rows, columns))
            }
            (Ok(_) | Err(_), Ok(_) | Err(_)) => None,
        };
        if let Some(offset) = in_place {
            let place = ConditionalPlace {
                sheet,
                target,
                shift: offset,
            };
            store.eval_conditional_ast(&self.ast, place, results)
        } else {
            let translated = translated_formula(&self.ast, shift);
            let place = ConditionalPlace {
                sheet,
                target,
                shift: (0, 0),
            };
            store.eval_conditional_ast(&translated, place, results)
        }
    }
}

/// A copy of `ast` placed `shift` rows and columns further, for the rare
/// cell [`FormulaRule::holds`] cannot read in place.
#[cold]
#[inline(never)]
fn translated_formula(ast: &Ast, shift: (i64, i64)) -> Ast {
    let mut translated = ast.clone();
    translate_relative_refs(&mut translated, shift.0, shift.1);
    translated
}

/// `source` parsed for `sheet` at A1; `None` when it is too long or does not parse.
fn conditional_formula(store: &CellStore, source: &str, sheet: SheetHandle) -> Option<Ast> {
    is_within(source, Formula::UNITS_MAX)
        .then(|| store.parse_formula_entry(source, sheet, 0, 0).ast)
        .flatten()
}

impl CellStore {
    pub fn get_window(
        &self,
        sheet: u32,
        row_start: usize,
        row_end: usize,
        columns: &[u32],
    ) -> WindowView {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return WindowView::empty(self.strings.epoch);
        };
        let clamped_row_start = row_start.min(data.cells.row_count());
        let clamped_row_end = row_end.min(data.cells.row_count());
        let n_rows = clamped_row_end.saturating_sub(clamped_row_start);
        let n_cols = columns.len();
        let Some(mut cells) = WindowCells::new(n_rows, n_cols) else {
            return WindowView::empty(self.strings.epoch);
        };
        let source = WindowSource {
            sheet: data,
            slots: &self.formula_slots,
        };

        for (col_index, &col_u) in columns.iter().enumerate() {
            let column = col_u as usize;
            if column >= data.cells.n_cols() {
                continue;
            }

            visit_column_cells(
                data,
                clamped_row_start..clamped_row_end,
                column,
                |row, resolved| {
                    let slot = (row - clamped_row_start) * n_cols + col_index;
                    cells.fill(source, WindowCell { row, column, slot }, resolved);
                },
            );
        }

        let row_start_u = clamped_row_start as u32;
        let rows = WindowRows {
            at: |ri: usize| row_start_u + ri as u32,
            first: row_start_u,
            last: (clamped_row_end as u32).saturating_sub(1),
        };
        let cond = cond_matches_for_window(self, handle, &rows, columns, &cells);

        WindowView::new(self.strings.epoch, cells, cond)
    }

    pub fn get_window_rows(&self, sheet: u32, rows: &[u32], columns: &[u32]) -> WindowView {
        let handle = SheetHandle::from_raw(sheet);
        let Some(cells) = self.read_rows(handle, rows, columns) else {
            return WindowView::empty(self.strings.epoch);
        };

        let window_rows = WindowRows {
            at: |ri: usize| rows[ri],
            first: rows.iter().copied().min().unwrap_or_default(),
            last: rows.iter().copied().max().unwrap_or_default(),
        };
        let cond = cond_matches_for_window(self, handle, &window_rows, columns, &cells);

        WindowView::new(self.strings.epoch, cells, cond)
    }

    /// `None` for a sheet that doesn't exist, and for more cells than can be counted.
    pub(crate) fn read_rows(
        &self,
        handle: SheetHandle,
        rows: &[u32],
        columns: &[u32],
    ) -> Option<WindowCells> {
        let data = self.sheets.get(handle.index())?;
        let n_cols = columns.len();
        let mut cells = WindowCells::new(rows.len(), n_cols)?;
        let source = WindowSource {
            sheet: data,
            slots: &self.formula_slots,
        };

        for (col_index, &col_u) in columns.iter().enumerate() {
            let column = col_u as usize;
            if column >= data.cells.n_cols() {
                continue;
            }

            if let Some(dense) = data.cells.dense_column(column) {
                cells.fill_dense_rows(source, dense, rows, (column, col_index, n_cols));
                continue;
            }

            data.cells
                .visit_paged_rows(rows, column, |row_index, row, resolved| {
                    let slot = row_index * n_cols + col_index;
                    cells.fill(source, WindowCell { row, column, slot }, resolved);
                });
        }

        Some(cells)
    }
}

/// Calls `visit` with each row of `rows` in column `column` of `sheet` and the
/// cell stored there: its kind, payload and style, or `None` when the cell
/// is not loaded.
#[inline(always)]
fn visit_column_cells(
    sheet: &SheetData,
    rows: std::ops::Range<usize>,
    column: usize,
    mut visit: impl FnMut(usize, Option<StyledCell>),
) {
    if let Some(dense) = sheet.cells.dense_column(column) {
        for row in rows {
            visit(row, Some(dense.cell(row)));
        }
        return;
    }

    let mut start = sheet.cells.index(rows.start, column);
    let end = sheet.cells.index(rows.end, column);
    while start < end {
        let run = sheet.cells.run(start, end);
        run.visit_paged(|cell_index, resolved| {
            visit(cell_index - sheet.cells.column_start(column), resolved);
        });
        start = run.end;
    }
}

/// The sheet a window reads, with the formula store its entries live in.
#[derive(Clone, Copy)]
struct WindowSource<'a> {
    sheet: &'a SheetData,
    slots: &'a FormulaStore,
}

/// A sheet cell a window shows, with its `slot` in the window's
/// row-major cells.
#[derive(Clone, Copy)]
struct WindowCell {
    row: usize,
    column: usize,
    slot: usize,
}

/// Cells of one render window, row-major over `n_rows x n_cols`, written in
/// place into the packed layout the host decodes: the header, then the kinds,
/// the numbers (8-byte aligned), the pool string ids, the window-local string
/// ids and the window-local style ids. [`WindowCells::into_packed`] appends
/// the style dictionary and the conditional matches and writes the header.
pub(crate) struct WindowCells {
    n_rows: usize,
    n_cols: usize,
    cell_count: usize,
    packed: Vec<u8>,
    numbers_start: usize,
    string_ids_start: usize,
    string_index_start: usize,
    style_index_start: usize,
    /// Window-local formula-error sentinels, indexed by the local string ids.
    strings: Vec<String>,
    style_dict: Vec<u32>,
    /// The places of the styles in `style_dict` after the first [`SCANNED_STYLES`].
    later_styles: FxHashMap<u32, u32>,
    error_slots: [i32; FormulaError::SHOWN_COUNT],
}

// A zeroed kind is an empty cell, and the all-ones bytes the pool and local
// string sections start as read back as `NO_STRING` and -1.
const _: () = assert!(
    KIND_EMPTY == 0 && NO_STRING == u32::MAX,
    "a new window's zero and all-ones bytes must read as empty cells without strings"
);

/// Room for the style dictionary after the cell sections: a window holds a
/// handful of styles, so appending it does not move the buffer.
const STYLE_DICT_RESERVE_BYTES: usize = SCANNED_STYLES * size_of::<u32>();
const SCANNED_STYLES: usize = 16;

impl WindowCells {
    /// `None` when the window's byte length overflows `usize`.
    fn new(n_rows: usize, n_cols: usize) -> Option<Self> {
        let cell_count = n_rows.checked_mul(n_cols)?;
        let numbers_start = align_to_8(WINDOW_PACKED_HEADER_BYTES.checked_add(cell_count)?)?;
        let string_ids_start = numbers_start.checked_add(cell_count.checked_mul(8)?)?;
        let string_index_start = string_ids_start.checked_add(cell_count.checked_mul(4)?)?;
        let style_index_start = string_index_start.checked_add(cell_count.checked_mul(4)?)?;
        let cells_end = style_index_start.checked_add(cell_count.checked_mul(4)?)?;
        let mut packed = Vec::with_capacity(cells_end.checked_add(STYLE_DICT_RESERVE_BYTES)?);
        // Header and kinds (empty), padding and numbers (0.0).
        packed.resize(string_ids_start, 0);
        // No pool string, no local string.
        packed.resize(style_index_start, u8::MAX);
        // Slots stay 0 for cells the window skips (past the sheet's edge, or
        // not loaded), so local slot 0 must mean "no style".
        packed.resize(cells_end, 0);
        Some(Self {
            n_rows,
            n_cols,
            cell_count,
            packed,
            numbers_start,
            string_ids_start,
            string_index_start,
            style_index_start,
            strings: Vec::new(),
            style_dict: vec![NO_STYLE_ID],
            later_styles: FxHashMap::default(),
            error_slots: [-1i32; FormulaError::SHOWN_COUNT],
        })
    }

    /// A window of no cells: the header alone, whose length cannot overflow.
    fn empty() -> Self {
        const START: usize = (WINDOW_PACKED_HEADER_BYTES + 7) & !7;
        let mut packed = Vec::with_capacity(START + STYLE_DICT_RESERVE_BYTES);
        packed.resize(START, 0);
        Self {
            n_rows: 0,
            n_cols: 0,
            cell_count: 0,
            packed,
            numbers_start: START,
            string_ids_start: START,
            string_index_start: START,
            style_index_start: START,
            strings: Vec::new(),
            style_dict: vec![NO_STYLE_ID],
            later_styles: FxHashMap::default(),
            error_slots: [-1i32; FormulaError::SHOWN_COUNT],
        }
    }

    /// [`Self::fill`] for the rows `rows` of `dense`, column `column` of the
    /// source, which the window shows in its column `col_index` of `n_cols`.
    /// A row past the sheet stays empty.
    #[inline]
    fn fill_dense_rows(
        &mut self,
        source: WindowSource<'_>,
        dense: DenseColumn<'_>,
        rows: &[u32],
        (column, col_index, n_cols): (usize, usize, usize),
    ) {
        let row_count = source.sheet.cells.row_count();
        let in_sheet = rows
            .iter()
            .enumerate()
            .filter(|&(_, &row)| (row as usize) < row_count);
        for (row_index, &row) in in_sheet {
            let sheet_row = row as usize;
            let at = WindowCell {
                row: sheet_row,
                column,
                slot: row_index * n_cols + col_index,
            };
            self.fill(source, at, Some(dense.cell(sheet_row)));
        }
    }

    /// The place of a style in `style_dict`. Most windows hold a handful of styles, and then a
    /// scan beats a map in every frame.
    fn local_style_index(&mut self, style_id: u32) -> u32 {
        let styles = &mut self.style_dict;
        let mut scanned = styles.iter().take(SCANNED_STYLES);
        if let Some(place) = scanned.position(|&known| known == style_id) {
            return u32_from_usize(place);
        }

        let is_short = styles.len() < SCANNED_STYLES;
        let mut added = || {
            styles.push(style_id);
            u32_from_usize(styles.len() - 1)
        };
        if is_short {
            added()
        } else {
            *self.later_styles.entry(style_id).or_insert_with(added)
        }
    }

    /// Write the cell `at` of `source` into its window slot. `None` marks an
    /// unloaded cell; its payload must not be read before this check.
    #[inline(always)]
    fn fill(&mut self, source: WindowSource<'_>, at: WindowCell, resolved: Option<StyledCell>) {
        let WindowSource { sheet, slots } = source;
        let WindowCell { row, column, slot } = at;
        let Some(StyledCell {
            kind: stored_kind,
            payload,
            style,
        }) = resolved
        else {
            self.set_error(slot, (FormulaError::Loading, KIND_STRING));
            return;
        };

        let style_index = self.local_style_index(style);
        self.write(self.style_index_start, slot, style_index.to_le_bytes());

        match stored_kind {
            KIND_NUMBER | KIND_BOOL => {
                self.set_kind(slot, stored_kind);
                self.write(self.numbers_start, slot, payload_num(payload).to_le_bytes());
            }
            KIND_STRING => {
                // A string cell without pool text stays empty.
                let pool_id = payload_str_id(payload);
                if pool_id != NO_STRING {
                    self.set_kind(slot, KIND_STRING);
                    self.write(self.string_ids_start, slot, pool_id.to_le_bytes());
                }
            }
            KIND_ERROR => self.set_error(slot, sheet.stored_error(row, column, payload)),
            KIND_FORMULA => {
                let key = cell_key(row, column);
                let entry = key.and_then(|cell| sheet.formulas.get(cell, slots));
                let error = key.and_then(|cell| formula_error_with_entry(sheet, cell, entry));
                if let Some(found) = error {
                    self.set_error(slot, (found, formula_error_kind(found)));
                } else {
                    self.set_kind(slot, KIND_NUMBER);
                    self.write(self.numbers_start, slot, payload_num(payload).to_le_bytes());
                }
            }
            _ => self.set_kind(slot, stored_kind),
        }
    }

    fn set_kind(&mut self, slot: usize, kind: u8) {
        self.packed[WINDOW_PACKED_HEADER_BYTES + slot] = kind;
    }

    /// Show an error's sentinel in the cell at `slot`, of its kind (`SheetData::stored_error`).
    fn set_error(&mut self, slot: usize, (error, kind): (FormulaError, u8)) {
        let local = local_error_index(error, &mut self.error_slots, &mut self.strings);
        self.set_kind(slot, kind);
        self.write(self.string_index_start, slot, local.to_le_bytes());
    }

    /// Write the `N`-byte value of the cell at `slot` into the section at `section_start`.
    #[inline(always)]
    fn write<const N: usize>(&mut self, section_start: usize, slot: usize, bytes: [u8; N]) {
        let at = section_start + slot * N;
        self.packed[at..at + N].copy_from_slice(&bytes);
    }

    /// The `N`-byte value of the cell at `slot` in the section at `section_start`.
    fn read<const N: usize>(&self, section_start: usize, slot: usize) -> [u8; N] {
        let at = section_start + slot * N;
        let mut bytes = [0; N];
        bytes.copy_from_slice(&self.packed[at..at + N]);
        bytes
    }

    pub(crate) fn kind(&self, slot: usize) -> u8 {
        self.packed[WINDOW_PACKED_HEADER_BYTES + slot]
    }

    /// 1 and 0 for a boolean.
    pub(crate) fn number(&self, slot: usize) -> f64 {
        f64::from_le_bytes(self.read(self.numbers_start, slot))
    }

    pub(crate) fn pool_string_id(&self, slot: usize) -> u32 {
        u32::from_le_bytes(self.read(self.string_ids_start, slot))
    }

    /// `None` for a cell without an error.
    pub(crate) fn error_text(&self, slot: usize) -> Option<&str> {
        let index = usize::try_from(self.local_string_id(slot)).ok()?;
        self.strings.get(index).map(String::as_str)
    }

    /// The numbers of the styles that its cells have themselves.
    pub(crate) fn styles(&self) -> &[u32] {
        &self.style_dict
    }

    /// The place of a cell's style in [`Self::styles`].
    pub(crate) fn style_index(&self, slot: usize) -> usize {
        usize_from_u32(u32::from_le_bytes(self.read(self.style_index_start, slot)))
    }

    fn local_string_id(&self, slot: usize) -> i32 {
        i32::from_le_bytes(self.read(self.string_index_start, slot))
    }
    /// The packed window with the conditional section of `cond` and the
    /// count of its local strings; `None` when `cond` has another number of
    /// masks than its cells need or a count overflows the header.
    fn into_packed(self, cond: &CondWindow, local_string_count: usize) -> Option<Vec<u8>> {
        let Self {
            n_rows,
            n_cols,
            cell_count,
            mut packed,
            style_dict,
            ..
        } = self;
        if cond.masks.len() != cell_count.checked_mul(cond.words())? {
            return None;
        }
        let active_count = if cond.active.is_empty() {
            None
        } else {
            Some(u32::try_from(cond.active.len()).ok()?)
        };
        let section_len = cond.section_len();
        packed.reserve_exact((style_dict.len() + section_len) * 4);
        let words = style_dict
            .iter()
            .copied()
            .chain(active_count)
            .chain(cond.active.iter().copied())
            .chain(cond.masks.iter().copied());
        for value in words {
            packed.extend_from_slice(&value.to_le_bytes());
        }
        let header = [
            WINDOW_PACKED_MAGIC,
            WINDOW_PACKED_VERSION,
            WINDOW_PACKED_HEADER_BYTES.try_into().ok()?,
            packed.len().try_into().ok()?,
            n_rows.try_into().ok()?,
            n_cols.try_into().ok()?,
            cell_count.try_into().ok()?,
            style_dict.len().try_into().ok()?,
            section_len.try_into().ok()?,
            local_string_count.try_into().ok()?,
        ];
        for (slot, word) in packed.as_chunks_mut::<4>().0.iter_mut().zip(header) {
            *slot = word.to_le_bytes();
        }
        Some(packed)
    }
}

/// Window-local index of an error's sentinel, with one slot per `FormulaError`.
fn local_error_index(
    error: FormulaError,
    slots: &mut [i32; FormulaError::SHOWN_COUNT],
    strings: &mut Vec<String>,
) -> i32 {
    let slot = &mut slots[error.slot()];
    if *slot < 0 {
        *slot = strings.len() as i32;
        strings.push(error.shown_text().to_owned());
    }
    *slot
}

/// The error that the formula at (`row`, `column`) of `data` holds.
fn formula_error(
    store: &CellStore,
    data: &SheetData,
    row: usize,
    column: usize,
) -> Option<FormulaError> {
    let cell = cell_key(row, column)?;
    let entry = data.formulas.get(cell, &store.formula_slots);
    formula_error_with_entry(data, cell, entry)
}

/// [`visit_rule_values`] over the rows and columns of one area.
fn visit_area_values<'a>(
    store: &'a CellStore,
    data: &'a SheetData,
    (rows, columns): AreaSpan,
    visit: &mut dyn FnMut(Shown<'a>),
) {
    for column in columns {
        visit_column_cells(data, rows.clone(), column, |row, resolved| {
            let Some(StyledCell { kind, payload, .. }) = resolved else {
                visit(Shown::NotLoaded);
                return;
            };
            let shown = match kind {
                KIND_FORMULA => formula_error(store, data, row, column)
                    .map_or_else(|| Shown::Number(payload_num(payload)), Shown::Error),
                KIND_NUMBER => Shown::Number(payload_num(payload)),
                KIND_BOOL => Shown::Logical(payload_num(payload) != 0.0),
                KIND_STRING => {
                    let text = store.strings.get(payload_str_id(payload));
                    Shown::Text(text.unwrap_or_default())
                }
                KIND_ERROR => Shown::Error(FormulaError::from_calculated_or_value_error(payload)),
                _ => return,
            };
            visit(shown);
        });
    }
}

/// The rows and columns of one area, clipped to the sheet.
type AreaSpan = (std::ops::Range<usize>, std::ops::Range<usize>);

const WINDOW_PACKED_MAGIC: u32 = 0x3157_4e53;
/// Version 2 lists the rules that reach the window before the masks.
const WINDOW_PACKED_VERSION: u32 = 2;
const WINDOW_PACKED_HEADER_BYTES: usize = 10 * size_of::<u32>();

/// A bulk window of resolved cells, row-major over `n_rows x n_cols`.
#[derive(Debug)]
pub struct WindowView {
    string_pool_epoch: u32,
    n_rows: u32,
    n_cols: u32,
    packed: Vec<u8>,
    strings: Vec<String>,
    conditional_values: Vec<f64>,
}

impl WindowView {
    fn new(string_pool_epoch: u32, mut cells: WindowCells, cond: CondWindow) -> Self {
        let n_rows = u32_from_usize(cells.n_rows);
        let n_cols = u32_from_usize(cells.n_cols);
        let strings = std::mem::take(&mut cells.strings);
        // The host refuses a window without a header.
        let packed = cells.into_packed(&cond, strings.len()).unwrap_or_default();
        Self {
            string_pool_epoch,
            n_rows,
            n_cols,
            packed,
            strings,
            conditional_values: cond.values,
        }
    }

    pub(crate) fn empty(epoch: u32) -> Self {
        Self::new(epoch, WindowCells::empty(), CondWindow::default())
    }
}

fn align_to_8(value: usize) -> Option<usize> {
    value.checked_add(7).map(|end| end & !7)
}

impl WindowView {
    #[must_use]
    pub const fn string_pool_epoch(&self) -> u32 {
        self.string_pool_epoch
    }

    #[must_use]
    pub const fn n_rows(&self) -> u32 {
        self.n_rows
    }

    #[must_use]
    pub const fn n_cols(&self) -> u32 {
        self.n_cols
    }

    pub fn take_packed(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.packed)
    }

    pub fn take_strings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.strings)
    }

    pub fn take_conditional_values(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.conditional_values)
    }
}

#[cfg(test)]
mod tests {
    use super::{CondWindow, WindowCells};

    #[test]
    fn packed_window_rejects_mismatched_conditional_matches() {
        let cells = WindowCells::new(1, 1).unwrap();
        let cond = CondWindow {
            active: vec![0],
            masks: vec![0, 0],
            values: Vec::new(),
        };
        assert!(
            cells.into_packed(&cond, 0).is_none(),
            "two conditional matches for one cell must not pack"
        );
    }
}
