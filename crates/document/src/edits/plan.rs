use std::borrow::Cow;
use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use crate::address::A1Reference;
use crate::cell_block::builder::{BlockError, BlockParts, CellBlockBuilder, CellSource};
use crate::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset};
use crate::edits::apply::{EditOptions, OnRefusedCell};
use crate::edits::cell_input::{CellInput, CellInputs};
use crate::edits::edit::Edit;
use crate::edits::open_cells::open_cells;
use crate::edits::problems::{fixed_problem, no_room_problem, protected_problems};
use crate::edits::result::EditStatus;
use crate::edits::target::Target;
use crate::edits::workbook::{area_of_block, CellStep, EditedSheet, EditedWorkbook, NoRoom};
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;

/// As many as the largest sheet that the engine holds in memory.
const CELLS_MAX: u64 = 20_000_000;

const FORMULA_BYTES_MAX: usize = 256 * 1024 * 1024;

/// Why the whole list is refused.
type Refusal = Box<Problem>;

pub(super) struct EditPlan {
    pub(super) status: EditStatus,
    /// Empty when the list is refused.
    pub(super) steps: Vec<CellStep>,
    pub(super) written_cells: Vec<A1Reference>,
    pub(super) problems: Vec<Problem>,
}

pub(super) fn plan_edits(
    edits: Vec<Edit>,
    workbook: &dyn EditedWorkbook,
    options: &EditOptions,
) -> EditPlan {
    let mut planner = Planner {
        workbook,
        options,
        edit_index: 0,
        written_cell_count: 0,
        formula_byte_count: 0,
        is_refused: false,
        plan: EditPlan {
            status: EditStatus::Unchanged,
            steps: Vec::new(),
            written_cells: Vec::new(),
            problems: Vec::new(),
        },
    };

    for (index, edit) in edits.into_iter().enumerate() {
        planner.edit_index = u32_from_usize(index);
        if let Err(refusal) = planner.add(edit) {
            planner.report(*refusal);
            planner.is_refused = true;
        }
    }

    planner.finish()
}

struct Planner<'w> {
    workbook: &'w dyn EditedWorkbook,
    options: &'w EditOptions,
    edit_index: u32,
    written_cell_count: u64,
    formula_byte_count: usize,
    is_refused: bool,
    plan: EditPlan,
}

impl Planner<'_> {
    fn report(&mut self, problem: Problem) {
        self.plan.problems.push(problem.in_edit(self.edit_index));
    }

    fn add(&mut self, edit: Edit) -> Result<(), Refusal> {
        match edit {
            Edit::WriteCells { target, values } => self.add_write(&target, values),
            Edit::ClearCells { target } => self.add_clear(&target),
            Edit::NotSupported(action) => Err(Box::new(Problem::new(
                ProblemCode::EditNotSupported,
                format!("The edit {} isn't possible here yet.", action.word()),
            ))),
        }
    }

    fn sheet_of(&self, target: &A1Reference) -> Result<EditedSheet, Refusal> {
        let name = target.sheet_name().ok_or_else(|| {
            Problem::new(ProblemCode::InvalidAddress, "The address names no sheet.")
                .with_hint("Write the sheet's name before the cells, as in Data!A1.")
                .at(target.clone())
        })?;

        self.workbook.sheet(name).ok_or_else(|| {
            let message = format!("There is no sheet called {name}.");
            Box::new(Problem::new(ProblemCode::SheetNotFound, message).at(target.clone()))
        })
    }

    fn add_write(&mut self, address: &A1Reference, values: CellInputs) -> Result<(), Refusal> {
        let sheet = self.sheet_of(address)?;
        let step_count = self.plan.steps.len();
        let mut is_all_there = true;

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
                }
            }
            CellInputs::Block(block) => {
                let target = Target {
                    sheet: &sheet,
                    area: area_for_block(address, block.size())?,
                };
                is_all_there = self.write_block(&target, block)?;
            }
        }

        self.report_no_change(address, step_count, is_all_there);
        Ok(())
    }

    fn add_clear(&mut self, address: &A1Reference) -> Result<(), Refusal> {
        let sheet = self.sheet_of(address)?;
        let step_count = self.plan.steps.len();
        let mut is_all_there = true;
        let mut pieces = Vec::new();

        // Past the end of the sheet there is nothing to clear.
        let all = area_of_sheet(sheet.size);
        for area in address.areas() {
            if let Some(inside) = all.and_then(|cells| cells.intersection(*area)) {
                let open = self.open_cells(&sheet, inside);
                is_all_there &= open == [inside];
                pieces.extend(open);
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

        self.report_no_change(address, step_count, is_all_there);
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
            self.keep(CellStep::Clear(cleared), target.reference(target.area));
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
        let pieces = self.open_cells(target.sheet, target.area);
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
        let pieces = self.open_cells(target.sheet, target.area);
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
        self.written_cell_count += u64::from(size.rows.get()) * u64::from(size.columns.get());
        if self.written_cell_count > CELLS_MAX {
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
        self.formula_byte_count += byte_count;
        if self.formula_byte_count > FORMULA_BYTES_MAX {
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

    /// The parts of the area that the caller may change. Reports the others,
    /// which refuse the list unless the caller wants to skip them.
    fn open_cells(&mut self, sheet: &EditedSheet, area: Area) -> Vec<Area> {
        let is_skipping = self.options.on_refused_cell == OnRefusedCell::Skip;
        let target = Target { sheet, area };
        let mut closed = Vec::new();
        let mut problems = Vec::new();

        for range in self.workbook.protected_ranges(&sheet.sheet_id) {
            if self.options.allows(range) {
                continue;
            }

            let own = range.areas.as_slice().iter();
            let places: Vec<Area> = own.filter_map(|cells| cells.intersection(area)).collect();
            problems.extend(protected_problems(range, &target, &places, is_skipping));
            closed.extend(places);
        }

        self.is_refused |= !closed.is_empty() && !is_skipping;
        for problem in problems {
            self.report(problem);
        }

        open_cells(area, &closed)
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

    /// Slow after many steps, so it is asked last.
    fn is_untouched(&self, area: &SheetArea) -> bool {
        !self.plan.steps.iter().any(|step| {
            let earlier = step.area();
            earlier.area.intersects(area.area) && earlier.sheet_id == area.sheet_id
        })
    }

    /// Leaves out a write that would change nothing, and returns whether it did.
    /// After an earlier step on the same cells it always counts: what they hold
    /// now isn't what they will hold then.
    fn keep_write(&mut self, target: &Target<'_>, piece: Area, block: CellBlock) -> bool {
        let area = target.sheet_area(piece);
        let is_there = self.workbook.holds(&area, &block) && self.is_untouched(&area);

        if !is_there {
            let step = CellStep::Write {
                area,
                block: Box::new(block),
            };
            self.keep(step, target.reference(piece));
        }

        is_there
    }

    fn keep(&mut self, step: CellStep, reference: A1Reference) {
        self.plan.steps.push(step);
        self.plan.written_cells.push(reference);
    }

    fn report_no_change(&mut self, address: &A1Reference, step_count: usize, is_all_there: bool) {
        if is_all_there && self.plan.steps.len() == step_count {
            let message = format!("{address} already holds this.");
            self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
        }
    }

    fn finish(mut self) -> EditPlan {
        if !self.is_refused {
            if let Err(no_room) = self.workbook.check_room(&self.plan.steps) {
                self.plan.problems.push(no_room_problem(no_room));
                self.is_refused = true;
            }
        }

        if self.is_refused {
            self.plan.steps.clear();
            self.plan.written_cells.clear();
        }

        self.plan.status = match (self.is_refused, self.plan.steps.is_empty()) {
            (true, _) => EditStatus::Refused,
            (false, true) => EditStatus::Unchanged,
            (false, false) => EditStatus::Changed,
        };

        self.plan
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

fn cells_of(area: Area) -> impl Iterator<Item = CellPos> {
    let columns = area.first().col.index()..=area.last().col.index();
    let rows = area.first().row.index()..=area.last().row.index();

    columns.filter_map(Col::new).flat_map(move |column| {
        rows.clone()
            .filter_map(Row::new)
            .map(move |row| CellPos { row, col: column })
    })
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
mod tests;
