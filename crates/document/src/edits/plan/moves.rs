//! Edits that give cells new places. Each is made as a whole or not at all.

use std::cmp::Reverse;

use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, PartShift, Shift};

use super::Planner;
use crate::address::A1Reference;
use crate::edits::allowed_change::{lines_past_the_end, AllowedChange, Judged};
use crate::edits::edit::{DeleteShift, DestinationMode, EditAction, InsertShift};
use crate::edits::problems::{no_order_problem, not_possible};
use crate::edits::result::NewPlace;
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::problem::{Problem, ProblemCode};
use crate::sort_keys::{SortBy, SortKeys};

/// Lines or single cells that come or go.
#[derive(Clone, Copy)]
pub(super) struct LinesEdit {
    action: EditAction,
    /// Along which single cells are pushed or pulled up.
    along: Option<Axis>,
    shift: fn(Lines) -> LineShift,
}

impl LinesEdit {
    pub(super) fn insert(to: Option<InsertShift>) -> Self {
        Self {
            action: EditAction::InsertCells,
            along: to.map(|direction| match direction {
                InsertShift::Down => Axis::Row,
                InsertShift::Right => Axis::Column,
            }),
            shift: LineShift::Insert,
        }
    }

    pub(super) fn delete(to: Option<DeleteShift>) -> Self {
        Self {
            action: EditAction::DeleteCells,
            along: to.map(|direction| match direction {
                DeleteShift::Up => Axis::Row,
                DeleteShift::Left => Axis::Column,
            }),
            shift: LineShift::Remove,
        }
    }
}

enum AreaShift {
    Lines(LineShift),
    Part(PartShift),
}

impl AreaShift {
    const fn axis(&self) -> Axis {
        match self {
            Self::Lines(lines) => lines.axis(),
            Self::Part(part) => part.shift().axis(),
        }
    }
}

impl Planner<'_> {
    pub(super) fn insert_or_delete(
        &mut self,
        address: &A1Reference,
        edit: LinesEdit,
    ) -> Result<(), Refusal> {
        let mut shifts = Vec::with_capacity(address.areas().len());
        for (index, &area) in address.areas().iter().enumerate() {
            let earlier = address.areas().iter().take(index);
            if earlier.copied().any(|other| other.intersects(area)) {
                return Err(invalid(
                    format!("The areas of {address} overlap."),
                    "Name each cell once.",
                    address,
                ));
            }
            shifts.push((area, shift_for(area, edit, address)?));
        }

        // From the end of the sheet, so that each leaves the ones before it in place.
        shifts.sort_by_key(|(area, shift)| Reverse(area.lines(shift.axis()).first()));
        for (area, shift) in shifts {
            // As with an edit for each: together they can push off more than one alone.
            self.make_planned()?;
            let sheet = sheet_of(self.workbook, address)?;
            match shift {
                AreaShift::Part(part) => {
                    let target = Target {
                        sheet: &sheet,
                        area,
                    };
                    self.shift_part(&target, part)?;
                }
                AreaShift::Lines(LineShift::Remove(rows)) if rows.axis() == Axis::Row => {
                    self.remove_rows(address, &sheet, rows)?;
                }
                AreaShift::Lines(lines) => self.shift_lines(&sheet, lines)?,
            }
            if self.list.is_refused {
                break;
            }
        }

        Ok(())
    }

    /// As in Excel, a table that loses all of its data keeps one empty row.
    fn remove_rows(
        &mut self,
        address: &A1Reference,
        sheet: &EditedSheet,
        rows: Lines,
    ) -> Result<(), Refusal> {
        let plan = self.workbook.rows_to_remove(&sheet.sheet_id, rows);
        let mut was_blank = true;
        for &area in &plan.cleared {
            was_blank &= self.add_clear(&Target { sheet, area }.reference(area))?;
        }
        if plan.removed.is_empty() {
            self.report_unchanged(address, was_blank);
        }

        for &rows in plan.removed.iter().rev() {
            if self.list.is_refused {
                break;
            }
            self.make_planned()?;
            let sheet = sheet_of(self.workbook, address)?;
            self.shift_lines(&sheet, LineShift::Remove(rows))?;
        }

        Ok(())
    }

    fn shift_lines(&mut self, sheet: &EditedSheet, shift: LineShift) -> Result<(), Refusal> {
        if let Some(lost) = lines_past_the_end(sheet, shift) {
            self.check_nothing_is_lost(&Target {
                sheet,
                area: sheet.cells.with_lines(lost),
            })?;
        }

        self.keep_shift(sheet, Shift::Lines(shift), shift.split(sheet.cells));
        Ok(())
    }

    /// The cells are pushed off the end of the sheet.
    fn check_nothing_is_lost(&self, lost: &Target<'_>) -> Result<(), Refusal> {
        if self.workbook.has_nothing(&lost.sheet_area(lost.area)) {
            return Ok(());
        }

        let reference = lost.reference(lost.area);
        let message = format!("{reference} isn't blank and would leave the sheet.");
        let problem = Problem::new(ProblemCode::OutsideSheet, message)
            .with_hint("Clear these cells first, or insert fewer.");
        Err(Box::new(problem.at(reference)))
    }

    /// Excel's Shift cells: the cells up to the end of the sheet go along.
    fn shift_part(&mut self, target: &Target<'_>, part: PartShift) -> Result<(), Refusal> {
        self.check_size(target)?;
        let axis = part.shift().axis();
        let last = target.sheet.cells.lines(axis).last();
        let from_here = Lines::between(axis, target.area.lines(axis).first(), last)
            .ok_or_else(|| Box::new(not_possible(EditAction::MoveCells)))?;
        self.check_loaded(
            target,
            &target.sheet_area(target.area.with_lines(from_here)),
        )?;

        match part.shift() {
            LineShift::Insert(inserted) => self.push_cells(target, part, inserted, last),
            LineShift::Remove(removed) => self.pull_cells(target, part, removed, last),
            LineShift::Move(_) => Err(Box::new(not_possible(EditAction::MoveCells))),
        }
    }

    fn push_cells(
        &mut self,
        target: &Target<'_>,
        part: PartShift,
        inserted: Lines,
        last: u32,
    ) -> Result<(), Refusal> {
        let place = |first: u32, end: u32| {
            Lines::between(inserted.axis(), first, end).map(|along| target.area.with_lines(along))
        };
        let first_lost = inserted.first().max(last + 1 - inserted.count());
        if let Some(lost) = place(first_lost, last) {
            self.check_nothing_is_lost(&Target {
                sheet: target.sheet,
                area: lost,
            })?;
        }

        let pushed = first_lost
            .checked_sub(1)
            .and_then(|end| place(inserted.first(), end));
        match pushed {
            Some(cells) => {
                let places = part.shift().split(cells);
                self.keep_shift(target.sheet, Shift::Part(part), places);
            }
            None => self.report_unchanged(&target.reference(target.area), true),
        }

        Ok(())
    }

    fn pull_cells(
        &mut self,
        target: &Target<'_>,
        part: PartShift,
        removed: Lines,
        last: u32,
    ) -> Result<(), Refusal> {
        if let Some(behind) = Lines::between(removed.axis(), removed.last() + 1, last) {
            let places = part.shift().split(target.area.with_lines(behind));
            self.keep_shift(target.sheet, Shift::Part(part), places);
            return Ok(());
        }

        // At the end of the sheet nothing comes up behind the cells.
        let reference = target.reference(target.area);
        let had_no_style = self.restyle(target, None)?;
        let was_blank = self.add_clear(&reference)?;
        self.report_unchanged(&reference, had_no_style && was_blank);
        Ok(())
    }

    pub(super) fn move_cells(
        &mut self,
        source: &A1Reference,
        start: &A1Reference,
        mode: Option<DestinationMode>,
    ) -> Result<(), Refusal> {
        let source_sheet = sheet_of(self.workbook, source)?;
        let start_sheet = sheet_of(self.workbook, start)?;
        let &[area] = source.areas() else {
            return Err(invalid(
                format!("{source} is more than one area."),
                "Move one area at a time.",
                source,
            ));
        };
        let &[first] = start.areas() else {
            return Err(one_start_cell(start));
        };
        if first.first() != first.last() {
            return Err(one_start_cell(start));
        }

        let from = Target {
            sheet: &source_sheet,
            area,
        };
        let to = Target {
            sheet: &start_sheet,
            area: first,
        };
        match mode.unwrap_or(DestinationMode::Replace) {
            DestinationMode::Replace => self.cut(&from, &to),
            DestinationMode::Insert if source_sheet.sheet_id == start_sheet.sheet_id => {
                self.move_lines(&from, first)
            }
            DestinationMode::Insert => Err(invalid(
                "Rows and columns can only be moved within their sheet.".to_owned(),
                "Insert lines on the other sheet, then move the cells there with \"replace\".",
                start,
            )),
        }
    }

    /// Of the place, only the first cell counts.
    fn cut(&mut self, from: &Target<'_>, to: &Target<'_>) -> Result<(), Refusal> {
        // Whole rows and columns end where the sheet does.
        let inside = from.sheet.cells.intersection(from.area);
        let source = Target {
            sheet: from.sheet,
            area: inside.unwrap_or(from.area),
        };
        self.check_size(&source)?;
        let Some(cut) = Cut::new(source.area, to.area.first()) else {
            let place = to.reference(to.area);
            let message = format!("The cells don't fit at {place}.");
            let problem = Problem::new(ProblemCode::OutsideSheet, message);
            return Err(Box::new(problem.at(place)));
        };
        let target = Target {
            sheet: to.sheet,
            area: cut.target(),
        };
        self.check_size(&target)?;

        let is_same_sheet = from.sheet.sheet_id == to.sheet.sheet_id;
        let is_in_place = is_same_sheet && cut.source() == cut.target();
        if is_in_place {
            self.report_unchanged(&source.reference(source.area), true);
            return Ok(());
        }

        for cells in [&source, &target] {
            self.check_loaded(cells, &cells.sheet_area(cells.area))?;
        }
        let given = &self.options.permissions;
        let judged = AllowedChange::cut_to_sheet(from.sheet, to.sheet, cut, self.workbook, given);
        let moved = NewPlace {
            source: source.reference(source.area),
            target: target.reference(target.area),
        };
        self.keep_judged(judged.map(|change| vec![change]), [moved]);
        Ok(())
    }

    /// Excel's Insert Cut Cells: the lines go before the one of the start cell.
    fn move_lines(&mut self, target: &Target<'_>, before: Area) -> Result<(), Refusal> {
        let Target { sheet, area } = *target;
        let reference = target.reference(area);
        let axis = whole_lines(area).ok_or_else(|| {
            invalid(
                format!("{reference} is no whole row or column."),
                "Move whole rows or columns, as in Data!3:4, or leave out destinationMode.",
                &reference,
            )
        })?;

        let from = area.lines(axis);
        let place = before.lines(axis).first();
        if (from.first()..=from.last() + 1).contains(&place) {
            self.report_unchanged(&reference, true);
            return Ok(());
        }

        let to = if place > from.last() {
            place - from.count()
        } else {
            place
        };
        let moved =
            LineMove::new(from, to).ok_or_else(|| Box::new(not_possible(EditAction::MoveCells)))?;
        let shift = LineShift::Move(moved);
        self.keep_shift(sheet, Shift::Lines(shift), shift.split(sheet.cells));
        Ok(())
    }

    pub(super) fn sort_rows(
        &mut self,
        address: &A1Reference,
        keys: &SortKeys,
        has_header_row: bool,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let &[named] = address.areas() else {
            return Err(invalid(
                format!("{address} is more than one area."),
                "Sort one area at a time.",
                address,
            ));
        };
        let all = sheet.cells.intersection(named).unwrap_or(named);
        let rows = all.lines(Axis::Row);
        let first = rows.first() + u32::from(has_header_row);
        let Some(data) = Lines::between(Axis::Row, first, rows.last()) else {
            self.report_unchanged(address, true);
            return Ok(());
        };

        let target = Target {
            sheet: &sheet,
            area: all.with_lines(data),
        };
        self.check_size(&target)?;
        check_keys(keys, &target)?;
        let cells = target.sheet_area(target.area);
        self.check_loaded(&target, &cells)?;
        let sorted = self.workbook.sorted_rows(&cells, keys);
        let order = sorted.map_err(|reason| {
            let place = target.reference(target.area);
            Box::new(no_order_problem(reason, place))
        })?;

        let given = &self.options.permissions;
        match AllowedChange::sort(&target, order, keys, self.workbook, given) {
            Ok(changes) if changes.is_empty() => self.report_unchanged(address, true),
            Ok(changes) => {
                self.list.changes.extend(changes);
                self.list.written_cells.push(target.reference(target.area));
            }
            Err(problems) => self.refuse(problems),
        }
        Ok(())
    }

    fn keep_shift(&mut self, sheet: &EditedSheet, shift: Shift, places: Vec<(Area, Area)>) {
        let given = &self.options.permissions;
        let judged = AllowedChange::shift(sheet, shift, self.workbook, given);
        let place = |area| A1Reference::new(Some(&sheet.name), area);
        let moved = places
            .into_iter()
            .filter(|(before, after)| before != after)
            .map(|(before, after)| NewPlace {
                source: place(before),
                target: place(after),
            });
        self.keep_judged(judged, moved);
    }

    fn keep_judged(
        &mut self,
        judged: Judged<Vec<AllowedChange>>,
        moved: impl IntoIterator<Item = NewPlace>,
    ) {
        match judged {
            Ok(changes) => {
                self.list.changes.extend(changes);
                self.list.has_moves = true;
                self.list.moved_cells.extend(moved);
            }
            Err(problems) => self.refuse(problems),
        }
    }
}

/// Rows before columns: all cells of a sheet are both.
fn whole_lines(area: Area) -> Option<Axis> {
    let has_all = |axis: Axis| area.lines(axis).count() == axis.length();
    if has_all(Axis::Column) {
        Some(Axis::Row)
    } else {
        has_all(Axis::Row).then_some(Axis::Column)
    }
}

fn shift_for(area: Area, edit: LinesEdit, address: &A1Reference) -> Result<AreaShift, Refusal> {
    let shift = |axis| (edit.shift)(area.lines(axis));
    match (whole_lines(area), edit.along) {
        (Some(axis), None) => Ok(AreaShift::Lines(shift(axis))),
        (Some(axis), Some(along)) if axis == along => Ok(AreaShift::Lines(shift(axis))),
        (Some(_), Some(_)) => Err(invalid(
            format!("{address} can't be shifted this way."),
            "Leave shift out for whole rows and columns.",
            address,
        )),
        (None, Some(along)) => PartShift::new(shift(along), area.lines(along.other()))
            .map(AreaShift::Part)
            .ok_or_else(|| Box::new(not_possible(edit.action))),
        (None, None) => Err(invalid(
            format!("{address} is no whole row or column, and shift is missing."),
            "Say in shift where the cells go, or name whole rows or columns, as in Data!3:4.",
            address,
        )),
    }
}

fn check_keys(keys: &SortKeys, target: &Target<'_>) -> Result<(), Refusal> {
    let place = target.reference(target.area);
    if keys.as_slice().is_empty() {
        return Err(invalid(
            "The sort has no keys.".to_owned(),
            "Name at least one column in keys.",
            &place,
        ));
    }

    let columns = target.area.lines(Axis::Column);
    for key in keys.as_slice() {
        if !(columns.first()..=columns.last()).contains(&key.column.index()) {
            return Err(invalid(
                format!("A key is outside of {place}."),
                "Sort by columns of the target, or make the target wider.",
                &place,
            ));
        }

        let is_by_plain_value =
            matches!(&key.by, SortBy::Value(by_value) if !by_value.is_case_sensitive);
        if !is_by_plain_value {
            let message = "Sorting by color or by upper and lower case isn't possible here yet.";
            let problem = Problem::new(ProblemCode::EditNotSupported, message)
                .with_hint("Sort by the values of the column.");
            return Err(Box::new(problem.at(place)));
        }
    }

    Ok(())
}

fn one_start_cell(start: &A1Reference) -> Refusal {
    invalid(
        format!("{start} is more than one cell."),
        "Give only the first cell of the place, as in Data!B2.",
        start,
    )
}

fn invalid(message: String, hint: &str, place: &A1Reference) -> Refusal {
    let problem = Problem::new(ProblemCode::InvalidEdit, message);
    Box::new(problem.with_hint(hint).at(place.clone()))
}
