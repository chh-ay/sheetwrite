//! Cells that are pasted as a copy, with their content and their formats in one edit.

use std::num::NonZeroU32;

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};

use super::{
    allowed, cell_of, check_inside, fault, invalid, new_block, no_answer, no_block, set,
    unused_parts, without_unused_lines, Planner,
};
use crate::address::A1Reference;
use crate::block_area::{area_of_block, cells_of, offset_in, size_of};
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::edits::cell_input::CellInput;
use crate::edits::copied_objects::InCopy;
use crate::edits::copied_parts::{CopiedContent, CopiedParts, CopiedStyles};
use crate::edits::edit::{EditAction, FillKind, FillRule};
use crate::edits::locks::allowed_change::{RestylableCells, WritableCells};
use crate::edits::locks::closed_cells::{refused_on_sheet, Asked, FormatWish};
use crate::edits::merged_cells::Brought;
use crate::edits::problems::not_loaded_problem;
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::workbook::{CopiedCells, EditedSheet, SeriesCells};
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::Choice;
use crate::sheet_protection::SheetAction;
use crate::style::StyleId;
use crate::style_runs::{StyleRuns, StylesByPlace};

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
}

/// What the target gets.
struct Pasted<'c> {
    action: EditAction,
    copied: &'c Copied,
    /// Where one copy begins. The others lie around it.
    first: CellPos,
    /// Empty for a paste.
    series: SeriesCells,
}

/// The styles that cells get.
#[derive(Clone, Copy)]
pub(super) struct NewStyles<'s> {
    action: EditAction,
    /// Of the whole target. `None` leaves the format of a cell alone, and the number
    /// [`StyleId::NOT_LISTED`] takes it off.
    styles: &'s StylesByPlace<'s>,
    parts: CopiedStyles,
}

impl NewStyles<'_> {
    /// Also of the whole target.
    pub(super) const fn with<'s>(self, styles: &'s StylesByPlace<'s>) -> NewStyles<'s> {
        NewStyles {
            action: self.action,
            styles,
            parts: self.parts,
        }
    }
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

    /// Of so many cells from `first` down, by the styles of its stored ones.
    fn styles_below<'s>(
        &self,
        stored: &'s StylesByPlace<'_>,
        first: CellPos,
        row_count: u32,
    ) -> impl Iterator<Item = (u64, Option<u32>)> + 's {
        let asked = Lines::new(Axis::Row, first.row.index(), row_count).and_then(|rows| {
            Area::new(first, first)
                .with_lines(rows)
                .intersection(self.area)
        });
        let stored_count = asked.map_or(0, |cells| cells.lines(Axis::Row).count());

        // A column that isn't stored has no style.
        let column = first.col.index() - self.area.first().col.index();
        let of_column = usize::try_from(column)
            .ok()
            .and_then(|place| self.cells.column_styles.get(place).copied())
            .unwrap_or(StyleId::PLAIN.number());
        let blank = (stored_count < row_count)
            .then(|| (u64::from(row_count - stored_count), Some(of_column)));
        let shown = asked.into_iter().flat_map(|cells| stored.of_cells(cells));
        shown.chain(blank)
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
        let (place, from) = self.source_of(at)?;
        Some((self.copied.pieces.get(place)?, from))
    }

    /// As [`Self::cell_for`], with the place of the piece.
    fn source_of(&self, at: CellPos) -> Option<(usize, CellPos)> {
        let within = |place: u32, first: u32, count: NonZeroU32| {
            let distance = i64::from(place) - i64::from(first);
            u32::try_from(distance.rem_euclid(i64::from(count.get()))).ok()
        };
        let Copied { pieces, axis, size } = self.copied;
        let mut offset = CellOffset {
            row: within(at.row.index(), self.first.row.index(), size.rows)?,
            column: within(at.col.index(), self.first.col.index(), size.columns)?,
        };

        for (place, piece) in pieces.iter().enumerate() {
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
            return Some((place, cell));
        }

        None
    }

    /// Column by column from those of the copied cells, without asking for each cell. What
    /// repeats down a column is looked up once.
    fn styles(&self, target: Area) -> Option<StyleRuns> {
        let pieces = self.copied.pieces.iter();
        let stored: Vec<_> = pieces
            .map(|piece| StylesByPlace::new(&piece.cells.styles))
            .collect();
        let row_count = target.lines(Axis::Row).count();
        let repeated = row_count.min(self.copied.size.rows.get());
        let row = target.first().row;
        let columns = target.first().col.index()..=target.last().col.index();

        let counts = columns.filter_map(Col::new).flat_map(|column| {
            let first = CellPos { row, col: column };
            let once = self.styles_down(&stored, first, repeated);
            let mut left = u64::from(row_count);
            (0..once.len()).cycle().map_while(move |place| {
                let &(found, style) = once.get(place)?;
                let cell_count = found.min(left);
                left -= cell_count;
                (cell_count > 0).then_some((cell_count, style))
            })
        });
        StyleRuns::from_counts(target, counts)
    }

    /// Of so many cells from `first` down.
    fn styles_down(
        &self,
        stored: &[StylesByPlace<'_>],
        first: CellPos,
        row_count: u32,
    ) -> Vec<(u64, Option<u32>)> {
        let pieces = &self.copied.pieces;
        let mut next = first.row.index();
        let end = next + row_count;
        let parts = std::iter::from_fn(|| {
            let row = Row::new(next).filter(|_| next < end)?;
            let (place, from) = self.source_of(CellPos { row, ..first })?;
            let left_in_piece = pieces.get(place)?.named.last().row.index() + 1;
            let row_count = (left_in_piece - from.row.index()).min(end - next);
            next += row_count;
            Some((place, from, row_count))
        });
        let styles = parts.flat_map(|(place, from, row_count)| {
            let piece = pieces.get(place).zip(stored.get(place)).into_iter();
            piece.flat_map(move |(own, styles)| own.styles_below(styles, from, row_count))
        });
        styles.collect()
    }
}

impl Pasted<'_> {
    fn series_at(&self, target: Area, at: CellPos) -> Option<&CellInput<'static>> {
        self.series.get(place_in(target, at)?)?.as_ref()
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
        parts: Option<CopiedParts>,
    ) -> Result<(), Refusal> {
        let taken = parts.unwrap_or(CopiedParts::ALL);
        let sheet = sheet_of(self.workbook, address)?;
        let copied = self.copied(EditAction::CopyCells, source, taken)?;
        let pasted_to = pasted_area(address, copied.size)?;
        let room = copied.with_room(sheet.stored);
        let area = if taken.content.is_some() {
            self.used_part(&sheet, pasted_to, room)
        } else {
            self.used_part_for_formats(&sheet, pasted_to, room)
        };
        let target = Target {
            sheet: &sheet,
            area,
        };
        let pasted = Pasted {
            action: EditAction::CopyCells,
            copied: &copied,
            first: target.area.first(),
            series: Vec::new(),
        };
        let is_all_there = self.paste_parts(&target, &pasted, taken)?;

        self.report_unchanged(&target.reference(target.area), is_all_there);
        if parts.is_none() {
            self.report_left_out(source, ObjectType::ALL)?;
        }
        Ok(())
    }

    /// As [`Self::used_part`]. Pasted formats go onto the locked cells of a protected sheet,
    /// but not onto those of a protected range.
    fn used_part_for_formats(&mut self, sheet: &EditedSheet, named: Area, room: Area) -> Area {
        let used = without_unused_lines(named, room);
        let asked = &Asked::for_edit(&self.options.permissions);
        if refused_on_sheet(sheet, SheetAction::FormatCells, self.workbook, asked).is_none() {
            for unused in unused_parts(sheet, named, used) {
                self.restylable(&unused);
            }
        }

        used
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
                area: self.used_part(&sheet, area, sheet.stored),
            };
            let series = match copied.pieces.as_slice() {
                [piece] if rule.kind != FillKind::Copy && taken.content.is_some() => {
                    let cells = &piece.cells;
                    let found = self
                        .workbook
                        .series_after(piece.area, cells, target.area, rule);
                    found.map_err(|reason| no_answer(action, reason))?
                }
                _ => Vec::new(),
            };
            let pasted = Pasted {
                action,
                copied: &copied,
                first: from.first(),
                series,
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
        let found = taken.styles.map(|_| pasted.styles(target.area));
        let checked = found.map(|own| own.ok_or_else(|| fault("the styles of a copy")));
        let whole = checked.transpose()?;
        let by_place = whole.as_ref().map(StylesByPlace::new);
        let asked = taken.styles.zip(by_place.as_ref());
        let styles =
            asked.and_then(|(parts, styles)| self.new_styles(target, pasted.action, parts, styles));
        if taken.content.is_some() {
            let is_one_cell = pasted.copied.size == BlockSize::ONE_CELL;
            // By what was asked for: a protected sheet can leave the styles out.
            let brought = match (taken.styles, pasted.action) {
                (None | Some(CopiedStyles::OnlyNumberFormats), _) => Brought::OnlyContent,
                (Some(_), EditAction::CopyCells) if is_one_cell => Brought::OneCell,
                (Some(_), _) => Brought::Cells,
            };
            return self.paste(target, pasted, brought, styles);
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
        parts: CopiedStyles,
        styles: &'s StylesByPlace<'s>,
    ) -> Option<NewStyles<'s>> {
        self.may_format(target).then_some(NewStyles {
            action,
            styles,
            parts,
        })
    }

    /// As in Excel, a protected sheet can leave out the formats and still take the content.
    fn may_format(&mut self, target: &Target<'_>) -> bool {
        let asked = &Asked::for_edit(&self.options.permissions);
        let action = SheetAction::FormatCells;
        let refused = refused_on_sheet(target.sheet, action, self.workbook, asked);
        let may_format = refused.is_none();
        if let Some(cells) = refused {
            let problem = cells.problem.at(target.reference(target.area));
            self.report(problem.as_warning());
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
                area: without_unused_lines(named, sheet.stored),
            };
            check_inside(&from)?;
            let cells = from.sheet_area(from.area);
            self.check_loaded(&from, &cells)?;

            let is_values = taken.content == Some(CopiedContent::Values);
            let found = self.workbook.copied_cells(&cells, is_values);
            let own = found.map_err(|reason| no_answer(action, reason))?;
            pieces.push(CopiedPiece {
                named,
                area: from.area,
                cells: own,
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
        brought: Brought<'_>,
        styles: Option<NewStyles<'_>>,
    ) -> Result<bool, Refusal> {
        let cells = self.by_merges(target, brought)?;
        let mut open = Vec::new();
        for &area in &cells.shown {
            open.extend(self.ask_locks(&Target { area, ..*target }).open());
        }
        for &area in &cells.covered {
            self.give_styles_under_merge(&Target { area, ..*target }, styles)?;
        }

        let mut is_all_there = super::is_whole(&open, target.area);
        for writable in self.writable(target, open)? {
            let area = writable.open().area();
            let block = self.pasted_content(target, area, pasted)?;
            is_all_there &= self.keep_cells(target, writable, block, styles)?;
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

    /// A merge's border and fill come from all of its cells.
    pub(super) fn give_styles_under_merge(
        &mut self,
        covered: &Target<'_>,
        styles: Option<NewStyles<'_>>,
    ) -> Result<(), Refusal> {
        if styles.is_some() {
            self.give_styles(covered, styles)?;
        }
        Ok(())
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
        let asked = &Asked::for_edit(&self.options.permissions);
        let wish = FormatWish::KeepsLocks;
        let (cells, problems) = RestylableCells::ask(target, self.workbook, asked, wish);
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
                let cell = next.source(&mut block).map_err(no_block)?;
                set(&mut block, area, at, cell)?;
                continue;
            }

            let found = pasted
                .cell_for(at)
                .and_then(|(piece, from)| Some((piece.input(from)?, from)));
            // Its formula has no result yet.
            let (mut input, from) =
                found.ok_or_else(|| Box::new(not_loaded_problem(target.reference(area))))?;

            if let CellInput::Formula(text) = &input {
                let sheet_id = &target.sheet.sheet_id;
                let formula = self.workbook.formula_at(sheet_id, text, from, at);
                let moved = formula.into_owned();
                self.count_formula_bytes(target, moved.len())?;
                input = CellInput::Formula(moved.into());
            }
            let cell = input.source(&mut block).map_err(no_block)?;
            set(&mut block, area, at, cell)?;
        }

        Ok(block.finish())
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
        let part = new.styles.part(area);
        let pasted = part.ok_or_else(|| fault("the styles of a paste"))?;

        let sheet_id = &target.sheet.sheet_id;
        let keeps_locks = self.workbook.sheet_protection(sheet_id).is_some();
        let after = self
            .workbook
            .styles_after_paste(sheet_id, &pasted, new.parts, keeps_locks)
            .map_err(|reason| no_answer(new.action, reason))?;
        if after.changes_nothing() {
            return Ok(true);
        }

        let restyled = allowed(cells.restyle(after), &target.reference(area))?;
        self.list.changes.push(restyled);
        Ok(false)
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
