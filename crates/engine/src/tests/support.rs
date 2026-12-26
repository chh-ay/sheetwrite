//! Fixtures shared by the engine tests and by unit tests elsewhere in the
//! crate that need loaded data.

use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{
    DocumentChanges, FrozenColumnCount, FrozenPanes, FrozenRowCount, LineRuns, RowPatch,
    SettingsChange, SheetId,
};

use super::*;
use crate::calc::{inserted_or_removed, lines_of, rewrite_axis, Ast, AxisEdit};

const TEST_SEED: u64 = 0x5EED_5EED_5EED_5EED;

/// Always 2026-07-01 15:06.
pub(crate) static TEST_CLOCK: Clock = Clock::new(|| 1_782_918_360_000.0);

pub(crate) fn test_clock() -> ChosenClock {
    ChosenClock::choose(&TEST_CLOCK).expect("no test chooses another clock")
}

impl CellStore {
    pub(crate) fn new() -> Self {
        Self::for_host(test_clock(), TEST_SEED)
    }

    /// Sets one name to a formula; whether the workbook took it.
    pub(crate) fn set_named_formula(&mut self, name: &str, scope: i32, source: &str) -> bool {
        let target = NameTarget::Formula(source);
        self.set_name(name, scope, target)
    }

    /// Sets one name to a range; whether the workbook took it.
    #[expect(
        clippy::too_many_arguments,
        reason = "a test names the range's four corners"
    )]
    pub(crate) fn set_named_range(
        &mut self,
        name: &str,
        scope: i32,
        sheet: u32,
        row_start: usize,
        col_start: usize,
        row_end: usize,
        col_end: usize,
    ) -> bool {
        let corners = [row_start, col_start, row_end, col_end];
        self.set_name(name, scope, NameTarget::Range { sheet, corners })
    }

    fn set_name(&mut self, name: &str, scope: i32, target: NameTarget<'_>) -> bool {
        let input = NameInput {
            name,
            scope,
            target,
        };
        self.set_names(&[input]).is_empty()
    }

    /// A table is on a sheet with an id, which a host gives each one at once.
    pub(crate) fn give_ids(&mut self) {
        for index in 0..self.tabs.names().len() {
            let sheet = SheetHandle::from_index(index);
            if self.tabs.is_live(sheet) && self.tabs.names()[sheet].is_empty() {
                let name = format!("Unnamed{index}");
                assert!(self.set_sheet_name(sheet.raw(), &name, &name));
            }
        }
    }

    pub(crate) fn add_sheet(&mut self, columns: usize, rows: usize) -> u32 {
        self.new_sheet(columns, rows).unwrap()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes the same arguments as `new_paged_sheet`"
    )]
    pub(crate) fn add_paged_sheet(
        &mut self,
        columns: usize,
        rows: usize,
        chunk_rows: usize,
        byte_budget: usize,
        max_dirty_cells: usize,
    ) -> u32 {
        self.new_paged_sheet(columns, rows, chunk_rows, byte_budget, max_dirty_cells)
            .unwrap()
    }

    pub(crate) fn add_external_sheet(
        &mut self,
        book: &str,
        sheet: &str,
        columns: usize,
        rows: usize,
    ) -> u32 {
        self.new_external_sheet(book, sheet, columns, rows).unwrap()
    }

    pub(crate) fn export_memory_state(&self) -> Vec<u8> {
        self.memory_state().unwrap()
    }
}

/// Loads numeric fixture data with the packed column writer.
pub(crate) fn write_number_column(
    store: &mut CellStore,
    sheet: u32,
    column: usize,
    row: usize,
    values: &[f64],
) {
    assert_eq!(
        store.set_column_block_packed(
            sheet,
            row,
            column,
            values.len(),
            1,
            &vec![KIND_NUMBER; values.len()],
            values,
            &[],
            &[0],
            &vec![0; values.len()],
            &[],
            Vec::new()
        ),
        store::BLOCK_OK,
        "numeric fixture column must load",
    );
}

pub(crate) fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

pub(crate) fn number(store: &CellStore, sheet: u32, row: usize, column: usize) -> f64 {
    store.get_cell(sheet, row, column).num()
}

pub(crate) fn string(store: &CellStore, sheet: u32, row: usize, column: usize) -> Option<String> {
    store.get_cell(sheet, row, column).string()
}

/// The formula text of a cell, empty when it holds no formula.
pub(crate) fn formula_text(store: &CellStore, sheet: u32, row: usize, column: usize) -> String {
    store.formula_source(sheet, row, column).unwrap_or_default()
}

/// Marsaglia's xorshift32 shift triple.
const XORSHIFT_SHIFTS: (u32, u32, u32) = (13, 17, 5);

/// The next xorshift32 draw below `bound`, shared by the random model tests.
pub(crate) const fn xorshift(seed: &mut u32, bound: usize) -> usize {
    let (left, right, last) = XORSHIFT_SHIFTS;
    *seed ^= *seed << left;
    *seed ^= *seed >> right;
    *seed ^= *seed << last;
    *seed as usize % bound
}

/// Cells by name, each with what is typed into it.
pub(crate) type TypedCells = &'static [(&'static str, &'static str)];

/// The row and column of a cell such as `D5`.
pub(crate) fn cell_named(name: &str) -> (usize, usize) {
    let column = usize::from(name.as_bytes()[0] - b'A');
    (name[1..].parse::<usize>().unwrap() - 1, column)
}

/// What a cell shows: its text or error code, `TRUE` or `FALSE`, its number
/// in Rust's shortest form, or "" when it is blank.
pub(crate) fn shown(store: &CellStore, sheet: u32, row: usize, column: usize) -> String {
    let cell = store.get_cell(sheet, row, column);
    match cell.string() {
        Some(text) => text,
        None if cell.kind() == KIND_EMPTY => String::new(),
        None if cell.kind() == KIND_BOOL => if cell.num() == 0.0 { "FALSE" } else { "TRUE" }.into(),
        None => cell.num().to_string(),
    }
}

/// Writes `data` from A1 of `sheet`: `=` starts a formula, `'` starts text,
/// a finite number is a number, "" leaves the cell blank and anything else
/// is text.
pub(crate) fn write_cells(store: &mut CellStore, sheet: u32, data: &[&[&str]]) {
    for (row, cells) in data.iter().enumerate() {
        for (column, &input) in cells.iter().enumerate() {
            if input.starts_with('=') {
                store.set_formula(sheet, row, column, input, 0);
            } else if let Some(text) = input.strip_prefix('\'') {
                store.set_string(sheet, row, column, text, 0);
            } else if let Some(number) = input
                .parse::<f64>()
                .ok()
                .filter(|parsed| parsed.is_finite())
            {
                store.set_number(sheet, row, column, number, 0);
            } else if !input.is_empty() {
                store.set_string(sheet, row, column, input, 0);
            } else {
                // An empty input leaves the cell blank.
            }
        }
    }
}

/// Evaluates each `(formula, expected)` case in its own row of column `column`
/// and reports every mismatch at once. `expected` is the text the cell
/// shows; `~x` is a number within one unit in the last digit of `x`, for
/// results that are published rounded, and `x±t` a number within `t` of `x`.
pub(crate) fn assert_formulas<F: AsRef<str>>(
    store: &mut CellStore,
    sheet: u32,
    column: usize,
    cases: &[(F, &str)],
) {
    let mismatches = formula_mismatches(store, sheet, column, cases);
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

/// What [`assert_formulas`] reports for `cases`, one line per mismatch.
pub(crate) fn formula_mismatches<F: AsRef<str>>(
    store: &mut CellStore,
    sheet: u32,
    column: usize,
    cases: &[(F, &str)],
) -> Vec<String> {
    for (row, (formula, _)) in cases.iter().enumerate() {
        store.set_formula(sheet, row, column, formula.as_ref(), 0);
    }
    store.commit_sources();
    cases
        .iter()
        .enumerate()
        .filter_map(|(row, (formula, expected))| {
            let actual = shown(store, sheet, row, column);
            (!shows(&actual, expected)).then(|| {
                format!(
                    "{}: expected {expected:?}, got {actual:?}",
                    formula.as_ref()
                )
            })
        })
        .collect()
}

fn shows(actual: &str, expected: &str) -> bool {
    if let Some((center_text, tolerance_text)) = expected.split_once('±') {
        let (Ok(center), Ok(tolerance)) =
            (center_text.parse::<f64>(), tolerance_text.parse::<f64>())
        else {
            return false;
        };
        return actual
            .parse::<f64>()
            .is_ok_and(|number| (number - center).abs() <= tolerance);
    }
    let Some(published) = expected.strip_prefix('~') else {
        return actual == expected;
    };
    let (mantissa, exponent) = published.split_once('E').unwrap_or((published, "0"));
    let decimals = mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let (Ok(power), Ok(expected)) = (exponent.parse::<i32>(), published.parse::<f64>()) else {
        return false;
    };
    let last_digit = power - decimals as i32;
    actual
        .parse::<f64>()
        .is_ok_and(|number| (number - expected).abs() <= 10f64.powi(last_digit))
}

/// One sheet with `data` from A1 and the cases in the column after it.
pub(crate) fn assert_results_on<F: AsRef<str>>(data: &[&[&str]], cases: &[(F, &str)]) {
    let width = data.iter().map(|row| row.len()).max().unwrap_or(0);
    let mut store = CellStore::new();
    let sheet = store.add_sheet(width + 1, data.len().max(cases.len()).max(1));
    write_cells(&mut store, sheet, data);
    assert_formulas(&mut store, sheet, width, cases);
}

/// Sets the table `id` named `name` over the cells `[first_row, first_col,
/// last_row, last_col]` of `sheet`, with a header row, no totals row and one
/// column for each `(id, name)` of `columns`.
pub(crate) fn set_header_table(
    store: &mut CellStore,
    (id, name): (&str, &str),
    sheet: u32,
    [first_row, first_col, last_row, last_col]: [usize; 4],
    columns: &[(&str, &str)],
) -> bool {
    let (column_ids, column_names) = columns
        .iter()
        .map(|&(column_id, column_name)| (column_id.to_owned(), column_name.to_owned()))
        .unzip();
    store.give_ids();
    store.set_table(
        id,
        name,
        sheet,
        first_row,
        first_col,
        last_row,
        last_col,
        true,
        false,
        column_ids,
        column_names,
        MadeBy::ThisPerson,
    )
}

/// Formula evaluations that `recalculate` runs.
pub(crate) fn evaluations(recalculate: impl FnOnce()) -> usize {
    eval::FORMULA_EVALUATIONS.with(|count| count.set(0));
    recalculate();
    eval::FORMULA_EVALUATIONS.with(std::cell::Cell::get)
}

/// The tree of the formula at (`row`, `column`), as an address that changes
/// when the formula is parsed or bound again.
pub(crate) fn tree_address(
    store: &CellStore,
    sheet: u32,
    row: u32,
    column: u32,
) -> Option<*const Ast> {
    let entry = store.sheets[SheetHandle::from_raw(sheet)]
        .formulas
        .get((row, column), &store.formula_slots)?;
    entry.ast.as_ref().map(std::ptr::from_ref)
}

pub(crate) struct DecodedWindow {
    pub(crate) kinds: Vec<u8>,
    pub(crate) string_index: Vec<i32>,
    pub(crate) style_index: Vec<u32>,
    pub(crate) style_dict: Vec<u32>,
    pub(crate) cond_matches: Vec<u64>,
    pub(crate) strings: Vec<String>,
}

pub(crate) fn decode_window(mut view: WindowView) -> DecodedWindow {
    let packed = view.take_packed();
    assert!(
        packed.len() >= 40,
        "the packed window holds its 40-byte header"
    );
    let word = |index: usize| {
        u32::from_le_bytes(
            packed[index * 4..index * 4 + 4]
                .try_into()
                .expect("complete packed header word"),
        )
    };
    assert_eq!(word(0), 0x3157_4e53, "the packed window magic");
    assert_eq!(word(1), 2, "the packed window version");
    assert_eq!(word(2), 40, "the packed window header length");
    assert_eq!(
        word(3) as usize,
        packed.len(),
        "the packed window total length"
    );
    let rows = word(4) as usize;
    let columns = word(5) as usize;
    let cells = word(6) as usize;
    let styles = word(7) as usize;
    let cond_section = word(8) as usize;
    let strings = word(9) as usize;
    assert_eq!(
        rows.checked_mul(columns),
        Some(cells),
        "the cell count is rows times columns"
    );

    let kinds_start = 40;
    let numbers_start = (kinds_start + cells + 7) & !7;
    let string_ids_start = numbers_start + cells * 8;
    let string_index_start = string_ids_start + cells * 4;
    let style_index_start = string_index_start + cells * 4;
    let style_dict_start = style_index_start + cells * 4;
    let cond_start = style_dict_start + styles * 4;
    assert_eq!(
        cond_start + cond_section * 4,
        packed.len(),
        "the conditional section ends the buffer"
    );

    let decode_u32 = |start: usize, count: usize| {
        (0..count)
            .map(|index| {
                u32::from_le_bytes(
                    packed[start + index * 4..start + index * 4 + 4]
                        .try_into()
                        .expect("complete packed u32"),
                )
            })
            .collect::<Vec<_>>()
    };
    let decoded_strings = view.take_strings();
    assert_eq!(
        decoded_strings.len(),
        strings,
        "one decoded string per string id"
    );
    DecodedWindow {
        kinds: packed[kinds_start..kinds_start + cells].to_vec(),
        string_index: decode_u32(string_index_start, cells)
            .into_iter()
            .map(|value| value as i32)
            .collect(),
        style_index: decode_u32(style_index_start, cells),
        style_dict: decode_u32(style_dict_start, styles),
        cond_matches: rule_masks(&decode_u32(cond_start, cond_section), cells),
        strings: decoded_strings,
    }
}

/// One mask per cell with bit `i` for rule `i`, from a packed conditional
/// section: the count of rules that reach the window, those rules, then
/// each cell's mask words over them. Empty when no rule reaches the window.
fn rule_masks(section: &[u32], cells: usize) -> Vec<u64> {
    let Some((&count, rest)) = section.split_first() else {
        return Vec::new();
    };
    let (active, masks) = rest.split_at(count as usize);
    let words = active.len().div_ceil(32);
    assert_eq!(masks.len(), cells * words, "mask words for every cell");
    masks
        .chunks_exact(words)
        .map(|cell| {
            active
                .iter()
                .enumerate()
                .filter(|(local, _)| cell[local / 32] & (1 << (local % 32)) != 0)
                .fold(0, |mask, (_, &rule)| mask | (1u64 << rule))
        })
        .collect()
}

/// Inserts `delta` rows at `at` on `edited`, or removes `-delta`, as `ast`, a
/// formula on `formula_sheet`, follows it.
pub(super) fn shift_rows(
    ast: &mut Ast,
    at: u32,
    delta: i64,
    formula_sheet: SheetHandle,
    edited: SheetHandle,
) -> bool {
    shift(ast, false, (at, delta), formula_sheet, edited)
}

/// Column counterpart of [`shift_rows`].
pub(super) fn shift_cols(
    ast: &mut Ast,
    at: u32,
    delta: i64,
    formula_sheet: SheetHandle,
    edited: SheetHandle,
) -> bool {
    shift(ast, true, (at, delta), formula_sheet, edited)
}

fn shift(
    ast: &mut Ast,
    columns: bool,
    (at, delta): (u32, i64),
    formula_sheet: SheetHandle,
    edited_sheet: SheetHandle,
) -> bool {
    let count = u32::try_from(delta.unsigned_abs()).unwrap();
    let lines = lines_of(columns, at, count).unwrap();
    rewrite_axis(
        ast,
        AxisEdit {
            shift: inserted_or_removed(lines, delta > 0),
            formula_sheet,
            edited_sheet,
        },
    )
}

/// Runs `test` with half the stack of the browser build.
pub(crate) fn on_a_small_stack(test: fn()) {
    const STACK_BYTES: usize = 512 * 1024;

    std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(test)
        .expect("create the test thread")
        .join()
        .expect("the test must finish on a small stack");
}

/// As a person does it, through the document. The sheet has a name.
pub(crate) fn hide_rows(store: &mut CellStore, sheet: u32, first: u32, last: u32) {
    let hidden = RowPatch {
        is_hidden: Some(true),
        ..RowPatch::default()
    };
    let rows = Lines::between(Axis::Row, first, last);
    let sheet_id = store.tabs.id(SheetHandle::from_raw(sheet)).unwrap().clone();
    let patches = SettingsChange::Rows(LineRuns::alike(rows, hidden));
    let changes = DocumentChanges {
        settings: vec![(sheet_id, patches)],
        ..DocumentChanges::default()
    };
    store.change_document(changes, MadeBy::Peer).unwrap();
}

/// Freezes the first rows and columns of the sheet with this id.
pub(crate) fn freeze(store: &mut CellStore, sheet_id: &str, rows: u32, columns: u32) {
    let panes = FrozenPanes {
        rows: FrozenRowCount::new(rows),
        columns: FrozenColumnCount::new(columns),
    };
    let changes = DocumentChanges {
        settings: vec![(
            SheetId::new(sheet_id).unwrap(),
            SettingsChange::Frozen(panes),
        )],
        ..DocumentChanges::default()
    };
    store.change_document(changes, MadeBy::ThisPerson).unwrap();
}

/// Conditional formats, the one that wins first. Each is its areas, and the rest of its JSON.
pub(crate) fn put_formats(store: &mut CellStore, sheet: u32, formats: &[(&str, &str)]) {
    let handle = SheetHandle::from_raw(sheet);
    if store.tabs.id(handle).is_none() {
        store.set_sheet_name(sheet, "s1", "Data");
    }
    let sheet_id = store.tabs.id(handle).unwrap().as_str().to_owned();
    let changes: Vec<_> = (1..)
        .zip(formats)
        .map(|(priority, (listed, rest))| {
            let areas = listed.replace(',', "\",\"");
            format!(
                r#"{{"type":"conditionalFormat","sheetId":"{sheet_id}","put":{{"id":"c{priority:03}","areas":["{areas}"],"priority":{priority},{rest}}}}}"#
            )
        })
        .collect();
    let answer = store.change_objects(&format!("[{}]", changes.join(",")));
    assert!(!answer.contains("refused"), "{answer}");
}
