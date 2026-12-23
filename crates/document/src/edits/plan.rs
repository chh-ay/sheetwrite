use std::borrow::Cow;
use std::num::NonZeroU32;

use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use crate::address::A1Reference;
use crate::cell_block::builder::{BlockError, BlockParts, CellBlockBuilder, CellSource};
use crate::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset};
use crate::change::Change;
use crate::edits::apply::{EditOptions, OnRefusedCell};
use crate::edits::cell_input::{CellInput, CellInputs};
use crate::edits::closed_cells::closed_ranges;
use crate::edits::edit::Edit;
use crate::edits::formula_inputs::{inputs_of_lock, inputs_of_rule};
use crate::edits::open_cells::open_cells;
use crate::edits::problems::{fixed_problem, no_room_problem, RefusedCells};
use crate::edits::target::{cells_of, sheet_of, Refusal, Target};
use crate::edits::validation::{failing_cells, ActiveRule, NewContent};
use crate::edits::value_problems::value_problems;
use crate::edits::whole_rows::check_removal;
use crate::edits::workbook::{area_of_block, EditedSheet, EditedWorkbook, NoRoom};
use crate::ids::SheetId;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;
use crate::validation_rule::{AlertStyle, ValidationRule};

/// As many as the largest sheet that the engine holds in memory.
const CELLS_MAX: u64 = 20_000_000;

/// The tests reach a small limit without filling memory.
const FORMULA_BYTES_MAX: usize = if cfg!(test) { 1024 } else { 256 * 1024 * 1024 };

/// What the edits of a list come to, as far as they are planned.
#[derive(Default)]
pub(super) struct PlannedList {
    /// Those that the workbook hasn't made yet.
    pub(super) changes: Vec<Change>,
    /// The cells of these changes.
    unmade: Vec<SheetArea>,
    pub(super) written_cells: Vec<A1Reference>,
    pub(super) problems: Vec<Problem>,
    pub(super) is_refused: bool,
    edit_index: u32,
    written_cell_count: u64,
    formula_byte_count: usize,
}

impl PlannedList {
    /// The changes so far, to make them before the next edit is planned.
    pub(super) fn take_changes(&mut self) -> Vec<Change> {
        self.unmade.clear();
        std::mem::take(&mut self.changes)
    }

    /// For the whole list, whatever its other edits are.
    pub(super) fn refuse(&mut self, problem: Problem) {
        self.problems.push(problem);
        self.is_refused = true;
    }
}

struct AskedCells {
    sheet: EditedSheet,
    areas: Vec<Area>,
}

/// Plans one edit on the workbook as it is now.
pub(super) struct Planner<'w> {
    pub(super) workbook: &'w dyn EditedWorkbook,
    pub(super) options: &'w EditOptions,
    pub(super) list: &'w mut PlannedList,
}

impl Planner<'_> {
    pub(super) fn plan(&mut self, edit_index: u32, edit: Edit) {
        self.list.edit_index = edit_index;
        if let Err(refusal) = self.add(edit) {
            self.report(*refusal);
            self.list.is_refused = true;
        }
    }

    /// Whether the answer about the edit can depend on changes that aren't made
    /// yet: a lock or a rule for its cells reads what they write.
    pub(super) fn needs_changes_first(&self, edit: &Edit) -> bool {
        if self.list.unmade.is_empty() {
            return false;
        }
        let Some(AskedCells { sheet, areas }) = self.cells_of_edit(edit) else {
            return false;
        };

        let sheet_id = &sheet.sheet_id;
        let ranges = closed_ranges(self.workbook, &self.options.permissions, sheet_id, &areas);
        let of_locks = ranges
            .iter()
            .filter_map(|range| inputs_of_lock(self.workbook, sheet_id, range));
        let rules = match edit {
            Edit::WriteCells { .. } => self.active_rules(sheet_id, &areas),
            Edit::ClearCells { .. } | Edit::StyleCells { .. } | Edit::NotSupported(_) => Vec::new(),
        };
        let of_rules = rules
            .iter()
            .flat_map(|rule| inputs_of_rule(self.workbook, sheet_id, rule));

        of_locks.chain(of_rules).any(|inputs| {
            self.list
                .unmade
                .iter()
                .any(|cells| inputs.can_change_with(cells))
        })
    }

    /// `None` when planning the edit will refuse it.
    fn cells_of_edit(&self, edit: &Edit) -> Option<AskedCells> {
        let (sheet, areas) = match edit {
            Edit::WriteCells {
                target,
                values: CellInputs::Block(block),
            } => (
                sheet_of(self.workbook, target),
                vec![area_for_block(target, block.size()).ok()?],
            ),
            Edit::WriteCells { target, .. } | Edit::ClearCells { target } => {
                (sheet_of(self.workbook, target), target.areas().to_vec())
            }
            Edit::StyleCells { sheet_name, styles } => {
                let target = A1Reference::new(Some(sheet_name), styles.area());
                (sheet_of(self.workbook, &target), vec![styles.area()])
            }
            Edit::NotSupported(_) => return None,
        };

        Some(AskedCells {
            sheet: sheet.ok()?,
            areas,
        })
    }

    fn active_rules(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ValidationRule> {
        if self.options.ignores_validation {
            return Vec::new();
        }

        let mut rules = self.workbook.validation_rules(sheet_id, areas);
        rules.retain(|rule| !rule.alert.is_off && rule.condition.is_some());
        rules
    }

    fn report(&mut self, problem: Problem) {
        let of_edit = problem.in_edit(self.list.edit_index);
        self.list.problems.push(of_edit);
    }

    fn report_all(&mut self, problems: Vec<Problem>) {
        for problem in problems {
            self.report(problem);
        }
    }

    fn add(&mut self, edit: Edit) -> Result<(), Refusal> {
        match edit {
            Edit::WriteCells { target, values } => self.add_write(&target, values),
            Edit::ClearCells { target } => self.add_clear(&target),
            Edit::StyleCells { sheet_name, styles } => self.add_styles(&sheet_name, &styles),
            Edit::NotSupported(action) => Err(Box::new(Problem::new(
                ProblemCode::EditNotSupported,
                format!("The edit {} isn't possible here yet.", action.word()),
            ))),
        }
    }

    fn add_write(&mut self, address: &A1Reference, values: CellInputs) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let change_count = self.list.changes.len();
        let mut is_all_there = true;
        let mut areas = Vec::new();

        match values {
            CellInputs::Nothing => {
                let message = format!("There are no values for {address}.");
                self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
                return Ok(());
            }
            CellInputs::One(value) => {
                for &area in address.areas() {
                    let target = Target {
                        sheet: &sheet,
                        area: without_unused_lines(area, sheet.size),
                    };
                    is_all_there &= self.write_one(&target, &value)?;
                    areas.push(target.sheet_area(target.area));
                }
            }
            CellInputs::Block(block) => {
                let target = Target {
                    sheet: &sheet,
                    area: area_for_block(address, block.size())?,
                };
                is_all_there = self.write_block(&target, block)?;
                areas.push(target.sheet_area(target.area));
            }
        }

        if self.list.changes.len() > change_count {
            self.list.unmade.extend(areas);
        }
        if is_all_there {
            let message = format!("{address} already holds this.");
            self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
        }
        Ok(())
    }

    fn add_clear(&mut self, address: &A1Reference) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let change_count = self.list.changes.len();
        let mut is_all_there = true;
        let mut areas = Vec::new();
        let mut pieces = Vec::new();

        // Past the end of the sheet there is nothing to clear.
        let all = area_of_sheet(sheet.size);
        for area in address.areas() {
            if let Some(inside) = all.and_then(|cells| cells.intersection(*area)) {
                let open = self.open_cells(&sheet, inside, NewContent::Cleared);
                is_all_there &= open == [inside];
                pieces.extend(open);
                areas.push(SheetArea {
                    sheet_id: sheet.sheet_id.clone(),
                    area: inside,
                });
            }
        }

        self.check_fixed_cells(&sheet, &pieces, true)?;
        for piece in pieces {
            let target = Target {
                sheet: &sheet,
                area: piece,
            };
            is_all_there &= self.clear(&target)?;
        }

        if self.list.changes.len() > change_count {
            self.list.unmade.extend(areas);
        }
        if is_all_there {
            let message = format!("{address} already holds this.");
            self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
        }
        Ok(())
    }

    /// The styles of closed cells stay. Nobody asks a validation rule about a style.
    fn add_styles(&mut self, sheet_name: &str, styles: &StyleRuns) -> Result<(), Refusal> {
        let address = A1Reference::new(Some(sheet_name), styles.area());
        let sheet = sheet_of(self.workbook, &address)?;
        let target = Target {
            sheet: &sheet,
            area: styles.area(),
        };
        self.check_size(&target)?;

        let closed = self.closed_areas(&sheet, target.area);
        let open = open_cells(target.area, &closed);
        if open.is_empty() {
            return Ok(());
        }

        // No lock and no rule reads a style, so the cells don't count as unmade.
        self.list.changes.push(Change::Styles {
            sheet: sheet.sheet_id.clone(),
            styles: styles.without(&closed),
        });
        let references = open.into_iter().map(|piece| target.reference(piece));
        self.list.written_cells.extend(references);
        Ok(())
    }

    /// Returns whether the cells are blank already.
    fn clear(&mut self, target: &Target<'_>) -> Result<bool, Refusal> {
        let cleared = target.sheet_area(target.area);
        if let Some(unknown) = self.workbook.cells_not_loaded(&cleared) {
            let reference = target.reference(unknown);
            let message = format!("{reference} isn't loaded yet.");
            return Err(Box::new(
                Problem::new(ProblemCode::NotLoaded, message).at(reference),
            ));
        }

        let is_there = self.workbook.is_blank(&cleared) && self.is_untouched(&cleared);
        if !is_there {
            self.keep(Change::ClearCells(cleared), target.reference(target.area));
        }

        Ok(is_there)
    }

    /// Returns whether the cells hold the value already.
    fn write_one(
        &mut self,
        target: &Target<'_>,
        value: &CellInput<'static>,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let value_at = |_| Some(value.borrowed());
        let pieces = self.open_cells(target.sheet, target.area, NewContent::Values(&value_at));
        let mut is_all_there = pieces == [target.area];

        self.check_fixed_cells(target.sheet, &pieces, false)?;
        for piece in pieces {
            let block = self.filled(target, piece, value)?;
            is_all_there &= self.keep_write(target, piece, block);
        }

        Ok(is_all_there)
    }

    /// The value in every cell. It is stored once, unless a formula says it in
    /// other words in another cell.
    fn filled(
        &mut self,
        target: &Target<'_>,
        piece: Area,
        value: &CellInput<'static>,
    ) -> Result<CellBlock, Refusal> {
        let mut block = new_block(piece)?;
        let shared = value.source(&mut block).map_err(no_memory)?;

        for at in cells_of(piece) {
            let own_text = match value {
                CellInput::Formula(text) => {
                    let moved = self.formula(target, text, target.area.first(), at)?;
                    (moved != *text).then(|| moved.into_owned())
                }
                CellInput::Blank
                | CellInput::Number(_)
                | CellInput::Bool(_)
                | CellInput::Text(_)
                | CellInput::Error(_) => None,
            };

            let source = match own_text {
                None => shared,
                Some(text) => {
                    self.count_formula_bytes(target, text.len())?;
                    let own = CellInput::Formula(Cow::Owned(text));
                    own.source(&mut block).map_err(no_memory)?
                }
            };
            set(&mut block, piece, at, source)?;
        }

        Ok(block.finish())
    }

    /// As [`Self::write_one`].
    fn write_block(&mut self, target: &Target<'_>, block: CellBlock) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let value_at = |at| cell_of(&block, target.area, at).and_then(CellInput::from_block);
        let pieces = self.open_cells(target.sheet, target.area, NewContent::Values(&value_at));
        self.check_fixed_cells(target.sheet, &pieces, false)?;

        for piece in &pieces {
            self.check_formulas(target, *piece, &block)?;
        }
        if pieces == [target.area] {
            return Ok(self.keep_write(target, target.area, block));
        }

        for piece in pieces {
            let part = part_of(&block, target.area, piece)?;
            self.keep_write(target, piece, part);
        }

        Ok(false)
    }

    fn check_size(&mut self, target: &Target<'_>) -> Result<(), Refusal> {
        let sheet = area_of_sheet(target.sheet.size);
        if let Some(all) = sheet.filter(|all| !all.covers(target.area)) {
            let reference = target.reference(target.area);
            let last_cell = A1Reference::new(None, Area::new(all.last(), all.last()));
            let message = format!(
                "{reference} goes past the end of the sheet, whose last cell is {last_cell}."
            );
            return Err(Box::new(
                Problem::new(ProblemCode::OutsideSheet, message).at(reference),
            ));
        }

        let size = size_of(target.area);
        self.list.written_cell_count += u64::from(size.rows.get()) * u64::from(size.columns.get());
        if self.list.written_cell_count > CELLS_MAX {
            let message = format!("The edits write more than {CELLS_MAX} cells.");
            return Err(too_much(message, target));
        }

        Ok(())
    }

    /// A long formula in many cells can be more text than fits in memory.
    fn count_formula_bytes(
        &mut self,
        target: &Target<'_>,
        byte_count: usize,
    ) -> Result<(), Refusal> {
        self.list.formula_byte_count += byte_count;
        if self.list.formula_byte_count > FORMULA_BYTES_MAX {
            let message = format!("The filled formulas are longer than {FORMULA_BYTES_MAX} bytes.");
            return Err(too_much(message, target));
        }

        Ok(())
    }

    fn formula<'t>(
        &self,
        target: &Target<'_>,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, Refusal> {
        let sheet_id = &target.sheet.sheet_id;
        self.workbook
            .formula_at(sheet_id, text, written_at, at)
            .map_err(|message| {
                Box::new(
                    Problem::new(ProblemCode::FormulaSyntax, message)
                        .with_hint("Correct the formula, or write it as {\"text\": …}.")
                        .at(target.reference(Area::new(at, at))),
                )
            })
    }

    /// Those of the block in one piece of the target.
    fn check_formulas(
        &self,
        target: &Target<'_>,
        piece: Area,
        block: &CellBlock,
    ) -> Result<(), Refusal> {
        for at in cells_of(piece) {
            if let Some(BlockCell::Formula(formula)) = cell_of(block, target.area, at) {
                self.formula(target, formula.text(), at, at)?;
            }
        }

        Ok(())
    }

    /// The parts of the area that take the new content. Reports the others, which
    /// refuse the list unless the caller wants to skip them.
    fn open_cells(
        &mut self,
        sheet: &EditedSheet,
        area: Area,
        content: NewContent<'_>,
    ) -> Vec<Area> {
        let formulas = self.workbook.formula_references();
        let target = Target { sheet, area };
        let mut closed = self.closed_areas(sheet, area);

        // Nobody wants to hear about a value that isn't written anyway.
        let open = open_cells(area, &closed);
        let closed_count = closed.len();
        let rules = self.active_rules(&sheet.sheet_id, &[area]);
        for active in rules.iter().filter_map(ActiveRule::new) {
            let places = failing_cells(self.workbook, &sheet.sheet_id, active, &open, content);
            let problems = value_problems(active, &target, &places, content, formulas);
            match active.rule.alert.style {
                AlertStyle::Stop => {
                    closed.extend(places.iter().map(|place| place.area));
                    self.refuse(problems);
                }
                AlertStyle::Warning | AlertStyle::Information => {
                    self.report_all(problems);
                }
            }
        }

        if closed.len() == closed_count {
            open
        } else {
            open_cells(area, &closed)
        }
    }

    /// The cells that protected ranges close, which it reports.
    fn closed_areas(&mut self, sheet: &EditedSheet, area: Area) -> Vec<Area> {
        let target = Target { sheet, area };
        let refused = check_removal(&target, self.workbook, &self.options.permissions);
        let mut closed = Vec::new();
        for RefusedCells { problem, areas } in refused {
            closed.extend(areas);
            self.refuse(vec![problem]);
        }

        closed
    }

    /// For cells that stay as they are. What is left out doesn't stop the rest.
    fn refuse(&mut self, problems: Vec<Problem>) {
        let is_skipping = self.options.on_refused_cell == OnRefusedCell::Skip;
        self.list.is_refused |= !problems.is_empty() && !is_skipping;

        self.report_all(if is_skipping {
            problems.into_iter().map(Problem::as_warning).collect()
        } else {
            problems
        });
    }

    fn check_fixed_cells(
        &self,
        sheet: &EditedSheet,
        areas: &[Area],
        is_clear: bool,
    ) -> Result<(), Refusal> {
        let fixed = self.workbook.fixed_cells(&sheet.sheet_id, areas, is_clear);
        fixed.map_or(Ok(()), |cells| Err(Box::new(fixed_problem(cells, sheet))))
    }

    /// Whether no earlier edit of the list changes something in its cells there.
    fn is_untouched(&self, area: &SheetArea) -> bool {
        !self
            .list
            .unmade
            .iter()
            .any(|earlier| earlier.area.intersects(area.area) && earlier.sheet_id == area.sheet_id)
    }

    /// Leaves out a write that would change nothing, and returns whether it did.
    /// After an earlier step on the same cells it always counts: what they hold
    /// now isn't what they will hold then.
    fn keep_write(&mut self, target: &Target<'_>, piece: Area, block: CellBlock) -> bool {
        let area = target.sheet_area(piece);
        let is_there = self.workbook.holds(&area, &block) && self.is_untouched(&area);

        if !is_there {
            let write = Change::Cells {
                sheet: area.sheet_id,
                first: piece.first(),
                block: Box::new(block),
            };
            self.keep(write, target.reference(piece));
        }

        is_there
    }

    fn keep(&mut self, change: Change, reference: A1Reference) {
        self.list.changes.push(change);
        self.list.written_cells.push(reference);
    }
}

/// Where the block goes: its own size from a target of one cell, or the target
/// if it has that size.
fn area_for_block(address: &A1Reference, size: BlockSize) -> Result<Area, Refusal> {
    let refuse = |message: String, hint: &str| {
        Box::new(
            Problem::new(ProblemCode::InvalidEdit, message)
                .with_hint(hint)
                .at(address.clone()),
        )
    };
    let &[target] = address.areas() else {
        return Err(refuse(
            format!("{address} is more than one area."),
            "Write rows of values to one area at a time.",
        ));
    };

    if target.first() == target.last() {
        return area_of_block(target.first(), size).ok_or_else(|| {
            let message = format!("The values go past the end of the sheet from {address}.");
            Box::new(Problem::new(ProblemCode::OutsideSheet, message).at(address.clone()))
        });
    }

    if size_of(target) == size {
        Ok(target)
    } else {
        Err(refuse(
            format!(
                "{address} doesn't have the size of the values, {} rows by {} columns.",
                size.rows, size.columns
            ),
            "Name only the first cell, or an area of that size.",
        ))
    }
}

/// Excel's way to write to a whole column or row: `B:B` ends where the sheet
/// ends. A column that the sheet doesn't have stays an error.
fn without_unused_lines(area: Area, size: BlockSize) -> Area {
    let used = [Axis::Row, Axis::Column].into_iter().filter_map(|axis| {
        let lines = area.lines(axis);
        let is_whole = lines.count() == axis.length();
        area_of_sheet(size)
            .filter(|_| is_whole)
            .map(|all| all.lines(axis))
    });

    used.fold(area, Area::with_lines)
}

fn size_of(area: Area) -> BlockSize {
    let count = |axis: Axis| {
        let lines = area.lines(axis);
        NonZeroU32::MIN.saturating_add(lines.last() - lines.first())
    };

    BlockSize {
        rows: count(Axis::Row),
        columns: count(Axis::Column),
    }
}

fn area_of_sheet(size: BlockSize) -> Option<Area> {
    let first = CellPos {
        row: Row::new(0)?,
        col: Col::new(0)?,
    };

    area_of_block(first, size)
}

const fn offset_in(area: Area, at: CellPos) -> CellOffset {
    CellOffset {
        row: at.row.index() - area.first().row.index(),
        column: at.col.index() - area.first().col.index(),
    }
}

/// The cell that goes to `at` when the block goes to `area`.
fn cell_of(block: &CellBlock, area: Area, at: CellPos) -> Option<BlockCell<'_>> {
    block.content()?.cell(offset_in(area, at))
}

fn new_block(area: Area) -> Result<CellBlockBuilder, Refusal> {
    CellBlockBuilder::new(size_of(area), BlockParts::Content).map_err(no_memory)
}

fn set(
    block: &mut CellBlockBuilder,
    area: Area,
    at: CellPos,
    source: CellSource,
) -> Result<(), Refusal> {
    block
        .set_content(offset_in(area, at), source)
        .map_err(no_memory)
}

/// The cells of `piece` from a block that goes to `area`.
fn part_of(block: &CellBlock, area: Area, piece: Area) -> Result<CellBlock, Refusal> {
    let mut part = new_block(piece)?;
    for at in cells_of(piece) {
        let input = cell_of(block, area, at).and_then(CellInput::from_block);
        if let Some(cell) = input {
            let source = cell.source(&mut part).map_err(no_memory)?;
            set(&mut part, piece, at, source)?;
        }
    }

    Ok(part.finish())
}

fn no_memory(_: BlockError) -> Refusal {
    Box::new(no_room_problem(NoRoom::Memory))
}

fn too_much(message: String, target: &Target<'_>) -> Refusal {
    Box::new(
        Problem::new(ProblemCode::TooManyCells, message)
            .with_hint("Write fewer cells at once.")
            .at(target.reference(target.area)),
    )
}

#[cfg(test)]
pub(super) mod tests;
