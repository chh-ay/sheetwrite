//! Cells that are pasted as a copy, with their content and their formats in one edit.

use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use super::{
    allowed, cell_of, check_inside, formula_problem, invalid, new_block, no_memory, not_possible,
    set, without_unused_lines, Planner,
};
use crate::address::A1Reference;
use crate::block_area::{area_of_block, cells_of, offset_in, size_of};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder};
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::change::ScatteredCells;
use crate::edits::allowed_change::{RestylableCells, WritableCells};
use crate::edits::cell_input::CellInput;
use crate::edits::closed_cells::refused_on_sheet;
use crate::edits::copied_objects::InCopy;
use crate::edits::copied_parts::{
    CopiedContent, CopiedParts, CopiedStyles, CopyOperation, CopyOptions,
};
use crate::edits::edit::{EditAction, FillKind, FillRule};
use crate::edits::problems::not_loaded_problem;
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::workbook::{CopiedCells, Follows};
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::Choice;
use crate::sheet_protection::SheetAction;
use crate::style::StyleId;
use crate::style_runs::StyleRuns;

/// The copied areas as one block, without the gaps between them.
struct Copied {
    pieces: Vec<CopiedPiece>,
    /// Along which one piece follows the other.
    axis: Axis,
    /// Of the areas as they were named, also where the sheet stores less of a whole line.
    size: BlockSize,
}

struct CopiedPiece {
    named: Area,
    /// The stored cells of it. The others are blank.
    area: Area,
    cells: CopiedCells,
    /// Those of `cells`, one for each cell.
    styles: Vec<Option<u32>>,
    /// Its cells are never skipped, although a copy without their formula leaves them blank.
    spills: Vec<Area>,
}

/// What the target gets.
struct Pasted<'c> {
    action: EditAction,
    copied: &'c Copied,
    /// Where one copy begins. The others lie around it.
    first: CellPos,
    /// For a fill, the cells of the target that go on with a series.
    series: Vec<Option<CellInput<'static>>>,
    operation: Option<CopyOperation>,
    skips_blanks: bool,
    /// Turned, each row of the target comes from a column of the source.
    follows: Follows,
}

/// A cell of the target that gets new content.
pub(super) struct PastedCell<'p> {
    pub(super) at: CellPos,
    pub(super) input: CellInput<'p>,
}

/// The styles that cells get.
#[derive(Clone, Copy)]
pub(super) struct NewStyles<'s> {
    action: EditAction,
    /// `None` leaves the cell as it is.
    pub(super) style_at: &'s dyn Fn(CellPos) -> Option<u32>,
    pub(super) parts: CopiedStyles,
}

impl CopiedPiece {
    /// `None` for a formula without a result.
    fn input(&self, at: CellPos) -> Option<CellInput<'_>> {
        if self.area.contains(at) {
            CellInput::from_block(cell_of(&self.cells.content, self.area, at)?)
        } else {
            Some(CellInput::Blank)
        }
    }

    fn style(&self, at: CellPos) -> Option<u32> {
        if self.area.contains(at) {
            return self.styles.get(place_in(self.area, at)?).copied()?;
        }

        // A column that isn't stored has no style.
        let column = at.col.index() - self.area.first().col.index();
        let of_column = self.cells.column_styles.get(usize::try_from(column).ok()?);
        Some(of_column.copied().unwrap_or(StyleId::PLAIN.number()))
    }
}

impl Copied {
    /// The stored cells of the target's sheet, and as many more lines as the copy has where
    /// it copies whole ones.
    fn with_room(&self, stored: Area) -> Area {
        let mut last = stored.last();
        for piece in &self.pieces {
            let own = piece.area.last();
            if is_whole_along(piece.named, Axis::Row) {
                last.row = last.row.max(own.row);
            }
            if is_whole_along(piece.named, Axis::Column) {
                last.col = last.col.max(own.col);
            }
        }

        Area::new(stored.first(), last)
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
        let down = (at.row.index(), self.first.row.index());
        let across = (at.col.index(), self.first.col.index());
        let (rows, columns) = match self.follows {
            Follows::Along => (down, across),
            Follows::Turned => (across, down),
        };
        let mut offset = CellOffset {
            row: within(rows.0, rows.1, size.rows)?,
            column: within(columns.0, columns.1, size.columns)?,
        };

        for piece in pieces {
            let count = piece.named.lines(*axis).count();
            let along = match axis {
                Axis::Row => &mut offset.row,
                Axis::Column => &mut offset.column,
            };
            if *along >= count {
                *along -= count;
                continue;
            }

            let first = piece.named.first();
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

    /// Whether some cells of the target can keep their content.
    const fn can_leave_cells(&self) -> bool {
        self.skips_blanks || self.operation.is_some()
    }

    fn is_skipped(&self, at: CellPos) -> bool {
        self.skips_blanks
            && self.cell_for(at).is_some_and(|(piece, from)| {
                let is_in_spill = piece.spills.iter().any(|spill| spill.contains(from));
                !is_in_spill && piece.input(from) == Some(CellInput::Blank)
            })
    }
}

const fn is_whole_along(area: Area, axis: Axis) -> bool {
    area.lines(axis).count() == axis.length()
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
        options: CopyOptions,
    ) -> Result<(), Refusal> {
        let CopyOptions {
            parts,
            operation,
            skips_blanks,
            is_transposed,
        } = options;
        let taken = parts.unwrap_or(CopiedParts::ALL);
        if operation.is_some() && taken.content.is_none() {
            let message = "An operation needs the content of the cells.".to_owned();
            let hint = "Add content or values to parts, or leave out operation.";
            return Err(invalid(message, hint, address));
        }

        let sheet = sheet_of(self.workbook, address)?;
        let copied = self.copied(EditAction::CopyCells, source, taken)?;
        let pasted_to = pasted_area(address, turned(copied.size, is_transposed))?;
        let target = Target {
            sheet: &sheet,
            area: without_unused_lines(pasted_to, copied.with_room(sheet.cells)),
        };
        // As in Excel, also when both are the same square.
        let is_on_source = is_transposed
            && sheet_of(self.workbook, source)?.sheet_id == sheet.sheet_id
            && source.areas().iter().any(|own| own.intersects(target.area));
        if is_on_source {
            let message = format!("{address} would overlap {source}, which is transposed.");
            return Err(invalid(message, "Paste it beside the source.", address));
        }
        if taken.content == Some(CopiedContent::Values) {
            self.check_merges(source, &target, is_transposed)?;
        }
        let pasted = Pasted {
            action: EditAction::CopyCells,
            copied: &copied,
            first: target.area.first(),
            series: Vec::new(),
            operation,
            skips_blanks,
            follows: if is_transposed {
                Follows::Turned
            } else {
                Follows::Along
            },
        };
        let is_all_there = self.paste_parts(&target, &pasted, taken)?;

        self.report_unchanged(&target.reference(target.area), is_all_there);
        if parts.is_none() {
            self.report_left_out(source, ObjectType::ALL)?;
        }
        Ok(())
    }

    /// Excel puts values into merged cells only when their source is merged in the same size.
    fn check_merges(
        &self,
        source: &A1Reference,
        target: &Target<'_>,
        is_transposed: bool,
    ) -> Result<(), Refusal> {
        let met = self.workbook.merges(&target.sheet_area(target.area));
        let Some(first) = met.first() else {
            return Ok(());
        };

        let from = sheet_of(self.workbook, source)?;
        let mut copied = Vec::new();
        for &area in source.areas() {
            let own = Target { sheet: &from, area };
            copied.extend(self.workbook.merges(&own.sheet_area(area)));
        }

        let size = size_of(*first);
        let has_one_size = met.iter().all(|&merge| size_of(merge) == size)
            && copied
                .iter()
                .all(|&merge| turned(size_of(merge), is_transposed) == size);
        if has_one_size && !copied.is_empty() {
            return Ok(());
        }

        let place = target.reference(*first);
        let message = format!("{place} is merged, and the copied cells aren't in the same size.");
        Err(Box::new(
            Problem::new(ProblemCode::SplitsMerge, message).at(place),
        ))
    }

    /// Names the kinds of objects on the source that a copy doesn't take along yet.
    fn report_left_out(
        &mut self,
        source: &A1Reference,
        object_types: &[ObjectType],
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, source)?;
        for &object_type in object_types {
            let InCopy::StaysBehind(name) = InCopy::of(object_type) else {
                continue;
            };
            let is_there = source.areas().iter().any(|&area| {
                let target = Target {
                    sheet: &sheet,
                    area,
                };
                self.workbook
                    .has_object(&target.sheet_area(area), object_type)
            });
            if is_there {
                let message = format!("The {name} of {source} aren't copied.");
                let hint = "Set them in the target with an edit of their own.";
                let problem = Problem::new(ProblemCode::EditNotSupported, message)
                    .with_hint(hint)
                    .at(source.clone());
                self.report(problem.as_warning());
            }
        }

        Ok(())
    }

    /// Copies as a paste does, and goes on with series.
    pub(super) fn fill_cells(
        &mut self,
        source: &A1Reference,
        address: &A1Reference,
        rule: &FillRule,
        parts: Option<CopiedParts>,
    ) -> Result<(), Refusal> {
        let taken = parts.unwrap_or(CopiedParts::ALL);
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

        let action = EditAction::FillCells;
        let copied = self.copied(action, source, taken)?;
        let mut is_all_there = true;
        for &area in address.areas() {
            let target = Target {
                sheet: &sheet,
                area: without_unused_lines(area, sheet.cells),
            };
            let series = match copied.pieces.as_slice() {
                [piece] if rule.kind != FillKind::Copy && taken.content.is_some() => {
                    let cells = &piece.cells;
                    let found = self
                        .workbook
                        .series_after(piece.area, cells, target.area, rule);
                    found.ok_or_else(|| not_possible(action))?
                }
                _ => Vec::new(),
            };
            let pasted = Pasted {
                action,
                copied: &copied,
                first: from.first(),
                series,
                operation: None,
                skips_blanks: false,
                follows: Follows::Along,
            };
            is_all_there &= self.paste_parts(&target, &pasted, taken)?;
        }

        self.report_unchanged(address, is_all_there);
        if parts.is_none() {
            // As Excel does, a fill leaves the notes where they are.
            let all = ObjectType::ALL.iter().copied();
            let others: Vec<_> = all.filter(|own| *own != ObjectType::Note).collect();
            self.report_left_out(source, &others)?;
        }
        Ok(())
    }

    /// Returns whether the target holds and shows all of it already.
    fn paste_parts(
        &mut self,
        target: &Target<'_>,
        pasted: &Pasted<'_>,
        taken: CopiedParts,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let style_at = |at| {
            let (piece, from) = pasted.cell_for(at)?;
            let style = piece.style(from);
            style.filter(|_| !pasted.is_skipped(at))
        };
        let styles = self.new_styles(target, pasted.action, taken.styles, &style_at);
        if taken.content.is_some() {
            return self.paste(target, pasted, styles);
        }
        if pasted.action != EditAction::FillCells {
            return self.give_styles(target, styles);
        }

        // Excel pastes formats onto locked cells, and refuses to fill them over some.
        let open = self.ask_locks(target).open();
        let mut is_all_there = super::is_whole(&open, target.area);
        for cells in &open {
            let area = cells.area();
            is_all_there &= self.give_styles(&Target { area, ..*target }, styles)?;
        }
        Ok(is_all_there)
    }

    /// `None` where the sheet doesn't allow them.
    pub(super) fn new_styles<'s>(
        &mut self,
        target: &Target<'_>,
        action: EditAction,
        parts: Option<CopiedStyles>,
        style_at: &'s dyn Fn(CellPos) -> Option<u32>,
    ) -> Option<NewStyles<'s>> {
        let new = NewStyles {
            action,
            style_at,
            parts: parts?,
        };
        self.may_format(target).then_some(new)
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

    fn copied(
        &self,
        action: EditAction,
        source: &A1Reference,
        taken: CopiedParts,
    ) -> Result<Copied, Refusal> {
        let sheet = sheet_of(self.workbook, source)?;
        let JoinedAreas { areas, axis } = joined(source)?;
        let mut pieces = Vec::with_capacity(areas.len());
        for named in areas {
            let from = Target {
                sheet: &sheet,
                area: without_unused_lines(named, sheet.cells),
            };
            check_inside(&from)?;
            let cells = from.sheet_area(from.area);
            self.check_loaded(&from, &cells)?;

            let is_values = taken.content == Some(CopiedContent::Values);
            let found = self.workbook.copied_cells(&cells, is_values);
            let own = found.ok_or_else(|| not_possible(action))?;
            let styles = own.styles.styles().collect();
            pieces.push(CopiedPiece {
                named,
                area: from.area,
                cells: own,
                styles,
                spills: self.workbook.spills(&cells),
            });
        }

        let mut lines = pieces.iter().map(|piece| size_of(piece.named));
        let first = lines.next().unwrap_or(BlockSize::ONE_CELL);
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
        styles: Option<NewStyles<'_>>,
    ) -> Result<bool, Refusal> {
        let open = self.ask_locks(target).open();
        let mut is_all_there = super::is_whole(&open, target.area);
        for writable in self.writable(target, open)? {
            let area = writable.open().area();
            let is_there = if pasted.can_leave_cells() {
                let cells = self.changed_cells(target, area, pasted)?;
                self.keep_some(target, &writable, &cells)?
            } else {
                let block = self.pasted_content(target, area, pasted)?;
                self.keep_write(target, writable, block)?
            };
            is_all_there &= self.keep_styles(target, area, is_there, styles)?;
        }

        Ok(is_all_there)
    }

    /// As [`Self::paste_parts`], for cells that nothing closes.
    pub(super) fn keep_cells(
        &mut self,
        target: &Target<'_>,
        writable: WritableCells,
        block: CellBlock,
        styles: Option<NewStyles<'_>>,
    ) -> Result<bool, Refusal> {
        let area = writable.open().area();
        let is_there = self.keep_write(target, writable, block)?;
        self.keep_styles(target, area, is_there, styles)
    }

    /// For cells whose new content is planned, or is there already.
    fn keep_styles(
        &mut self,
        target: &Target<'_>,
        area: Area,
        is_there: bool,
        styles: Option<NewStyles<'_>>,
    ) -> Result<bool, Refusal> {
        let Some(new) = styles else {
            return Ok(is_there);
        };

        let mut is_shown = true;
        for cells in self.restylable(&Target { area, ..*target }) {
            is_shown &= self.paste_styles(target, &cells, new)?;
        }
        if is_there && !is_shown {
            self.list.written_cells.push(target.reference(area));
        }

        Ok(is_there && is_shown)
    }

    /// As [`Self::paste_parts`]. Without new styles, the sheet doesn't allow them.
    pub(super) fn give_styles(
        &mut self,
        target: &Target<'_>,
        styles: Option<NewStyles<'_>>,
    ) -> Result<bool, Refusal> {
        let Some(new) = styles else {
            return Ok(false);
        };

        let mut is_all_there = true;
        for cells in self.restylable(target) {
            let area = cells.cells().area;
            is_all_there &= area == target.area;
            if !self.paste_styles(target, &cells, new)? {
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

    fn pasted_content(
        &mut self,
        target: &Target<'_>,
        area: Area,
        pasted: &Pasted<'_>,
    ) -> Result<CellBlock, Refusal> {
        let mut block = new_block(area)?;
        for at in cells_of(area) {
            let input = self.pasted_input(target, pasted, at)?;
            let cell = input.source(&mut block).map_err(no_memory)?;
            set(&mut block, area, at, cell)?;
        }

        Ok(block.finish())
    }

    /// A formula is written for the cell it comes from, and follows it.
    fn pasted_input<'p>(
        &mut self,
        target: &Target<'_>,
        pasted: &'p Pasted<'_>,
        at: CellPos,
    ) -> Result<CellInput<'p>, Refusal> {
        if let Some(next) = pasted.series_at(target.area, at) {
            return Ok(next.borrowed());
        }

        let found = pasted
            .cell_for(at)
            .and_then(|(piece, from)| Some((piece.input(from)?, from)));
        // Its formula has no result yet.
        let (input, from) =
            found.ok_or_else(|| Box::new(not_loaded_problem(target.reference(target.area))))?;
        let CellInput::Formula(text) = &input else {
            return Ok(input);
        };

        let moved = self
            .workbook
            .formula_at(text, from, at, pasted.follows)
            .map_err(|message| formula_problem(message, target, at))?
            .into_owned();
        self.count_formula_bytes(target, moved.len())?;
        Ok(CellInput::Formula(moved.into()))
    }

    /// Without those that stay as they are.
    fn changed_cells<'p>(
        &mut self,
        target: &Target<'_>,
        area: Area,
        pasted: &'p Pasted<'_>,
    ) -> Result<Vec<PastedCell<'p>>, Refusal> {
        let cells = target.sheet_area(area);
        if pasted.operation.is_some() {
            self.check_loaded(&Target { area, ..*target }, &cells)?;
        }
        let before = self.workbook.content_of(&cells);
        let before_at = |at| {
            let cell = cell_of(before.as_ref()?, area, at)?;
            CellInput::from_block(cell)
        };

        let mut changed = Vec::new();
        for at in cells_of(area).filter(|&at| !pasted.is_skipped(at)) {
            let input = self.pasted_input(target, pasted, at)?;
            changed.push(PastedCell { at, input });
        }
        if let Some(operation) = pasted.operation {
            changed = self.combined(target, operation, changed, &before_at)?;
        }

        changed.retain(|cell| before_at(cell.at).as_ref() != Some(&cell.input));
        Ok(changed)
    }

    /// As [`Self::keep_write`], for some of the cells.
    fn keep_some(
        &mut self,
        target: &Target<'_>,
        writable: &WritableCells,
        cells: &[PastedCell<'_>],
    ) -> Result<bool, Refusal> {
        if cells.is_empty() {
            return Ok(true);
        }

        let area = writable.open().area();
        let reference = target.reference(area);
        for some in cells.chunks(usize_from_u32(Axis::Row.length())) {
            let row_count = u32::try_from(some.len()).ok();
            let size = row_count
                .and_then(|count| BlockSize::new(count, 1))
                .ok_or_else(|| not_possible(EditAction::CopyCells))?;
            let mut block = CellBlockBuilder::new(size, BlockParts::Content).map_err(no_memory)?;
            for (row, cell) in (0..).zip(some) {
                let source = cell.input.source(&mut block).map_err(no_memory)?;
                let offset = CellOffset { row, column: 0 };
                block.set_content(offset, source).map_err(no_memory)?;
            }

            let places = some.iter().map(|cell| cell.at).collect();
            let change = ScatteredCells::new(places, block.finish())
                .and_then(|scattered| writable.part(area)?.write_some(scattered));
            self.list.changes.push(allowed(change, &reference)?);
        }

        self.list.written_cells.push(reference);
        Ok(false)
    }

    /// Returns whether the cells show these styles already.
    fn paste_styles(
        &mut self,
        target: &Target<'_>,
        cells: &RestylableCells,
        new: NewStyles<'_>,
    ) -> Result<bool, Refusal> {
        self.check_loaded(target, cells.cells())?;
        let area = cells.cells().area;
        let styles = cells_of(area).map(new.style_at);

        let sheet_id = &target.sheet.sheet_id;
        let keeps_locks = self.workbook.sheet_protection(sheet_id).is_some();
        let after = StyleRuns::new(area, styles)
            .and_then(|pasted| {
                self.workbook
                    .styles_after_paste(sheet_id, &pasted, new.parts, keeps_locks)
            })
            .ok_or_else(|| not_possible(new.action))?;
        if after.changes_nothing() {
            return Ok(true);
        }

        let restyled = allowed(cells.restyle(after), &target.reference(area))?;
        self.list.changes.push(restyled);
        Ok(false)
    }
}

const fn turned(size: BlockSize, is_transposed: bool) -> BlockSize {
    if is_transposed {
        BlockSize {
            rows: size.columns,
            columns: size.rows,
        }
    } else {
        size
    }
}

/// Each direction alone: one line there takes as many as the copy has, and more have to
/// be a multiple of them. When one direction doesn't fit, the copy is pasted once.
fn pasted_area(address: &A1Reference, size: BlockSize) -> Result<Area, Refusal> {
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

    area_of_block(asked.first(), pasted).ok_or_else(|| {
        let message = format!("The copy goes past the end of the sheet from {address}.");
        Box::new(Problem::new(ProblemCode::OutsideSheet, message).at(address.clone()))
    })
}

/// From the first to the last.
struct JoinedAreas {
    areas: Vec<Area>,
    /// Along which they follow each other.
    axis: Axis,
}

/// Excel copies several areas only when they have the same columns or the same rows.
fn joined(source: &A1Reference) -> Result<JoinedAreas, Refusal> {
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
            return Ok(JoinedAreas { areas, axis });
        }
    }

    let message = format!("The areas of {source} can't be copied together.");
    let hint = "Copy areas that have the same rows or the same columns and don't overlap.";
    Err(invalid(message, hint, source))
}
