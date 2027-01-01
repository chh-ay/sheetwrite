use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, CellError, CellPos, Col, Row};
use sheetwrite_document::{A1Reference, BlockCell, Problem, ProblemCode};
use sheetwrite_engine::{local_names, CellStore};

use crate::arguments::CalculationArguments;
use crate::cell_content::CellContent;
use crate::cell_formats::CellFormats;
use crate::formula_tokens::FormulaTokens;
use crate::moment::{stop_clock_at, MissingZone, Moment};
use crate::sheet_size::{sizes_of_sheets, SheetRoom, SheetSize};
use crate::uncalculable::check_formulas;
use crate::workbook_file::{id_of_sheet, last_filled_by, FileSheet, SheetCell, WorkbookFile};

const CLOCK_FUNCTIONS: [&str; 5] = ["NOW", "TODAY", "RAND", "RANDBETWEEN", "RANDARRAY"];

/// How far the clock is moved to find results that follow it: days back to files of the nineties,
/// and forward. Each step also draws new random numbers.
const CLOCK_STEPS_IN_DAYS: [f64; 8] = [0.37, 1.5, -1.0, 40.0, -400.0, -3_000.0, -10_000.0, 4_000.0];

/// Style 0 is the default; styles don't change a result.
const NO_STYLE: u32 = 0;

/// Every formula of a workbook with the result of the file and ours.
#[derive(Debug)]
pub(crate) struct Calculation<'a> {
    pub(crate) moment: Moment,
    /// Only when a formula asks for the date.
    pub(crate) missing_zone: Option<MissingZone>,
    pub(crate) seed: u64,
    /// By sheet, then by row and column.
    pub(crate) formulas: Vec<CalculatedFormula<'a>>,
    /// The cells of each circle of formulas.
    pub(crate) circles: Vec<Vec<A1Reference>>,
    pub(crate) spills: Vec<Spill>,
}

/// The cells that a formula fills with its result.
#[derive(Debug, PartialEq)]
pub(crate) struct Spill {
    pub(crate) sheet_index: usize,
    pub(crate) area: Area,
    /// Of every cell but the first.
    pub(crate) results: Vec<(CellPos, CellContent)>,
}

#[derive(Debug)]
pub(crate) struct CalculatedFormula<'a> {
    pub(crate) sheet: &'a FileSheet,
    pub(crate) sheet_index: u32,
    pub(crate) at: CellPos,
    pub(crate) text: &'a str,
    /// `None` when the file has no result.
    pub(crate) saved: Option<CellContent>,
    pub(crate) calculated: CellContent,
    /// The cells that the formula fills by the file, and now. The results are those of the first.
    pub(crate) saved_area: Area,
    pub(crate) area: Area,
    pub(crate) kind: ResultKind,
    /// Where our result before the edits was another one than the file's.
    doubtful_before: Option<Difference>,
}

/// How the file's result and ours compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultKind {
    Same,
    /// Programs differ in the last digits, so this is no mistake. A saved workbook still gets ours,
    /// because a small change of a large number looks the same.
    OtherLastDigits,
    Different,
    /// It follows the clock or random numbers, so another result is no mistake.
    ChangesByItself,
    /// Excel shows the last result of such a formula, which depends on what was done before.
    Circular,
    NeverSaved,
    /// The edits don't change it, so the file keeps its own result, also where ours differs.
    NotReached,
}

impl CalculatedFormula<'_> {
    const fn place(&self) -> (u32, CellPos) {
        (self.sheet_index, self.at)
    }

    /// Those that it fills by the file, and now.
    fn cells(&self) -> impl Iterator<Item = (u32, CellPos)> {
        let sheet_index = self.sheet_index;
        let areas = [self.saved_area, self.area];
        let cells = areas.into_iter().flat_map(cells_of_area);
        cells.map(move |at| (sheet_index, at))
    }

    pub(crate) fn location(&self) -> A1Reference {
        A1Reference::new(Some(&self.sheet.name), Area::new(self.at, self.at))
    }
}

impl<'a> Calculation<'a> {
    /// Recalculates every formula, or says why the results could be wrong.
    pub(crate) fn of(
        workbook: &'a WorkbookFile,
        asked: &CalculationArguments,
    ) -> Result<Self, Vec<Problem>> {
        let start = Start::of(asked);
        let mut calculation = Self::empty(&start);
        if workbook.formula_count() == 0 {
            return Ok(calculation);
        }

        let follows_zone = check_formulas(workbook)?;
        let store = store_before_edits(workbook, &start)?;
        calculation.take_results(workbook, store)?;
        calculation.missing_zone = start.missing_zone.filter(|_| follows_zone);
        Ok(calculation)
    }

    /// The same after `edited` has given the workbook its changed cells.
    pub(crate) fn after_edits(
        workbook: &'a WorkbookFile,
        start: Start,
        edited: CellStore,
    ) -> Result<Self, Vec<Problem>> {
        let mut calculation = Self::empty(&start);
        if workbook.formula_count() == 0 {
            return Ok(calculation);
        }

        let follows_zone = check_formulas(workbook)?;
        calculation.take_results(workbook, edited)?;
        if workbook.has_edits() {
            let earlier = store_before_edits(workbook, &start)?;
            check_room(&earlier)?;
            calculation.leave_unreached(workbook, earlier);
        } else {
            calculation.leave_all();
        }
        calculation.missing_zone = start.missing_zone.filter(|_| follows_zone);

        Ok(calculation)
    }

    const fn empty(start: &Start) -> Self {
        Self {
            moment: start.moment,
            missing_zone: None,
            seed: start.seed,
            formulas: Vec::new(),
            circles: Vec::new(),
            spills: Vec::new(),
        }
    }

    /// Takes the store itself, which holds every cell, so that it is gone before the workbook
    /// without the edits gets one.
    fn take_results(
        &mut self,
        workbook: &'a WorkbookFile,
        mut store: CellStore,
    ) -> Result<(), Vec<Problem>> {
        check_room(&store)?;
        self.spills = spills_of(workbook, &store);
        let circles = circles_of(&store.circular_references());
        self.formulas = compare_results(workbook, &store, &circles, &self.spills);
        self.circles = name_circles(workbook, &circles);

        let resized = resized_arrays(workbook, &store, &self.spills);
        if !resized.is_empty() {
            return Err(resized);
        }

        find_changing_results(&mut store, &mut self.formulas, self.moment);
        Ok(())
    }

    /// Without a changed cell, every formula keeps the file's result.
    fn leave_all(&mut self) {
        let formulas = self.formulas.iter_mut();
        for formula in formulas.filter(|formula| formula.kind != ResultKind::Circular) {
            formula.kind = ResultKind::NotReached;
        }
    }

    /// Marks the formulas that keep the file's result: those that depend neither on the edits nor
    /// on the clock or random numbers, and those whose result was right in the file and is still
    /// the same. Excel calculates the others with every edit, and a new formula may read them.
    fn leave_unreached(&mut self, workbook: &WorkbookFile, mut earlier: CellStore) {
        let spills_before = spills_of(workbook, &earlier);
        let before = spills_by_place(&spills_before);
        let now = spills_by_place(&self.spills);
        let sheets = workbook.sheets.iter();
        let filled_in_file: Vec<_> = sheets.map(FileSheet::filled_by_cell).collect();
        let results = self.formulas.iter().map(|formula| {
            let place = (usize_from_u32(formula.sheet_index), formula.at);
            let spill = before.get(&place).copied();
            let result = read_result(&earlier, formula.sheet_index, formula.at);
            let fills_other = spill != now.get(&place).copied();
            let is_changed = result != formula.calculated || fills_other;
            EarlierResult {
                from_file: difference_from_file(formula, result, spill, &filled_in_file[place.0]),
                is_changed,
                fills_other,
            }
        });
        let earlier_results: Vec<_> = results.collect();
        let reach = Reach::of(workbook, &self.formulas, &earlier_results, &mut earlier);

        for (formula, mut was) in self.formulas.iter_mut().zip(earlier_results) {
            let is_left_out =
                formula.kind == ResultKind::Circular || formula.sheet.is_changed(formula.at);
            if formula.saved.is_none() || is_left_out {
                continue;
            }

            let place = formula.place();
            let is_stale = was.is_stale();
            let is_doubtful = reach.doubtful.contains(&place);
            let is_reached = reach.edits.contains(&place);
            let follows_clock = reach.clock.contains(&place);
            // The clock explains the other differences, also where only `INDIRECT` leads to it.
            let has_moved = formula.kind == ResultKind::ChangesByItself;
            if !(follows_clock || has_moved) || is_doubtful {
                formula.doubtful_before = was.from_file.take();
            }

            // Our result would come from one that differs from the file's, which stays.
            let is_held = follows_clock && is_doubtful && !is_reached;
            let is_renewed = is_stale && (is_reached || follows_clock);
            if is_held || !(was.is_changed || is_renewed) {
                formula.kind = ResultKind::NotReached;
            }
            let is_small_change = formula.kind == ResultKind::OtherLastDigits;
            let is_in_other_cells =
                formula.kind == ResultKind::Same && (was.fills_other || is_renewed);
            let changes_by_itself = formula.kind == ResultKind::ChangesByItself;
            if is_small_change || is_in_other_cells || changes_by_itself {
                formula.kind = ResultKind::Different;
            }
        }
    }

    /// What to know about results that the edits changed, or should have.
    pub(crate) fn warnings_after_edits(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let doubtful = self
            .formulas
            .iter()
            .filter_map(|formula| Some((formula, formula.doubtful_before.as_ref()?)));
        let (unreached, reached): (Vec<_>, Vec<_>) =
            doubtful.partition(|(formula, _)| formula.kind == ResultKind::NotReached);

        if let Some((formula, before)) = reached.first() {
            let message = format!(
                "Before the edits this program already got {} where the file has {}, so the new \
                 result may be wrong too.",
                before.ours.in_words(),
                before.in_file.in_words()
            );
            problems.push(
                Problem::new(ProblemCode::SavedResultDiffers, message)
                    .at(formula.sheet.location_of(before.at))
                    .in_places(u32_from_usize(reached.len())),
            );
        }

        let mut written = self.formulas.iter();
        let has_new_formula = written.any(|formula| formula.sheet.is_changed(formula.at));
        if let Some((formula, before)) = unreached.first() {
            let risk = if has_new_formula {
                " A new formula that reads it may have a wrong result."
            } else {
                ""
            };
            let message = format!(
                "This program gets {} where the file has {}. The cell doesn't depend on the edits, \
                 so it stays as it was.{risk}",
                before.ours.in_words(),
                before.in_file.in_words()
            );
            problems.push(
                Problem::new(ProblemCode::SavedResultDiffers, message)
                    .with_hint("Run `sheetwrite recalc` to save this program's results.")
                    .at(formula.sheet.location_of(before.at))
                    .in_places(u32_from_usize(unreached.len())),
            );
        }

        let mut circular = self.formulas.iter().filter(|formula| {
            formula.kind == ResultKind::Circular && !formula.sheet.is_changed(formula.at)
        });
        if let Some(first) = circular.next() {
            let message = "The formula is part of a circular reference and keeps its old result.";
            let count = u32_from_usize(circular.count() + 1);
            problems.push(
                Problem::new(ProblemCode::CircularReference, message)
                    .at(first.location())
                    .in_places(count),
            );
        }

        problems
    }
}

/// What a formula gave before the edits.
struct EarlierResult {
    from_file: Option<Difference>,
    /// Its result or the cells that it fills are others now.
    is_changed: bool,
    /// It fills other cells now, or the same with other values.
    fills_other: bool,
}

impl EarlierResult {
    const fn is_stale(&self) -> bool {
        !self.is_changed && self.from_file.is_some()
    }
}

/// A cell in which this program shows something else than the file.
#[derive(Debug)]
struct Difference {
    at: CellPos,
    ours: CellContent,
    in_file: CellContent,
}

/// The first difference between a formula's results and those that the file saved, in its own cell
/// or in one that it fills. `None` also when the file saved no result, and when an edit wrote to
/// one of the cells: the file's results stood in for ours then.
fn difference_from_file(
    formula: &CalculatedFormula<'_>,
    result: CellContent,
    spill: Option<&Spill>,
    filled_in_file: &FxHashMap<CellPos, BlockCell<'_>>,
) -> Option<Difference> {
    let saved = formula.saved.as_ref()?;
    if formula.sheet.has_changes_in(formula.saved_area) {
        return None;
    }
    if !saved.is_nearly(&result) {
        return Some(Difference {
            at: formula.at,
            ours: result,
            in_file: saved.clone(),
        });
    }

    let ours = spill.into_iter().flat_map(|own| &own.results);
    let own_cell = Area::new(formula.at, formula.at);
    let area = spill.map_or(own_cell, |filled| filled.area);
    // The file may fill more cells than this program does.
    let others = cells_of_area(formula.saved_area).filter(|at| !area.contains(*at));
    let shown = ours
        .map(|(at, value)| (*at, value))
        .chain(others.map(|at| (at, &CellContent::Blank)));
    for (at, value) in shown {
        let cell = filled_in_file.get(&at);
        let in_file = cell
            .and_then(|filled| CellContent::value_of(*filled))
            .unwrap_or(CellContent::Blank);
        if !in_file.is_nearly(value) {
            let ours = value.clone();
            return Some(Difference { at, ours, in_file });
        }
    }

    None
}

/// The sheet and the cell of formulas.
type Places = FxHashSet<(u32, CellPos)>;

/// What the results of formulas depend on, directly or through others.
#[derive(Default)]
struct Reach {
    /// `INDIRECT` and `OFFSET` choose what they read while they run, so a formula with one of them
    /// may read any cell and counts always, as in Excel.
    edits: Places,
    /// The clock and random numbers.
    clock: Places,
    /// A cell that keeps the file's result although ours differs.
    doubtful: Places,
}

impl Reach {
    fn of(
        workbook: &WorkbookFile,
        formulas: &[CalculatedFormula<'_>],
        earlier_results: &[EarlierResult],
        earlier: &mut CellStore,
    ) -> Self {
        let differs = |was: &EarlierResult| was.from_file.is_some();
        if !earlier_results.iter().any(differs) {
            return Self::default();
        }

        let that_call = |functions: &'static [&str]| {
            let calling = formulas.iter();
            calling.filter(move |formula| calls_one_of(formula.text, functions))
        };
        let clock = with_readers(earlier, that_call(&CLOCK_FUNCTIONS), []);

        let sheets = (0..).zip(&workbook.sheets);
        let edited = sheets.flat_map(|(sheet_index, sheet)| {
            let cells = sheet.changed_cells().chain(sheet.cells_left_by_formulas());
            cells.map(move |(at, _)| (sheet_index, at))
        });
        let mut edits = with_readers(earlier, that_call(&["INDIRECT", "OFFSET"]), edited);
        let with_results = || formulas.iter().zip(earlier_results);
        let filling_others = with_results()
            .filter(|(formula, was)| was.is_changed && !clock.contains(&formula.place()));
        let filled = filling_others.flat_map(|(formula, _)| formula.cells());
        edits.extend(earlier.all_dependents(&filled.collect::<Vec<_>>()));

        let kept = with_results().filter(|(formula, was)| {
            let place = formula.place();
            let is_renewed = edits.contains(&place) || clock.contains(&place);
            differs(was) && (formula.kind == ResultKind::Circular || !is_renewed)
        });
        let doubtful = with_readers(earlier, kept.map(|(formula, _)| formula), []);
        Self {
            edits,
            clock,
            doubtful,
        }
    }
}

/// The formulas, and all that read a cell of theirs or one of `cells`.
fn with_readers<'a>(
    store: &mut CellStore,
    formulas: impl Iterator<Item = &'a CalculatedFormula<'a>>,
    cells: impl IntoIterator<Item = (u32, CellPos)>,
) -> Places {
    let mut places = Places::default();
    let mut read: Vec<_> = cells.into_iter().collect();
    for formula in formulas {
        places.insert(formula.place());
        read.extend(formula.cells());
    }
    places.extend(store.all_dependents(&read));
    places
}

fn calls_one_of(formula: &str, functions: &[&str]) -> bool {
    let local = local_names(formula);
    let tokens = FormulaTokens::of(formula);
    let mut called = tokens.calls(&local);
    called.any(|name| {
        let mut known = functions.iter();
        known.any(|function| function.eq_ignore_ascii_case(name))
    })
}

pub(crate) fn cells_of_area(area: Area) -> impl Iterator<Item = CellPos> {
    let columns = area.first().col.index()..=area.last().col.index();
    let rows = area.first().row.index()..=area.last().row.index();
    rows.flat_map(move |row| {
        columns
            .clone()
            .filter_map(move |column| cell_at(row, column))
    })
}

/// The time and the random numbers that a calculation starts with.
#[derive(Debug)]
pub(crate) struct Start {
    moment: Moment,
    missing_zone: Option<MissingZone>,
    seed: u64,
}

impl Start {
    pub(crate) fn of(asked: &CalculationArguments) -> Self {
        let (moment, missing_zone) = asked
            .now
            .map_or_else(Moment::of_this_machine, |given| (given, None));
        Self {
            moment,
            missing_zone,
            seed: asked.seed,
        }
    }
}

/// The cells as the file has them, calculated.
pub(crate) fn store_before_edits(
    workbook: &WorkbookFile,
    start: &Start,
) -> Result<CellStore, Vec<Problem>> {
    let mut store = empty_store(workbook, &sizes_of_sheets(workbook), start)?;
    fill_store(&mut store, workbook, |_, sheet| {
        let cells = sheet.cells_before_edits();
        cells.map(|(at, cell)| (at, cell, NO_STYLE))
    })?;
    Ok(store)
}

/// The same with what the cells look like, on which locks and typed text depend. No edit has
/// changed a cell yet. Formats that count for neither can be missing. `rooms` has one entry for
/// each sheet.
pub(crate) fn store_with_formats(
    workbook: &WorkbookFile,
    rooms: &[SheetRoom],
    start: &Start,
) -> Result<CellStore, Vec<Problem>> {
    let sizes: Vec<SheetSize> = rooms.iter().map(|room| room.size).collect();
    let mut store = empty_store(workbook, &sizes, start)?;
    if let Some(plain) = workbook.formats.first() {
        store.set_plain(plain.clone());
    }
    let formats = workbook.formats.iter().cloned();
    let styles: Vec<u32> = formats.map(|format| store.add_style(format)).collect();
    let style_of = |format| styles.get(usize_from_u32(format));

    fill_store(&mut store, workbook, |index, sheet| {
        let SheetRoom { size, typed } = &rooms[index];
        let cells = sheet.formatted_cells();
        let held = cells.filter(move |(at, _, _)| size.holds(*at));
        // First those of the rows, because the file's own cells go over them.
        let in_rows = sheet.row_formats_in(typed).flat_map(|(area, _)| {
            let rows = area.rows();
            rows.flat_map(move |row| {
                let columns = area.columns();
                columns.map(move |column| CellPos { row, col: column })
            })
        });
        let formats = CellFormats::in_areas(workbook, sheet, typed);
        let blanks = in_rows.map(move |at| (at, BlockCell::Blank, formats.format_of(at)));
        blanks.chain(held).map(|(at, cell, format)| {
            let style = style_of(format);
            (at, cell, style.copied().unwrap_or(NO_STYLE))
        })
    })?;
    Ok(store)
}

/// What can't be read says more than the size of a sheet.
fn not_filled(workbook: &WorkbookFile, reason: String) -> Vec<Problem> {
    let unread = check_formulas(workbook).err();
    unread.unwrap_or_else(|| not_calculated(reason))
}

fn check_room(store: &CellStore) -> Result<(), Vec<Problem>> {
    match store.sheets_without_room_for_spills().first() {
        Some(sheet) => Err(not_calculated(format!(
            "An array on the sheet {sheet} fills more cells than this program has room for."
        ))),
        None => Ok(()),
    }
}

fn not_calculated(reason: String) -> Vec<Problem> {
    vec![Problem::new(ProblemCode::NotCalculated, reason)]
}

/// Without a cell. All sheets come first, because a formula may read a later one.
fn empty_store(
    workbook: &WorkbookFile,
    sizes: &[SheetSize],
    start: &Start,
) -> Result<CellStore, Vec<Problem>> {
    let clock =
        stop_clock_at(start.moment).map_err(|conflict| not_calculated(conflict.to_string()))?;
    let mut store = CellStore::for_host(clock, start.seed);

    for (index, (sheet, size)) in workbook.sheets.iter().zip(sizes).enumerate() {
        let (row_count, column_count) = size.as_counts();
        let number = store.new_sheet(column_count, row_count).map_err(|reason| {
            not_filled(
                workbook,
                format!("The sheet {} is too large. {reason}.", sheet.name),
            )
        })?;
        if !store.set_sheet_name(number, &id_of_sheet(index), &sheet.name) {
            let reason = format!("Two sheets have the name {}.", sheet.name);
            return Err(not_filled(workbook, reason));
        }
    }

    Ok(store)
}

/// `cells_of` gives the cells of a sheet and takes its place, each with the number of its style.
fn fill_store<'a, C: Iterator<Item = (CellPos, BlockCell<'a>, u32)>>(
    store: &mut CellStore,
    workbook: &'a WorkbookFile,
    cells_of: impl Fn(usize, &'a FileSheet) -> C,
) -> Result<(), Vec<Problem>> {
    store.begin_page_load();
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        let handle = u32_from_usize(index);
        for (at, cell, style) in cells_of(index, sheet) {
            if !set_cell(store, handle, at, cell, style) {
                let place = sheet.location_of(at);
                let reason = format!("There is no room for the formula in {place}.");
                return Err(not_filled(workbook, reason));
            }
        }
    }
    store.commit_sources();

    Ok(())
}

/// Whether the store took the cell. It refuses a formula when it has no room for one more.
fn set_cell(
    store: &mut CellStore,
    sheet_index: u32,
    at: CellPos,
    cell: BlockCell<'_>,
    style: u32,
) -> bool {
    let (row, column) = (
        usize_from_u32(at.row.index()),
        usize_from_u32(at.col.index()),
    );

    match cell {
        BlockCell::Blank | BlockCell::NotLoaded => {
            if style != NO_STYLE {
                store.clear_cell(sheet_index, row, column, style);
            }
        }
        BlockCell::Number(number) => {
            store.set_number(sheet_index, row, column, number, style);
        }
        BlockCell::Bool(is_true) => {
            store.set_bool(sheet_index, row, column, is_true, style);
        }
        BlockCell::Text(text) => {
            store.set_string(sheet_index, row, column, text, style);
        }
        BlockCell::Error(error) => {
            let slot = u32_from_usize(error.slot());
            store.set_error(sheet_index, row, column, slot, style);
        }
        BlockCell::Formula(formula) => {
            let result = store.set_formula(sheet_index, row, column, formula.text(), style);
            return !result.is_nan();
        }
    }
    true
}

fn read_result(store: &CellStore, sheet_index: u32, at: CellPos) -> CellContent {
    let (row, column) = (
        usize_from_u32(at.row.index()),
        usize_from_u32(at.col.index()),
    );
    let shown = store.shown_value(sheet_index, row, column);
    CellContent::value_of(shown).unwrap_or(CellContent::Blank)
}

/// A cell as the engine numbers it: sheet, row and column.
type EngineCell = [u32; 3];

/// The engine gives each circle as its cell count and then its cells.
fn circles_of(circles: &[u32]) -> Vec<Vec<EngineCell>> {
    let mut found = Vec::new();
    let mut rest = circles;
    while let Some((&count, after)) = rest.split_first() {
        let (cells, next) = after.split_at((usize_from_u32(count) * 3).min(after.len()));
        found.push(cells.as_chunks().0.to_vec());
        rest = next;
    }

    found
}

fn compare_results<'a>(
    workbook: &'a WorkbookFile,
    store: &CellStore,
    circles: &[Vec<EngineCell>],
    spills: &[Spill],
) -> Vec<CalculatedFormula<'a>> {
    let filled_now = spills_by_place(spills);
    let circular: FxHashSet<EngineCell> = circles.iter().flatten().copied().collect();
    let mut formulas = Vec::with_capacity(workbook.formula_count());

    for (index, sheet) in workbook.sheets.iter().enumerate() {
        let sheet_index = u32_from_usize(index);
        for (at, cell) in sheet.cells() {
            let BlockCell::Formula(formula) = cell else {
                continue;
            };

            let saved = CellContent::value_of(cell);
            let calculated = read_result(store, sheet_index, at);
            let is_circular = circular.contains(&[sheet_index, at.row.index(), at.col.index()]);
            let saved_area = Area::new(at, last_filled_by(at, cell));
            let filled = filled_now.get(&(index, at));
            let area = filled.map_or_else(|| Area::new(at, at), |spill| spill.area);
            let kind = match &saved {
                _ if is_circular => ResultKind::Circular,
                None => ResultKind::NeverSaved,
                Some(_) if area != saved_area => ResultKind::Different,
                Some(result) if result.is_saved_form_of(&calculated) => ResultKind::Same,
                Some(result) if result.is_nearly(&calculated) => ResultKind::OtherLastDigits,
                Some(_) => ResultKind::Different,
            };

            formulas.push(CalculatedFormula {
                sheet,
                sheet_index,
                at,
                text: formula.text(),
                saved,
                calculated,
                saved_area,
                area,
                kind,
                doubtful_before: None,
            });
        }
    }

    formulas.sort_unstable_by_key(|formula| (formula.sheet_index, formula.at));
    formulas
}

fn spills_of(workbook: &WorkbookFile, store: &CellStore) -> Vec<Spill> {
    let mut spills = Vec::new();
    for sheet_index in 0..workbook.sheets.len() {
        let handle = u32_from_usize(sheet_index);
        // Each is its first row and column, then its last.
        for &[first_row, first_column, last_row, last_column] in
            store.spill_ranges(handle).as_chunks().0
        {
            let (Some(first), Some(last)) = (
                cell_at(first_row, first_column),
                cell_at(last_row, last_column),
            ) else {
                continue;
            };

            let area = Area::new(first, last);
            let filled = cells_of_area(area).filter(|at| *at != first);
            spills.push(Spill {
                sheet_index,
                area,
                results: filled
                    .map(|at| (at, read_result(store, handle, at)))
                    .collect(),
            });
        }
    }

    spills
}

fn cell_at(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

/// By the cell of the formula.
fn spills_by_place(spills: &[Spill]) -> FxHashMap<SheetCell, &Spill> {
    spills
        .iter()
        .map(|spill| ((spill.sheet_index, spill.area.first()), spill))
        .collect()
}

/// The array formulas entered with Ctrl+Shift+Enter that fill another area here than in Excel,
/// where the area never changes. One problem for a sheet.
fn resized_arrays(workbook: &WorkbookFile, store: &CellStore, spills: &[Spill]) -> Vec<Problem> {
    let filled_now = spills_by_place(spills);

    let mut problems = Vec::new();
    for (sheet_index, sheet) in workbook.sheets.iter().enumerate() {
        let is_resized = |area: &Area| {
            let first = area.first();
            let handle = u32_from_usize(sheet_index);
            let is_blocked =
                read_result(store, handle, first) == CellContent::Error(CellError::Spill);
            let filled = filled_now.get(&(sheet_index, first));
            let own_area = filled.map_or_else(|| Area::new(first, first), |spill| spill.area);
            is_blocked || own_area != *area
        };
        let old_arrays = sheet
            .filled_areas
            .iter()
            .filter(|filled| filled.is_old_array);
        let resized: Vec<Area> = old_arrays
            .map(|filled| filled.area)
            .filter(is_resized)
            .collect();

        if let Some(first) = resized.first() {
            let message = "This array formula has a result of another size than its area, which \
                           this program can't calculate yet.";
            let problem = Problem::new(ProblemCode::NotCalculated, message);
            let location = A1Reference::new(Some(&sheet.name), *first);
            problems.push(
                problem
                    .at(location)
                    .in_places(u32_from_usize(resized.len())),
            );
        }
    }

    problems
}

fn find_changing_results(
    store: &mut CellStore,
    formulas: &mut [CalculatedFormula<'_>],
    moment: Moment,
) {
    if store.always_calculated_cells().is_empty() {
        return;
    }

    let mut different: Vec<_> = formulas
        .iter_mut()
        .filter(|formula| formula.kind == ResultKind::Different)
        .collect();
    for days in CLOCK_STEPS_IN_DAYS {
        if different.is_empty() {
            return;
        }

        store.recompute_volatile(moment.serial() + days);
        different.retain_mut(|formula| {
            let now = read_result(store, formula.sheet_index, formula.at);
            let is_steady = now == formula.calculated;
            if !is_steady {
                formula.kind = ResultKind::ChangesByItself;
            }

            is_steady
        });
    }
}

fn name_circles(workbook: &WorkbookFile, circles: &[Vec<EngineCell>]) -> Vec<Vec<A1Reference>> {
    let name = |&[sheet_index, row, column]: &EngineCell| {
        let sheet = workbook.sheets.get(usize_from_u32(sheet_index))?;
        let at = CellPos {
            row: Row::new(row)?,
            col: Col::new(column)?,
        };
        Some(A1Reference::new(Some(&sheet.name), Area::new(at, at)))
    };

    circles
        .iter()
        .map(|cells| cells.iter().filter_map(name).collect())
        .collect()
}
