//! Cells that are pasted as a copy, with their content and their formats in one edit.

use std::num::NonZeroU32;

use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use super::{
    allowed, cell_of, check_inside, invalid, new_block, no_memory, not_possible, offset_in, set,
    size_of, without_unused_lines, Planner,
};
use crate::address::A1Reference;
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::edits::allowed_change::RestylableCells;
use crate::edits::cell_input::CellInput;
use crate::edits::closed_cells::refused_on_sheet;
use crate::edits::edit::{CopiedPart, CopiedParts, EditAction, FillKind, FillRule};
use crate::edits::problems::not_loaded_problem;
use crate::edits::target::{cells_of, sheet_of, Refusal, Target};
use crate::edits::workbook::{area_of_block, CopiedCells};
use crate::problem::{Problem, ProblemCode};
use crate::sheet_protection::SheetAction;
use crate::style_runs::StyleRuns;

/// The copied areas as one block, without the gaps between them.
struct Copied {
    pieces: Vec<CopiedPiece>,
    /// Along which one piece follows the other.
    axis: Axis,
    size: BlockSize,
}

struct CopiedPiece {
    area: Area,
    cells: CopiedCells,
    /// Those of `cells`, one for each cell.
    styles: Vec<Option<u32>>,
}

/// What the target gets.
struct Pasted<'c> {
    copied: &'c Copied,
    /// Where one copy begins. The others lie around it.
    first: CellPos,
    /// For a fill, the cells of the target that go on with a series.
    series: Vec<Option<CellInput<'static>>>,
}

/// Which parts of the source go along.
#[derive(Clone, Copy)]
struct TakenParts {
    content: Option<TakenContent>,
    has_styles: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TakenContent {
    AsTyped,
    Values,
}

impl TakenParts {
    fn new(parts: Option<&CopiedParts>, address: &A1Reference) -> Result<Self, Refusal> {
        let Some(named) = parts else {
            return Ok(Self {
                content: Some(TakenContent::AsTyped),
                has_styles: true,
            });
        };

        let content = match (
            named.has(CopiedPart::Content),
            named.has(CopiedPart::Values),
        ) {
            (true, true) => {
                let message = "The edit takes either the content or the values.".to_owned();
                return Err(invalid(message, "Leave out one of both parts.", address));
            }
            (true, false) => Some(TakenContent::AsTyped),
            (false, true) => Some(TakenContent::Values),
            (false, false) => None,
        };
        Ok(Self {
            content,
            has_styles: named.has(CopiedPart::Styles),
        })
    }
}

impl CopiedPiece {
    fn style(&self, at: CellPos) -> Option<u32> {
        self.styles.get(place_in(self.area, at)?).copied()?
    }
}

impl Pasted<'_> {
    /// The copied cell for one of the target, over which the block repeats.
    fn cell_for(&self, at: CellPos) -> Option<(&CopiedPiece, CellPos)> {
        let within = |place: u32, first: u32, count: NonZeroU32| {
            let distance = i64::from(place) - i64::from(first);
            u32::try_from(distance.rem_euclid(i64::from(count.get()))).ok()
        };
        let Copied { pieces, axis, size } = self.copied;
        let mut offset = CellOffset {
            row: within(at.row.index(), self.first.row.index(), size.rows)?,
            column: within(at.col.index(), self.first.col.index(), size.columns)?,
        };

        for piece in pieces {
            let count = piece.area.lines(*axis).count();
            let along = match axis {
                Axis::Row => &mut offset.row,
                Axis::Column => &mut offset.column,
            };
            if *along >= count {
                *along -= count;
                continue;
            }

            let first = piece.area.first();
            let cell = CellPos {
                row: Row::new(first.row.index() + offset.row)?,
                col: Col::new(first.col.index() + offset.column)?,
            };
            return Some((piece, cell));
        }

        None
    }
}

impl Pasted<'_> {
    fn series_at(&self, target: Area, at: CellPos) -> Option<&CellInput<'static>> {
        self.series.get(place_in(target, at)?)?.as_ref()
    }
}

/// Down one column after the other.
fn place_in(area: Area, at: CellPos) -> Option<usize> {
    let CellOffset { row, column } = offset_in(area, at);
    usize::try_from(column * area.lines(Axis::Row).count() + row).ok()
}

impl Planner<'_> {
    /// As in Excel, no validation rule is asked about what is pasted.
    pub(super) fn copy_cells(
        &mut self,
        source: &A1Reference,
        address: &A1Reference,
        parts: Option<&CopiedParts>,
    ) -> Result<(), Refusal> {
        let taken = TakenParts::new(parts, address)?;
        let sheet = sheet_of(self.workbook, address)?;
        let copied = self.copied(source, taken)?;
        let target = Target {
            sheet: &sheet,
            area: pasted_area(address, copied.size, sheet.cells)?,
        };
        let pasted = Pasted {
            copied: &copied,
            first: target.area.first(),
            series: Vec::new(),
        };
        let is_all_there = self.paste_parts(&target, &pasted, taken)?;

        self.report_unchanged(&target.reference(target.area), is_all_there);
        Ok(())
    }

    /// Copies as a paste does, and goes on with series.
    pub(super) fn fill_cells(
        &mut self,
        source: &A1Reference,
        address: &A1Reference,
        rule: &FillRule,
        parts: Option<&CopiedParts>,
    ) -> Result<(), Refusal> {
        let taken = TakenParts::new(parts, address)?;
        let sheet = sheet_of(self.workbook, address)?;
        let &[from] = source.areas() else {
            let message = format!("{source} is more than one area.");
            return Err(invalid(message, "Fill from one area at a time.", source));
        };
        let same_sheet = sheet_of(self.workbook, source)?.sheet_id == sheet.sheet_id;
        let lies_beside = |to: &Area| {
            let has_same = |axis| to.lines(axis) == from.lines(axis);
            !to.intersects(from) && (has_same(Axis::Row) || has_same(Axis::Column))
        };
        if !same_sheet || !address.areas().iter().all(lies_beside) {
            let message = format!("{address} doesn't lie beside {source}.");
            let hint = "Name the cells next to the source, with the same rows or columns.";
            return Err(invalid(message, hint, address));
        }

        let copied = self.copied(source, taken)?;
        let mut is_all_there = true;
        for &area in address.areas() {
            let target = Target {
                sheet: &sheet,
                area: without_unused_lines(area, sheet.cells),
            };
            let series = match copied.pieces.as_slice() {
                [piece] if rule.kind != FillKind::Copy && taken.content.is_some() => self
                    .workbook
                    .series_after(piece.area, &piece.cells, target.area, rule),
                _ => Vec::new(),
            };
            let pasted = Pasted {
                copied: &copied,
                first: from.first(),
                series,
            };
            is_all_there &= self.paste_parts(&target, &pasted, taken)?;
        }

        self.report_unchanged(address, is_all_there);
        Ok(())
    }

    /// Returns whether the target holds and shows all of it already.
    fn paste_parts(
        &mut self,
        target: &Target<'_>,
        pasted: &Pasted<'_>,
        taken: TakenParts,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let may_format = taken.has_styles && self.may_format(target);
        if taken.content.is_some() {
            self.paste(target, pasted, may_format)
        } else {
            Ok(may_format && self.paste_only_styles(target, pasted)?)
        }
    }

    /// As in Excel, a protected sheet can leave out the formats and still take the content.
    fn may_format(&mut self, target: &Target<'_>) -> bool {
        let refused = refused_on_sheet(target.sheet, SheetAction::FormatCells, self.workbook);
        let may_format = refused.is_none();
        if let Some(problem) = refused {
            self.report(problem.at(target.reference(target.area)).as_warning());
        }

        may_format
    }

    fn copied(&self, source: &A1Reference, taken: TakenParts) -> Result<Copied, Refusal> {
        let sheet = sheet_of(self.workbook, source)?;
        let (areas, axis) = joined(source)?;
        let mut pieces = Vec::with_capacity(areas.len());
        for area in areas {
            let from = Target {
                sheet: &sheet,
                area: without_unused_lines(area, sheet.cells),
            };
            check_inside(&from)?;
            let cells = from.sheet_area(from.area);
            self.check_loaded(&from, &cells)?;

            let is_values = taken.content == Some(TakenContent::Values);
            let copied = self.workbook.copied_cells(&cells, is_values);
            let copied = copied.ok_or_else(|| not_possible(EditAction::CopyCells))?;
            pieces.push(CopiedPiece {
                area: from.area,
                styles: copied.styles.styles().collect(),
                cells: copied,
            });
        }

        let mut lines = pieces.iter().map(|piece| size_of(piece.area));
        let first = lines.next().unwrap_or(ONE_CELL);
        let size = lines.fold(first, |all, own| match axis {
            Axis::Row => BlockSize {
                rows: all.rows.saturating_add(own.rows.get()),
                ..all
            },
            Axis::Column => BlockSize {
                columns: all.columns.saturating_add(own.columns.get()),
                ..all
            },
        });
        Ok(Copied { pieces, axis, size })
    }

    /// As [`Self::paste_parts`].
    fn paste(
        &mut self,
        target: &Target<'_>,
        pasted: &Pasted<'_>,
        with_styles: bool,
    ) -> Result<bool, Refusal> {
        let open = self.ask_locks(target).open();
        let mut is_all_there = super::is_whole(&open, target.area);
        for writable in self.writable(target, open)? {
            let area = writable.open().area();
            let block = self.pasted_content(target, area, pasted)?;
            let is_there = self.keep_write(target, writable, block)?;
            is_all_there &= is_there;
            if !with_styles {
                continue;
            }

            let piece = Target { area, ..*target };
            for cells in self.restylable(&piece) {
                let is_shown = self.paste_styles(target, &cells, pasted)?;
                is_all_there &= is_shown;
                if is_there && !is_shown {
                    self.list.written_cells.push(target.reference(area));
                }
            }
        }

        Ok(is_all_there)
    }

    fn paste_only_styles(
        &mut self,
        target: &Target<'_>,
        pasted: &Pasted<'_>,
    ) -> Result<bool, Refusal> {
        let mut is_all_there = true;
        for cells in self.restylable(target) {
            let area = cells.cells().area;
            is_all_there &= area == target.area;
            if !self.paste_styles(target, &cells, pasted)? {
                is_all_there = false;
                self.list.written_cells.push(target.reference(area));
            }
        }

        Ok(is_all_there)
    }

    fn restylable(&mut self, target: &Target<'_>) -> Vec<RestylableCells> {
        let given = &self.options.permissions;
        let (cells, problems) = RestylableCells::ask(target, self.workbook, given, false);
        self.refuse(problems);
        cells
    }

    /// Formulas are written for the cells they come from, and follow them.
    fn pasted_content(
        &mut self,
        target: &Target<'_>,
        area: Area,
        pasted: &Pasted<'_>,
    ) -> Result<CellBlock, Refusal> {
        let mut block = new_block(area)?;
        for at in cells_of(area) {
            if let Some(next) = pasted.series_at(target.area, at) {
                let cell = next.source(&mut block).map_err(no_memory)?;
                set(&mut block, area, at, cell)?;
                continue;
            }

            let found = pasted.cell_for(at).and_then(|(piece, from)| {
                let cell = cell_of(&piece.cells.content, piece.area, from)?;
                Some((CellInput::from_block(cell)?, from))
            });
            // Its formula has no result yet.
            let (mut input, from) =
                found.ok_or_else(|| Box::new(not_loaded_problem(target.reference(area))))?;

            if let CellInput::Formula(text) = &input {
                let moved = self.formula(target, text, from, at)?.into_owned();
                self.count_formula_bytes(target, moved.len())?;
                input = CellInput::Formula(moved.into());
            }
            let cell = input.source(&mut block).map_err(no_memory)?;
            set(&mut block, area, at, cell)?;
        }

        Ok(block.finish())
    }

    /// Returns whether the cells show these styles already.
    fn paste_styles(
        &mut self,
        target: &Target<'_>,
        cells: &RestylableCells,
        pasted: &Pasted<'_>,
    ) -> Result<bool, Refusal> {
        self.check_loaded(target, cells.cells())?;
        let area = cells.cells().area;
        let styles = cells_of(area).map(|at| {
            let (piece, from) = pasted.cell_for(at)?;
            piece.style(from)
        });

        let sheet_id = &target.sheet.sheet_id;
        let keeps_locks = self.workbook.sheet_protection(sheet_id).is_some();
        let after = StyleRuns::new(area, styles)
            .and_then(|pasted| {
                self.workbook
                    .styles_after_paste(sheet_id, &pasted, keeps_locks)
            })
            .ok_or_else(|| not_possible(EditAction::CopyCells))?;
        if after.changes_nothing() {
            return Ok(true);
        }

        let restyled = allowed(cells.restyle(after), &target.reference(area))?;
        self.list.changes.push(restyled);
        Ok(false)
    }
}

const ONE_CELL: BlockSize = BlockSize {
    rows: NonZeroU32::MIN,
    columns: NonZeroU32::MIN,
};

/// Each direction alone: one line there takes as many as the copy has, and more have to
/// be a multiple of them. When one direction doesn't fit, the copy is pasted once.
fn pasted_area(address: &A1Reference, size: BlockSize, sheet: Area) -> Result<Area, Refusal> {
    let &[asked] = address.areas() else {
        let message = format!("{address} is more than one area.");
        return Err(invalid(message, "Paste to one area at a time.", address));
    };

    let given = size_of(asked);
    let repeats = |lines: u32, copied: u32| lines == 1 || lines.is_multiple_of(copied);
    let fits = repeats(given.rows.get(), size.rows.get())
        && repeats(given.columns.get(), size.columns.get());
    let pasted = if fits {
        BlockSize {
            rows: given.rows.max(size.rows),
            columns: given.columns.max(size.columns),
        }
    } else {
        size
    };

    let area = area_of_block(asked.first(), pasted).ok_or_else(|| {
        let message = format!("The copy goes past the end of the sheet from {address}.");
        Box::new(Problem::new(ProblemCode::OutsideSheet, message).at(address.clone()))
    })?;
    Ok(without_unused_lines(area, sheet))
}

/// The areas from the first to the last, and along which they follow each other. Excel
/// copies several only when they have the same columns or the same rows.
fn joined(source: &A1Reference) -> Result<(Vec<Area>, Axis), Refusal> {
    let mut areas = source.areas().to_vec();
    for (axis, across) in [(Axis::Row, Axis::Column), (Axis::Column, Axis::Row)] {
        let same_lines = |pair: &[Area]| match pair {
            [one, next] => one.lines(across) == next.lines(across),
            _ => true,
        };
        if !areas.windows(2).all(same_lines) {
            continue;
        }

        areas.sort_by_key(|area| area.lines(axis).first());
        let overlap = |pair: &[Area]| match pair {
            [one, next] => one.intersects(*next),
            _ => false,
        };
        if !areas.windows(2).any(overlap) {
            return Ok((areas, axis));
        }
    }

    let message = format!("The areas of {source} can't be copied together.");
    let hint = "Copy areas that have the same rows or the same columns and don't overlap.";
    Err(invalid(message, hint, source))
}
