mod copies;
pub(super) mod moves;
pub(crate) mod query_result;

use sheetwrite_base::{Area, Axis, CellPos};

use self::copies::NewStyles;
use crate::address::A1Reference;
use crate::block_area::{area_of_block, cells_of, offset_in, size_of};
use crate::cell_block::builder::{BlockError, BlockParts, CellBlockBuilder, CellSource};
use crate::cell_block::{BlockCell, BlockContent, BlockSize, CellBlock};
use crate::change::ChangeRefusal;
use crate::edits::apply::{EditOptions, OnRefusedCell};
use crate::edits::cell_input::{plain_formula, CellInput, CellInputs, UnreadTexts};
use crate::edits::cell_styles::CellStyles;
use crate::edits::copied_parts::CopiedStyles;
use crate::edits::edit::{ClearedPart, ClearedParts, Edit, EditAction};
use crate::edits::locks::allowed_change::{
    AllowedChange, AskedCells, ClearableCells, JudgedCells, OpenCells, RestylableCells,
    WritableCells,
};
use crate::edits::locks::closed_cells::{Asked, FormatWish};
use crate::edits::locks::opened_cells::LocksOfEdit;
use crate::edits::merged_cells::Brought;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::moves::LinesEdit;
use crate::edits::problems::{
    change_problem, entry_problem, fixed_problem, no_answer_problem, no_typing_problem,
    not_loaded_problem, not_possible_problem,
};
use crate::edits::result::NewPlace;
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::validation::{failing_cells, ActiveRule, NewContent};
use crate::edits::value_problems::value_problems;
use crate::edits::workbook::{
    BroughtStyles, EditableWorkbook, EditedSheet, EntryNote, ReadTexts, TypedCells,
};
use crate::ids::SheetId;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;
use crate::style::Style;
use crate::style_runs::{StyleRuns, StylesByPlace};
use crate::validation_rule::{AlertStyle, ValidationRule};

/// As many as the largest sheet that the engine holds in memory.
pub(super) const CELLS_MAX: u32 = 20_000_000;

/// The tests reach a small limit without filling memory.
const FORMULA_BYTES_MAX: usize = if cfg!(test) { 1024 } else { 256 * 1024 * 1024 };

/// What the edits of a list come to, as far as they are planned.
#[derive(Default)]
pub(super) struct PlannedList {
    /// Those that the workbook hasn't made yet.
    pub(super) changes: Vec<AllowedChange>,
    /// Those of the last edit.
    pub(super) locks: LocksOfEdit,
    pub(super) written_cells: Vec<A1Reference>,
    pub(super) moved_cells: Vec<NewPlace>,
    pub(super) problems: Vec<Problem>,
    pub(super) is_refused: bool,
    /// Once they are taken.
    has_changes: bool,
    edit_index: u32,
    /// How many of `written_cells` are of the edits before this one.
    written_before: usize,
    /// Cells of this edit, each area in one column.
    noted: Vec<(Area, EntryNote)>,
    written_cell_count: u64,
    formula_byte_count: usize,
}

impl PlannedList {
    /// The changes so far, to make them before the next edit is planned.
    pub(super) fn take_changes(&mut self) -> Vec<AllowedChange> {
        self.has_changes |= !self.changes.is_empty();
        std::mem::take(&mut self.changes)
    }

    pub(super) const fn edit_index(&self) -> u32 {
        self.edit_index
    }
    /// Makes the last changes of an edit.
    pub(super) fn make_rest(
        &mut self,
        changes: Vec<AllowedChange>,
        workbook: &mut dyn EditableWorkbook,
        options: &EditOptions,
    ) -> Result<(), Box<Problem>> {
        let locks = std::mem::take(&mut self.locks);
        locks.make_last(changes, workbook, &options.permissions)
    }

    /// Moves too, also when no cell moved: rows can go from the end of a sheet.
    pub(super) fn add_moves(&mut self, moved: impl IntoIterator<Item = NewPlace>) {
        self.has_changes = true;
        self.moved_cells.extend(moved);
    }

    pub(super) const fn has_changes(&self) -> bool {
        !self.is_refused && self.has_changes
    }

    /// For what is made without being planned, as an undo is.
    pub(super) const fn note_change(&mut self) {
        self.has_changes = true;
    }

    /// Nothing of it stays: only the problems are reported.
    pub(super) fn forget_changes(&mut self) {
        self.written_cells.clear();
        self.moved_cells.clear();
        self.has_changes = false;
    }

    /// For the whole list, whatever its other edits are.
    pub(super) fn refuse(&mut self, problem: Problem) {
        self.problems.push(problem);
        self.is_refused = true;
    }

    pub(super) fn refuse_all(&mut self, problems: Vec<Problem>) {
        self.problems.extend(problems);
        self.is_refused = true;
    }
}

/// Plans one edit on the workbook as it is now.
pub(super) struct Planner<'w> {
    pub(super) workbook: &'w mut dyn EditableWorkbook,
    pub(super) options: &'w EditOptions,
    pub(super) list: &'w mut PlannedList,
}

impl Planner<'_> {
    pub(super) fn plan(&mut self, edit_index: u32, edit: Edit) {
        self.list.edit_index = edit_index;
        self.list.written_before = self.list.written_cells.len();
        let is_skipping = self.options.on_refused_cell == OnRefusedCell::Skip;
        let planned = if is_skipping && edit.is_one_whole() {
            let options = EditOptions {
                on_refused_cell: OnRefusedCell::RejectBatch,
                ..self.options.clone()
            };
            self.with_options(&options).add(edit)
        } else {
            self.add(edit)
        };
        if let Err(refusal) = planned {
            self.report(*refusal);
            self.list.is_refused = true;
        }
    }

    fn with_options<'p>(&'p mut self, options: &'p EditOptions) -> Planner<'p> {
        Planner {
            workbook: &mut *self.workbook,
            options,
            list: &mut *self.list,
        }
    }

    /// From here on, every question is answered with what is planned so far in place.
    pub(super) fn make_planned(&mut self) -> Result<(), Refusal> {
        let changes = self.list.take_changes();
        if changes.is_empty() {
            return Ok(());
        }

        let given = &self.options.permissions;
        self.list.locks.make_part(changes, self.workbook, given)
    }

    fn active_rules(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ValidationRule> {
        if self.options.ignores_validation {
            return Vec::new();
        }

        let found = self
            .workbook
            .objects_on(sheet_id, ObjectType::ValidationRule, areas);
        found
            .iter()
            .filter_map(validation_rule)
            .filter(|rule| !rule.alert.is_off && rule.condition.is_some())
            .cloned()
            .collect()
    }

    pub(super) fn report(&mut self, problem: Problem) {
        let of_edit = problem.in_edit(self.list.edit_index);
        self.list.problems.push(of_edit);
    }

    fn report_all(&mut self, problems: Vec<Problem>) {
        for problem in problems {
            self.report(problem);
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one short arm for each kind of edit, best read as one list"
    )]
    fn add(&mut self, edit: Edit) -> Result<(), Refusal> {
        match edit {
            Edit::WriteCells {
                target,
                values,
                styles: Some(styles),
            } => self.write_styled(&target, values, &styles),
            Edit::WriteCells { target, values, .. } => {
                self.add_write(&target, values.unwrap_or(CellInputs::Nothing))
            }
            Edit::EnterText { target, text } => self.add_typed(&target, &text),
            Edit::SetCellStyle { target, style } => {
                let is_all_there = self.add_style(&target, Some(&style))?;
                self.report_unchanged(&target, is_all_there);
                Ok(())
            }
            Edit::SetRowLayout { target, patch } => self.add_row_layout(&target, patch),
            Edit::SetColumnLayout {
                target,
                name,
                width,
                patch,
            } => self.add_column_layout(&target, name, width, patch),
            Edit::AddSheet(new) => self.add_sheet(&new),
            Edit::RemoveSheet { sheet_name } => self.remove_sheet(&sheet_name),
            Edit::UpdateSheetSettings {
                sheet_name,
                name,
                settings,
            } => self.update_sheet(&sheet_name, name.as_deref(), settings),
            Edit::UpdateWorkbookSettings(settings) => {
                self.update_workbook(settings);
                Ok(())
            }
            Edit::CopyCells {
                source,
                target,
                parts,
            } => self.copy_cells(&source, &target, parts),
            Edit::FillCells {
                source,
                target,
                rule,
                parts,
            } => self.fill_cells(&source, &target, &rule, parts),
            Edit::ClearCells { target, parts } => self.clear_parts(&target, parts.as_ref()),
            Edit::MergeCells { target } => self.merge_cells(&target),
            Edit::SetObject(object) => self.set_object(object),
            Edit::RemoveObject(object) => self.remove_object(object),
            Edit::TableToCells { name } => self.table_to_cells(&name),
            Edit::CreateTable {
                target,
                has_header_row,
                name,
            } => self.create_table(&target, has_header_row, name.as_deref()),
            Edit::ResizeTable { name, target } => self.resize_table(&name, &target),
            Edit::SetTableRows {
                name,
                header,
                totals,
            } => self.set_table_rows(&name, header, totals),

            Edit::InsertCells { target, shift } => {
                self.insert_or_delete(&target, LinesEdit::insert(shift))
            }
            Edit::DeleteCells { target, shift } => {
                self.insert_or_delete(&target, LinesEdit::delete(shift))
            }
            Edit::MoveCells {
                source,
                start_cell,
                destination_mode,
            } => self.move_cells(&source, &start_cell, destination_mode),
            Edit::SortRows {
                target,
                keys,
                has_header_row,
            } => self.sort_rows(&target, &keys, has_header_row == Some(true)),
            Edit::SetQueryResult(result) => {
                // As when it pastes, Excel asks no rule.
                let options = EditOptions {
                    ignores_validation: true,
                    ..self.options.clone()
                };
                self.with_options(&options).set_query_result(&result)
            }
        }
    }

    fn clear_parts(
        &mut self,
        address: &A1Reference,
        parts: Option<&ClearedParts>,
    ) -> Result<(), Refusal> {
        let clears = |part| parts.is_some_and(|all| all.has(part));
        let mut is_all_there = true;
        if clears(ClearedPart::Styles) {
            is_all_there &= self.add_style(address, None)?;
            is_all_there &= !self.clear_objects_of_format(address)?;
        }
        let clears_content = parts.is_none() || clears(ClearedPart::Content);
        if clears_content {
            is_all_there &= self.add_clear(address)?;
        }
        // The content takes them along.
        if clears(ClearedPart::Links) && !clears_content {
            is_all_there &= !self.clear_objects(address, ObjectType::Link)?;
        }
        if clears(ClearedPart::Notes) {
            is_all_there &= !self.clear_notes(address)?;
        }
        if clears(ClearedPart::ValidationRules) {
            is_all_there &= !self.clear_objects(address, ObjectType::ValidationRule)?;
        }

        self.report_unchanged(address, is_all_there);
        Ok(())
    }

    fn add_write(&mut self, address: &A1Reference, values: CellInputs) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let mut is_all_there = true;

        match values {
            CellInputs::Nothing => {
                let message = format!("There are no values for {address}.");
                self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
                return Ok(());
            }
            CellInputs::One(value) => {
                for &named in address.areas() {
                    let target = Target {
                        sheet: &sheet,
                        area: self.used_part(&sheet, named, sheet.stored),
                    };
                    is_all_there &= self.write_one(&target, &value)?;
                }
            }
            CellInputs::Block(block) => {
                let target = Target {
                    sheet: &sheet,
                    area: area_for_block(address, block.size())?,
                };
                is_all_there = self.write_block(&target, block, None, None)?;
            }
            CellInputs::Unread(texts) => {
                let target = Target {
                    sheet: &sheet,
                    area: area_for_block(address, texts.block.size())?,
                };
                let (block, styles) = self.read_texts(&target, &texts, None)?;
                let formats = styles.as_ref().map(StylesByPlace::new);
                is_all_there = self.write_block(&target, block, None, formats.as_ref())?;
            }
        }

        self.report_entries(&sheet);
        self.report_unchanged(address, is_all_there);
        Ok(())
    }

    /// The reader has checked that the values and the styles have one size.
    fn write_styled(
        &mut self,
        address: &A1Reference,
        values: Option<CellInputs>,
        styles: &CellStyles,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let target = Target {
            sheet: &sheet,
            area: area_for_block(address, styles.size())?,
        };
        let added = self.workbook.add_styles(&styles.styles);
        let numbers = added.map_err(|reason| no_answer(EditAction::SetCellStyle, reason))?;
        let of_cells = styles.places().map(|place| numbers.get(place?).copied());
        let found = StyleRuns::new(target.area, of_cells);
        let runs = found.ok_or_else(|| fault("the styles of written cells"))?;
        let by_place = StylesByPlace::new(&runs);

        let action = EditAction::WriteCells;
        let new = self.new_styles(&target, action, CopiedStyles::Whole, &by_place);
        let is_all_there = match values {
            Some(CellInputs::Block(block)) => self.write_block(&target, block, new, None)?,
            Some(CellInputs::Unread(texts)) => {
                let brought = BroughtStyles {
                    styles: &runs,
                    is_written: new.is_some(),
                };
                let (block, styles) = self.read_texts(&target, &texts, Some(brought))?;
                let formats = styles.as_ref().map(StylesByPlace::new);
                match (new, &styles) {
                    (Some(given), Some(shown)) => {
                        // An entry's format goes before the General that came along.
                        let both = shown.styles().zip(runs.styles());
                        let merged = both.map(|(entry, own)| entry.or(own));
                        let all = StyleRuns::new(target.area, merged)
                            .ok_or_else(|| fault("the styles of read texts"))?;
                        let all_by_place = StylesByPlace::new(&all);
                        self.write_block(&target, block, Some(given.with(&all_by_place)), None)?
                    }
                    _ => self.write_block(&target, block, new, formats.as_ref())?,
                }
            }
            Some(CellInputs::One(_) | CellInputs::Nothing) | None => {
                self.check_size(&target)?;
                self.give_styles(&target, new)?
            }
        };

        self.report_entries(&sheet);
        self.report_unchanged(address, is_all_there);
        Ok(())
    }

    /// Returns whether the cells are blank already.
    pub(super) fn add_clear(&mut self, address: &A1Reference) -> Result<bool, Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let mut is_all_there = true;
        let mut pieces = Vec::new();

        for area in address.areas() {
            if let Some(inside) = sheet.whole.intersection(*area) {
                let open = self.open_cells(&sheet, inside, NewContent::Cleared);
                is_all_there &= is_whole(&open, inside);
                pieces.extend(open);
            }
        }

        // As in Excel: a link goes with the content, and its look stays.
        let open: Vec<_> = pieces.iter().map(AskedCells::Content).collect();
        is_all_there &= !self.take_cells(&open, ObjectType::Link, |_, _| true)?;

        // Behind the stored cells there is no content.
        let stored = pieces.into_iter();
        let filled = stored
            .filter_map(|cells| cells.inside(sheet.stored))
            .collect();
        let clearable = ClearableCells::ask(filled, self.workbook)
            .map_err(|cells| Box::new(fixed_problem(cells, &sheet)))?;
        for cells in clearable {
            is_all_there &= self.clear(&sheet, cells)?;
        }

        Ok(is_all_there)
    }

    /// Returns whether there was one.
    fn clear_notes(&mut self, address: &A1Reference) -> Result<bool, Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let place = ObjectPlace::on_sheet(sheet.clone());

        Ok(self.remove_notes(&sheet, &place, address.areas()))
    }

    /// Returns whether one was on these cells.
    fn clear_objects(
        &mut self,
        address: &A1Reference,
        object_type: ObjectType,
    ) -> Result<bool, Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let mut pieces = Vec::new();
        // Objects can be on cells that the sheet doesn't store.
        for area in address.areas() {
            if let Some(inside) = sheet.whole.intersection(*area) {
                let target = Target {
                    sheet: &sheet,
                    area: inside,
                };
                pieces.extend(self.ask_locks(&target).open());
            }
        }

        let open: Vec<_> = pieces.iter().map(AskedCells::Content).collect();
        self.take_cells(&open, object_type, |_, _| true)
    }

    /// Returns whether one was on these cells. What closes them is reported with their styles.
    /// Recorded in Excel with real keys: who may format the cells also takes merged ones apart.
    /// Their content stays in the first cell.
    fn clear_objects_of_format(&mut self, address: &A1Reference) -> Result<bool, Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let asked = &Asked::for_edit(&self.options.permissions);
        let mut pieces = Vec::new();
        for area in address.areas() {
            if let Some(inside) = sheet.whole.intersection(*area) {
                let target = Target {
                    sheet: &sheet,
                    area: inside,
                };
                let wish = FormatWish::Clear;
                let (open, _) = RestylableCells::ask(&target, self.workbook, asked, wish);
                pieces.extend(open);
            }
        }

        let open: Vec<_> = pieces.iter().map(AskedCells::Format).collect();
        let mut has_taken = false;
        for object_type in [ObjectType::ConditionalFormat, ObjectType::Merge] {
            has_taken |= self.take_cells(&open, object_type, |_, _| true)?;
        }
        Ok(has_taken)
    }

    /// Excel says nothing about them. Only cells that this edit writes are named.
    fn report_entries(&mut self, sheet: &EditedSheet) {
        if self.list.noted.is_empty() || self.list.is_refused {
            return;
        }

        let noted = std::mem::take(&mut self.list.noted);
        for note in [EntryNote::LostDigits, EntryNote::LikeASum] {
            let of_note = noted.iter().filter(|(_, own)| *own == note);
            let same = joined_down_columns(of_note.map(|(area, _)| *area).collect());
            let written = self
                .list
                .written_cells
                .iter()
                .skip(self.list.written_before);
            let areas = written.flat_map(|cells| cells.areas());
            let named = areas.flat_map(|&area| parts_inside(&same, area)).collect();
            if let Some(problem) = entry_problem(note, sheet, &joined_down_columns(named)) {
                self.report(problem);
            }
        }
    }

    pub(super) fn report_unchanged(&mut self, address: &A1Reference, is_all_there: bool) {
        if is_all_there {
            let message = format!("{address} already holds this.");
            self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
        }
    }

    fn add_typed(&mut self, address: &A1Reference, text: &str) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let written_at = address.areas().first().map(|area| area.first());
        let mut is_all_there = true;
        let mut is_all_covered = !text.is_empty();

        for &named in address.areas() {
            let target = Target {
                sheet: &sheet,
                area: self.used_part(&sheet, named, sheet.stored),
            };
            let shown = self.by_merges(&target, Brought::Typed)?.shown;
            is_all_covered &= shown.is_empty();
            is_all_there &= self.type_into(&target, &shown, text, written_at)?;
        }

        if is_all_covered {
            self.report_all_covered(&sheet, address);
        }
        self.report_entries(&sheet);
        self.report_unchanged(address, is_all_there);
        Ok(())
    }

    /// As [`Self::write_one`]. `shown` are the cells of the target that no merge covers.
    fn type_into(
        &mut self,
        target: &Target<'_>,
        shown: &[Area],
        text: &str,
        written_at: Option<CellPos>,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let typed = self.typed_cells(target, target.area, text)?;
        let written_first = written_at.unwrap_or_else(|| target.area.first());
        for cells in &typed {
            self.check_formula(target, &cells.input, written_first)?;
        }
        let noted = typed
            .iter()
            .filter_map(|cells| Some((cells.area, cells.note?)));
        self.list.noted.extend(noted);
        let value_at = |at: CellPos| {
            // They go down each column, one after the other.
            let is_before = |cells: &TypedCells| {
                let last = cells.area.last();
                (last.col, last.row) < (at.col, at.row)
            };
            let cells = typed.get(typed.partition_point(is_before))?;
            Some(cells.input.borrowed())
        };
        let pieces = self.open_parts(target.sheet, shown, NewContent::Values(&value_at));
        let mut is_all_there = is_whole(&pieces, target.area);
        for writable in self.writable(target, pieces)? {
            for cells in self.typed_cells(target, writable.open().area(), text)? {
                let block = self.filled(target, cells.area, &cells.input, written_first)?;
                let part = allowed(writable.part(cells.area), &target.reference(cells.area))?;
                let is_there = self.keep_write(target, part, block)?;
                is_all_there &= is_there && cells.style.is_none();

                let format = cells
                    .style
                    .map(|number| StyleRuns::uniform(cells.area, number));
                self.keep_format(target, &writable, format, is_there)?;
            }
        }

        Ok(is_all_there)
    }

    /// Before the locks and the rules are asked, which have to see the values.
    fn read_texts(
        &mut self,
        target: &Target<'_>,
        texts: &UnreadTexts,
        brought: Option<BroughtStyles<'_>>,
    ) -> Result<(CellBlock, Option<StyleRuns>), Refusal> {
        self.check_size(target)?;
        let cells = target.sheet_area(target.area);
        let read = self.workbook.read_texts(&cells, texts, brought);
        let ReadTexts {
            block,
            styles,
            noted,
        } = read.map_err(|reason| {
            let action = EditAction::WriteCells;
            let problem = no_typing_problem(action, reason, target.reference(target.area));
            Box::new(problem)
        })?;
        self.list.noted.extend(noted);
        Ok((block, styles))
    }

    /// The format that a typed text brings. Its cells are named once: with the text, or
    /// here when that was there already.
    fn keep_format(
        &mut self,
        target: &Target<'_>,
        writable: &WritableCells,
        format: Option<StyleRuns>,
        is_text_there: bool,
    ) -> Result<(), Refusal> {
        let Some(styles) = format else {
            return Ok(());
        };

        let reference = target.reference(styles.area());
        let restyled = allowed(writable.restyle_along(styles), &reference)?;
        self.list.changes.push(restyled);
        if is_text_there {
            self.list.written_cells.push(reference);
        }
        Ok(())
    }

    fn typed_cells(
        &self,
        target: &Target<'_>,
        area: Area,
        text: &str,
    ) -> Result<Vec<TypedCells>, Refusal> {
        let typed = self
            .workbook
            .typed_cells(&target.sheet_area(area), text)
            .map_err(|reason| {
                no_typing_problem(EditAction::EnterText, reason, target.reference(area))
            })?;

        match typed.iter().find_map(|cells| cells.input.fault()) {
            None => Ok(typed),
            Some(fault) => {
                let problem = Problem::new(ProblemCode::InvalidEdit, format!("The text {fault}."));
                Err(Box::new(problem.at(target.reference(target.area))))
            }
        }
    }

    /// Nobody asks a validation rule about a style. Without one, the cells lose theirs.
    /// Returns whether every cell has the style already.
    fn add_style(
        &mut self,
        address: &A1Reference,
        change: Option<&Style>,
    ) -> Result<bool, Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let mut is_all_there = true;
        let wish = change.map_or(FormatWish::Clear, FormatWish::Change);

        for &area in address.areas() {
            let used = without_unused_lines(area, sheet.stored);
            for unused in unused_parts(&sheet, area, used) {
                let asked = &Asked::for_edit(&self.options.permissions);
                let (_, problems) = RestylableCells::ask(&unused, self.workbook, asked, wish);
                self.refuse(problems);
            }
            let target = Target {
                sheet: &sheet,
                area: used,
            };
            is_all_there &= self.restyle(&target, change)?;
        }

        Ok(is_all_there)
    }

    /// Returns whether every cell has the style already.
    fn restyle(&mut self, target: &Target<'_>, change: Option<&Style>) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let asked = &Asked::for_edit(&self.options.permissions);
        let wish = change.map_or(FormatWish::Clear, FormatWish::Change);
        let (pieces, problems) = RestylableCells::ask(target, self.workbook, asked, wish);
        self.refuse(problems);
        let mut is_all_there =
            matches!(pieces.as_slice(), [whole] if whole.cells().area == target.area);
        for open in pieces {
            self.check_loaded(target, open.cells())?;
            let styles = self
                .workbook
                .styles_after(open.cells(), change)
                .map_err(|reason| no_answer(EditAction::SetCellStyle, reason))?;
            if styles.changes_nothing() {
                continue;
            }

            is_all_there = false;
            let reference = target.reference(open.cells().area);
            self.keep(allowed(open.restyle(styles), &reference)?, reference);
        }

        Ok(is_all_there)
    }

    /// Returns whether the cells are blank already.
    fn clear(&mut self, sheet: &EditedSheet, cells: ClearableCells) -> Result<bool, Refusal> {
        let open = cells.open();
        let target = Target {
            sheet,
            area: open.area(),
        };
        self.check_loaded(&target, open.cells())?;

        let is_there = self.workbook.first_content(open.cells()).is_none();
        if !is_there {
            self.keep(cells.clear(), target.reference(target.area));
        }

        Ok(is_there)
    }

    pub(super) fn check_loaded(
        &self,
        target: &Target<'_>,
        cells: &SheetArea,
    ) -> Result<(), Refusal> {
        match self.workbook.cells_not_loaded(cells) {
            None => Ok(()),
            Some(unknown) => Err(Box::new(not_loaded_problem(target.reference(unknown)))),
        }
    }

    /// Returns whether the cells hold the value already.
    pub(super) fn write_one(
        &mut self,
        target: &Target<'_>,
        value: &CellInput<'static>,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        self.check_formula(target, value, target.area.first())?;
        let value_at = |_| Some(value.borrowed());
        let content = NewContent::Values(&value_at);
        let shown = self.by_merges(target, Brought::Values(content))?.shown;
        let pieces = self.open_parts(target.sheet, &shown, content);
        let mut is_all_there = is_whole(&pieces, target.area);

        for writable in self.writable(target, pieces)? {
            let area = writable.open().area();
            let block = self.filled(target, area, value, target.area.first())?;
            is_all_there &= self.keep_write(target, writable, block)?;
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
        written_at: CellPos,
    ) -> Result<CellBlock, Refusal> {
        let mut block = new_block(piece)?;
        let CellInput::Formula(text) = value else {
            let shared = value.source(&mut block).map_err(no_block)?;
            for at in cells_of(piece) {
                set(&mut block, piece, at, shared)?;
            }
            return Ok(block.finish());
        };

        // Each cell has a formula of its own, and those that read the same share the text.
        let mut shared = None;
        for at in cells_of(piece) {
            let sheet_id = &target.sheet.sheet_id;
            let moved = self.workbook.formula_at(sheet_id, text, written_at, at);
            let is_same = moved == *text;
            let known = shared.filter(|_| is_same);
            let text_id = match known {
                Some(id) => id,
                None => block.add_text(&moved).map_err(no_block)?,
            };
            if is_same {
                shared = Some(text_id);
            } else {
                self.count_formula_bytes(target, moved.len())?;
            }

            let source = plain_formula(&mut block, text_id).map_err(no_block)?;
            set(&mut block, piece, at, source)?;
        }

        Ok(block.finish())
    }

    /// As [`Self::write_one`].
    fn write_block(
        &mut self,
        target: &Target<'_>,
        block: CellBlock,
        styles: Option<NewStyles<'_>>,
        formats_of_texts: Option<&StylesByPlace<'_>>,
    ) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let value_at = |at| cell_of(&block, target.area, at).and_then(CellInput::from_block);
        let has_formulas = |content: BlockContent<'_>| content.formula_count() > 0;
        if block.content().is_some_and(has_formulas) {
            let values = cells_of(target.area).filter_map(|at| Some((at, value_at(at)?)));
            for (at, value) in values {
                self.check_formula(target, &value, at)?;
            }
        }
        let content = NewContent::Values(&value_at);
        let brought = match styles {
            None => Brought::Values(content),
            Some(_) if target.area.first() == target.area.last() => Brought::OneCell,
            Some(_) => Brought::Cells,
        };
        let cells = self.by_merges(target, brought)?;
        let open = self.open_parts(target.sheet, &cells.shown, content);
        for &area in &cells.covered {
            self.give_styles_under_merge(&Target { area, ..*target }, styles)?;
        }
        let mut pieces = self.writable(target, open)?;
        if let Some(whole) = pieces.pop_if(|piece| piece.open().area() == target.area) {
            return self.keep_block(target, whole, block, styles, formats_of_texts);
        }

        for piece in pieces {
            let own = piece.open().area();
            let places: Vec<_> = cells_of(own).map(|at| offset_in(target.area, at)).collect();
            let part = block
                .selected(size_of(own), &places, &mut |_, text| text.to_owned())
                .map_err(no_block)?;
            self.keep_block(target, piece, part, styles, formats_of_texts)?;
        }

        Ok(false)
    }

    /// As [`Self::write_block`], for cells that nothing closes.
    fn keep_block(
        &mut self,
        target: &Target<'_>,
        writable: WritableCells,
        block: CellBlock,
        styles: Option<NewStyles<'_>>,
        formats_of_texts: Option<&StylesByPlace<'_>>,
    ) -> Result<bool, Refusal> {
        let area = writable.open().area();
        let of_part = formats_of_texts.and_then(|formats| formats.part(area));
        let Some(formats) = of_part.filter(|own| !own.changes_nothing()) else {
            return self.keep_cells(target, writable, block, styles);
        };

        let same_cells = allowed(writable.part(area), &target.reference(area))?;
        let is_there = self.keep_cells(target, writable, block, styles)?;
        self.keep_format(target, &same_cells, Some(formats.into_owned()), is_there)?;
        Ok(false)
    }

    pub(super) fn check_size(&mut self, target: &Target<'_>) -> Result<(), Refusal> {
        check_inside(target)?;
        let size = size_of(target.area);
        self.list.written_cell_count += u64::from(size.rows.get()) * u64::from(size.columns.get());
        if self.list.written_cell_count > u64::from(CELLS_MAX) {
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

    /// Asked before the locks: a broken formula is refused also where only a part of the
    /// cells takes it.
    fn check_formula(
        &self,
        target: &Target<'_>,
        value: &CellInput<'_>,
        at: CellPos,
    ) -> Result<(), Refusal> {
        let CellInput::Formula(text) = value else {
            return Ok(());
        };
        match self.workbook.formula_fault(text) {
            None => Ok(()),
            Some(message) => Err(broken_formula(message, target, at)),
        }
    }

    /// As [`Self::open_cells`], for the parts that no merge covers.
    fn open_parts(
        &mut self,
        sheet: &EditedSheet,
        parts: &[Area],
        content: NewContent<'_>,
    ) -> Vec<OpenCells> {
        let mut open = Vec::new();
        for &area in parts {
            open.extend(self.open_cells(sheet, area, content));
        }
        open
    }

    /// The parts of the area that take the new content. Reports the others, which
    /// refuse the list unless the caller wants to skip them.
    fn open_cells(
        &mut self,
        sheet: &EditedSheet,
        area: Area,
        content: NewContent<'_>,
    ) -> Vec<OpenCells> {
        let target = Target { sheet, area };
        let mut judged = self.ask_locks(&target);

        // Nobody wants to hear about a value that isn't written anyway.
        let open = judged.open();
        let rules = self.active_rules(&sheet.sheet_id, &[area]);
        if rules.is_empty() {
            return open;
        }

        let open_areas = areas_of(&open);
        let mut has_failed = false;
        for active in rules.iter().filter_map(ActiveRule::new) {
            let places =
                failing_cells(self.workbook, &sheet.sheet_id, active, &open_areas, content);
            let formulas = self.workbook.formula_references();
            let problems = value_problems(active, &target, &places, content, formulas);
            match active.rule.alert.style {
                AlertStyle::Stop => {
                    has_failed |= !places.is_empty();
                    judged.close(places.iter().map(|place| place.area));
                    self.refuse(problems);
                }
                AlertStyle::Warning | AlertStyle::Information => {
                    self.report_all(problems);
                }
            }
        }

        if has_failed {
            judged.open()
        } else {
            open
        }
    }

    /// As [`without_unused_lines`]. Locks are asked about the whole lines: a closed cell can
    /// be blank, and how many cells the sheet stores must not change the answer.
    fn used_part(&mut self, sheet: &EditedSheet, named: Area, stored: Area) -> Area {
        let used = without_unused_lines(named, stored);
        for unused in unused_parts(sheet, named, used) {
            self.ask_locks(&unused);
        }

        used
    }

    /// Reports the cells that protected ranges close.
    pub(super) fn ask_locks(&mut self, target: &Target<'_>) -> JudgedCells {
        let asked = &Asked::for_edit(&self.options.permissions);
        let (judged, problems) = JudgedCells::ask(target, self.workbook, asked);
        self.refuse(problems);
        judged
    }

    /// For cells that stay as they are. What is left out doesn't stop the rest.
    pub(super) fn refuse(&mut self, problems: Vec<Problem>) {
        let is_skipping = self.options.on_refused_cell == OnRefusedCell::Skip;
        self.list.is_refused |= !problems.is_empty() && !is_skipping;

        self.report_all(if is_skipping {
            problems.into_iter().map(Problem::as_warning).collect()
        } else {
            problems
        });
    }

    pub(super) fn writable(
        &self,
        target: &Target<'_>,
        pieces: Vec<OpenCells>,
    ) -> Result<Vec<WritableCells>, Refusal> {
        WritableCells::ask(pieces, self.workbook)
            .map_err(|cells| Box::new(fixed_problem(cells, target.sheet)))
    }

    /// Leaves out a write that would change nothing, and returns whether it did.
    fn keep_write(
        &mut self,
        target: &Target<'_>,
        writable: WritableCells,
        block: CellBlock,
    ) -> Result<bool, Refusal> {
        let open = writable.open();
        let is_there = self.workbook.holds(open.cells(), &block);
        if !is_there {
            let reference = target.reference(open.area());
            self.keep(allowed(writable.write(block), &reference)?, reference);
        }

        Ok(is_there)
    }

    fn keep(&mut self, change: AllowedChange, reference: A1Reference) {
        self.list.changes.push(change);
        self.list.written_cells.push(reference);
    }
}

/// Takes areas of one column each, which can overlap where an address names a cell twice.
/// Returns each cell once, down one column after the other.
fn joined_down_columns(mut areas: Vec<Area>) -> Vec<Area> {
    areas.sort_unstable_by_key(|own| (own.first().col, own.first().row));
    let mut joined: Vec<Area> = Vec::with_capacity(areas.len());
    for area in areas {
        let above = joined.last_mut().filter(|last| {
            let end = last.last();
            end.col == area.first().col && area.first().row.index() <= end.row.index() + 1
        });
        match above {
            Some(last) => *last = Area::new(last.first(), last.last().max(area.last())),
            None => joined.push(area),
        }
    }

    joined
}

/// The parts of `areas` in `whole`. Each of them is in one column, and they go down each column
/// one after the other.
fn parts_inside(areas: &[Area], whole: Area) -> impl Iterator<Item = Area> + '_ {
    let (first, last) = (whole.first(), whole.last());
    (first.col.index()..=last.col.index()).flat_map(move |column| {
        let from = areas.partition_point(|own| {
            let end = own.last();
            (end.col.index(), end.row) < (column, first.row)
        });
        areas
            .iter()
            .skip(from)
            .take_while(move |own| own.first().col.index() == column && own.first().row <= last.row)
            .filter_map(move |own| own.intersection(whole))
    })
}

/// `None` reaches beyond the open cells.
pub(super) fn allowed<T>(part: Option<T>, reference: &A1Reference) -> Result<T, Refusal> {
    part.ok_or_else(|| {
        let message = format!("The edit reaches from {reference} into locked cells.");
        Box::new(Problem::new(ProblemCode::Protected, message).at(reference.clone()))
    })
}

fn validation_rule(object: &DocumentObject) -> Option<&ValidationRule> {
    if let OnDemandObject::ValidationRule(rule) = object.on_demand()? {
        Some(rule)
    } else {
        None
    }
}

fn areas_of(pieces: &[OpenCells]) -> Vec<Area> {
    pieces.iter().map(OpenCells::area).collect()
}

fn broken_formula(message: String, target: &Target<'_>, at: CellPos) -> Refusal {
    let problem = Problem::new(ProblemCode::FormulaSyntax, message)
        .with_hint("Correct the formula, or write it as {\"text\": …}.")
        .at(target.reference(Area::new(at, at)));
    Box::new(problem)
}

fn is_whole(pieces: &[OpenCells], area: Area) -> bool {
    matches!(pieces, [open] if open.area() == area)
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

/// Whole columns and rows end with the last line that the sheet stores: `B:B` with its last
/// row. A smaller area stays as it is, also where it goes past the stored cells.
#[must_use]
pub fn without_unused_lines(area: Area, stored: Area) -> Area {
    let used = [Axis::Row, Axis::Column].into_iter().filter_map(|axis| {
        let lines = area.lines(axis);
        let is_whole = lines.count() == axis.length();
        is_whole.then(|| stored.lines(axis))
    });

    used.fold(area, Area::with_lines)
}

/// The cells of `named` outside of `used`, as far as the sheet can have them.
fn unused_parts(sheet: &EditedSheet, named: Area, used: Area) -> Vec<Target<'_>> {
    let inside = named.intersection(sheet.whole).into_iter();
    inside
        .flat_map(|area| area.without(used))
        .map(|area| Target { sheet, area })
        .collect()
}

fn check_inside(target: &Target<'_>) -> Result<(), Refusal> {
    let all = target.sheet.whole;
    if all.covers(target.area) {
        return Ok(());
    }

    let reference = target.reference(target.area);
    let last_cell = A1Reference::new(None, Area::new(all.last(), all.last()));
    let message =
        format!("{reference} goes past the end of the sheet, whose last cell is {last_cell}.");
    let problem = Problem::new(ProblemCode::OutsideSheet, message);
    Err(Box::new(problem.at(reference)))
}

/// The cell that goes to `at` when the block goes to `area`.
pub(super) fn cell_of(block: &CellBlock, area: Area, at: CellPos) -> Option<BlockCell<'_>> {
    block.content()?.cell(offset_in(area, at))
}

fn new_block(area: Area) -> Result<CellBlockBuilder, Refusal> {
    CellBlockBuilder::new(size_of(area), BlockParts::Content).map_err(no_block)
}

fn set(
    block: &mut CellBlockBuilder,
    area: Area,
    at: CellPos,
    source: CellSource,
) -> Result<(), Refusal> {
    block
        .set_content(offset_in(area, at), source)
        .map_err(no_block)
}

pub(super) fn check_no_cell_twice(address: &A1Reference) -> Result<(), Refusal> {
    let areas = address.areas();
    let overlaps_earlier = |(index, area): (usize, &Area)| {
        let mut earlier = areas[..index].iter();
        earlier.any(|other| other.intersects(*area))
    };
    if areas.iter().enumerate().any(overlaps_earlier) {
        return Err(invalid(
            format!("The areas of {address} overlap."),
            "Name each cell once.",
            address,
        ));
    }

    Ok(())
}

pub(super) fn invalid(message: String, hint: &str, place: &A1Reference) -> Refusal {
    let problem = Problem::new(ProblemCode::InvalidEdit, message);
    Box::new(problem.with_hint(hint).at(place.clone()))
}

pub(super) fn not_possible(action: EditAction) -> Refusal {
    Box::new(not_possible_problem(action))
}

pub(super) fn no_answer(action: EditAction, reason: ChangeRefusal) -> Refusal {
    Box::new(no_answer_problem(action, reason))
}

/// A mistake of our own in a plan.
fn fault(subject: &'static str) -> Refusal {
    Box::new(change_problem(ChangeRefusal::Fault(subject)))
}

pub(super) fn no_block(error: BlockError) -> Refusal {
    Box::new(change_problem(error.into()))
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
