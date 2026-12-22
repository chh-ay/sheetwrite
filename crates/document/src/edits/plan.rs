use std::borrow::Cow;
use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use crate::address::A1Reference;
use crate::cell_block::builder::{BlockError, BlockParts, CellBlockBuilder};
use crate::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset};
use crate::change::SheetArea;
use crate::edits::apply::{EditOptions, OnRefusedCell};
use crate::edits::cell_input::{CellInput, CellInputs};
use crate::edits::edit::Edit;
use crate::edits::problems::{fixed_problem, no_room_problem, protected_problems};
use crate::edits::result::EditStatus;
use crate::edits::target::Target;
use crate::edits::workbook::{area_of_block, CellStep, EditedSheet, EditedWorkbook, NoRoom};
use crate::problem::{Problem, ProblemCode};
use crate::protected_range::ProtectedRange;

/// As many as the largest sheet that the engine holds in memory.
const CELLS_MAX: u64 = 20_000_000;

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
            CellInputs::One(value) => {
                for &area in address.areas() {
                    let target = Target {
                        sheet: &sheet,
                        area,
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

        for area in address.areas() {
            // Past the end of the sheet there is nothing to clear.
            let inside = area_of_sheet(sheet.size).and_then(|all| all.intersection(*area));
            if let Some(area) = inside {
                let target = Target {
                    sheet: &sheet,
                    area,
                };
                is_all_there &= self.clear(&target)?;
            }
        }

        self.report_no_change(address, step_count, is_all_there);
        Ok(())
    }

    /// Returns whether the cells are blank already.
    fn clear(&mut self, target: &Target<'_>) -> Result<bool, Refusal> {
        let pieces = self.allowed_pieces(target, true)?;
        let mut is_all_there = pieces == [target.area];

        for piece in pieces {
            let cleared = target.sheet_area(piece);
            if let Some(unknown) = self.workbook.cells_not_loaded(&cleared) {
                let reference = target.reference(unknown);
                let message = format!("{reference} isn't loaded yet.");
                return Err(Box::new(
                    Problem::new(ProblemCode::NotLoaded, message).at(reference),
                ));
            }

            if !(self.workbook.is_blank(&cleared) && self.is_untouched(&cleared)) {
                is_all_there = false;
                self.keep(CellStep::Clear(cleared), target.reference(piece));
            }
        }

        Ok(is_all_there)
    }

    /// Returns whether the cells hold the value already.
    fn write_one(
        &mut self,
        target: &Target<'_>,
        value: &CellInput<'static>,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let pieces = self.allowed_pieces(target, false)?;
        let mut is_all_there = pieces == [target.area];

        for piece in pieces {
            let first = target.area.first();
            let block = block_of(piece, |at| match value {
                CellInput::Formula(text) => self
                    .formula(target, text, first, at)
                    .map(CellInput::Formula),
                CellInput::Blank
                | CellInput::Number(_)
                | CellInput::Bool(_)
                | CellInput::Text(_)
                | CellInput::Error(_) => Ok(value.clone()),
            })?;
            is_all_there &= self.keep_write(target, piece, block);
        }

        Ok(is_all_there)
    }

    /// As [`Self::write_one`].
    fn write_block(&mut self, target: &Target<'_>, block: CellBlock) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let pieces = self.allowed_pieces(target, false)?;
        let mut is_all_there = pieces == [target.area];

        if is_all_there {
            self.check_formulas(target, &block)?;
            return Ok(self.keep_write(target, target.area, block));
        }

        for piece in pieces {
            let part = block_of(piece, |at| {
                let input = cell_of(&block, target.area, at).and_then(CellInput::from_block);
                match input {
                    Some(CellInput::Formula(text)) => self
                        .formula(target, &text, at, at)
                        .map(|formula| CellInput::Formula(Cow::Owned(formula.into_owned()))),
                    other => Ok(other.unwrap_or(CellInput::Blank)),
                }
            })?;
            is_all_there &= self.keep_write(target, piece, part);
        }

        Ok(is_all_there)
    }

    fn check_size(&mut self, target: &Target<'_>) -> Result<(), Refusal> {
        let is_inside =
            area_of_sheet(target.sheet.size).is_some_and(|sheet| sheet.covers(target.area));
        if !is_inside {
            let reference = target.reference(target.area);
            let message = format!("{reference} goes past the end of the sheet.");
            return Err(Box::new(
                Problem::new(ProblemCode::OutsideSheet, message).at(reference),
            ));
        }

        let size = size_of(target.area);
        self.written_cell_count += u64::from(size.rows.get()) * u64::from(size.columns.get());
        if self.written_cell_count > CELLS_MAX {
            let message = format!("The edits write more than {CELLS_MAX} cells.");
            return Err(Box::new(
                Problem::new(ProblemCode::TooManyCells, message)
                    .with_hint("Write fewer cells at once.")
                    .at(target.reference(target.area)),
            ));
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

    fn check_formulas(&self, target: &Target<'_>, block: &CellBlock) -> Result<(), Refusal> {
        for at in cells_of(target.area) {
            if let Some(BlockCell::Formula(formula)) = cell_of(block, target.area, at) {
                self.formula(target, formula.text(), at, at)?;
            }
        }

        Ok(())
    }

    /// The protected ranges that keep the caller out.
    fn closed_ranges(&self, sheet: &EditedSheet) -> Vec<&ProtectedRange> {
        let mut ranges = self.workbook.protected_ranges(&sheet.sheet_id);
        ranges.retain(|range| !self.options.allows(range));
        ranges
    }

    /// The parts of the target that may change. Reports the cells of protected
    /// ranges, which refuse the list unless the caller wants to skip them.
    fn allowed_pieces(
        &mut self,
        target: &Target<'_>,
        is_clear: bool,
    ) -> Result<Vec<Area>, Refusal> {
        let mut pieces = vec![target.area];
        let mut problems = Vec::new();

        for range in self.closed_ranges(target.sheet) {
            let places: Vec<Area> = refused_places(range, target.area).collect();
            problems.extend(protected_problems(range, target, &places));

            for place in places {
                pieces = pieces
                    .into_iter()
                    .flat_map(|piece| piece.without(place))
                    .collect();
            }
        }

        if !problems.is_empty() && self.options.on_refused_cell == OnRefusedCell::RejectBatch {
            self.is_refused = true;
        }
        for problem in problems {
            self.report(problem);
        }

        for &piece in &pieces {
            let area = target.sheet_area(piece);
            if let Some(cells) = self.workbook.fixed_cells(&area, is_clear) {
                return Err(Box::new(fixed_problem(cells, target)));
            }
        }

        Ok(pieces)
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

fn refused_places(range: &ProtectedRange, area: Area) -> impl Iterator<Item = Area> + '_ {
    let areas = range.areas.as_slice().iter();
    areas.filter_map(move |own| own.intersection(area))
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

fn block_of<'t>(
    area: Area,
    input_at: impl Fn(CellPos) -> Result<CellInput<'t>, Refusal>,
) -> Result<CellBlock, Refusal> {
    let too_large = |_: BlockError| Box::new(no_room_problem(NoRoom::Memory));
    let mut block = CellBlockBuilder::new(size_of(area), BlockParts::Content).map_err(too_large)?;

    for at in cells_of(area) {
        let input = input_at(at)?;
        if input != CellInput::Blank {
            let source = input.source(&mut block).map_err(too_large)?;
            block
                .set_content(offset_in(area, at), source)
                .map_err(too_large)?;
        }
    }

    Ok(block.finish())
}

#[cfg(test)]
mod tests;
