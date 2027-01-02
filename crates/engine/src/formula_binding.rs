//! Reads the formulas of a file that wait as text in the store. That needs every sheet, name and
//! table of the workbook, and the store itself doesn't need it to show cells.

use std::borrow::Cow;

use sheetwrite_document::{FileProblems, Problem, ProblemCode};

use crate::formula_rewrite::translate_formula;
use crate::formula_xlsx::{with_intersections, with_rows_of_columns};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{
    Calculation, FirstOfGroup, ReadCell, Source, UnreadFormula, WaitingSheet,
};
use crate::store::names::{NamesByValues, NamesOnSheet};
use crate::store::CellStore;
use crate::types::{cell_position, AbsCellKey, CellKey, FormulaEntry};

impl CellStore {
    /// Reads all formulas that wait, and calculates. Does nothing when none waits.
    pub fn bind_formulas(&mut self) {
        self.bind_some(usize::MAX);
    }

    /// Reads at most `count` of the formulas that wait, and returns whether others still do.
    /// Nothing is calculated before all of them are read.
    pub fn bind_some(&mut self, count: usize) -> bool {
        if !self.has_unread_formulas() {
            return false;
        }

        let has_more = self.load_waiting_formulas(count);
        if !has_more {
            self.begin_page_load();
            self.commit_sources();
        }
        has_more
    }

    /// The formulas of the file that can't be read here, sheet by sheet. It reads those that wait.
    pub fn formula_problems(&mut self) -> Vec<Problem> {
        self.bind_formulas();
        let found = self.waiting_formulas.iter();
        let lists = found.flat_map(|waiting| {
            let of_sheets = waiting.problems.iter().map(|(_, problems)| problems);
            std::iter::once(&waiting.problems_of_names).chain(of_sheets)
        });
        lists
            .flat_map(|problems| problems.as_slice().iter().cloned())
            .collect()
    }

    /// As [`Self::bind_some`], without the calculation: the caller's own load does that.
    pub(crate) fn load_waiting_formulas(&mut self, count: usize) -> bool {
        let Some(mut waiting) = self.waiting_formulas.take() else {
            return false;
        };
        if std::mem::take(&mut waiting.has_unread_names) {
            waiting.problems_of_names = self.read_names_of_opened_document();
        }
        let names = waiting
            .names
            .take()
            .unwrap_or_else(|| self.names_by_values());

        let mut left = count;
        while left > 0 && !waiting.sheets.is_empty() {
            let sheet = waiting.sheets[0].sheet;
            let mut problems = waiting
                .take_problems(sheet)
                .unwrap_or_else(|| FileProblems::on_sheet(&self.tabs.names()[sheet]));
            let first = &mut waiting.sheets[0];
            let (read, read_count) = first.read_some(self, &names, left, &mut problems);
            let is_done = first.is_read();
            if !problems.as_slice().is_empty() {
                waiting.problems.push((sheet, problems));
            }

            left -= read_count;
            self.fill_formula_cells(sheet, read);
            if is_done {
                waiting.sheets.pop_front();
            }
        }

        let has_more = !waiting.sheets.is_empty();
        if has_more {
            waiting.names = Some(names);
        }
        let has_problems =
            !waiting.problems.is_empty() || !waiting.problems_of_names.as_slice().is_empty();
        if has_more || has_problems {
            self.waiting_formulas = Some(waiting);
        }
        has_more
    }
}

impl WaitingSheet {
    fn is_read(&self) -> bool {
        self.read_count == self.formulas.formulas().len()
    }

    /// Returns also how many formulas were read, because one that can't be calculated changes
    /// nothing.
    fn read_some(
        &mut self,
        store: &CellStore,
        names: &NamesByValues,
        count: usize,
        problems: &mut FileProblems,
    ) -> (Vec<(CellKey, ReadCell)>, usize) {
        let first = self.read_count;
        let end = self
            .formulas
            .formulas()
            .len()
            .min(first.saturating_add(count));
        let mut read = Vec::with_capacity(end - first);
        for place in first..end {
            let formula = self.formulas.formulas()[place];
            if formula.is_removed {
                continue;
            }

            if let Some(found) = self.read_formula(formula, store, names, problems) {
                read.push((formula.at, found));
            }
        }

        self.read_count = end;
        (read, end - first)
    }

    /// `None` leaves the saved result as a plain value, or the cell blank.
    fn read_formula(
        &mut self,
        UnreadFormula { at, source, .. }: UnreadFormula,
        store: &CellStore,
        names: &NamesByValues,
        problems: &mut FileProblems,
    ) -> Option<ReadCell> {
        let (text, calculation, entry) = match source {
            Source::Own {
                start,
                length,
                calculation,
                group,
            } => {
                let text = self.formulas.text(start, length);
                let on_sheet = names.on_sheet(self.sheet);
                let (shown, entry) = spell_and_parse(text, calculation, at, store, on_sheet);
                if let Some(number) = group {
                    let first = FirstOfGroup {
                        at,
                        text: shown.clone().into_owned(),
                        calculation,
                        entry: entry.clone(),
                    };
                    self.groups.insert(number, first);
                }
                (shown, calculation, entry)
            }
            Source::Copied { group } => {
                self.read_first_of(group, store, names);
                let first = &self.groups[&group];
                let entry = first.copied_to(store, self.sheet, at);
                if let Some(readable) = entry.as_ref().filter(|parsed| parsed.ast.is_some()) {
                    return Some(ReadCell::Formula(readable.clone()));
                }
                (Cow::Owned(first.text_at(at)), first.calculation, entry)
            }
            Source::Missing => (Cow::Borrowed(""), Calculation::OldStyle, None),
        };

        if entry.as_ref().is_some_and(|parsed| parsed.ast.is_some()) {
            return entry.map(ReadCell::Formula);
        }
        let has_result = store.has_saved_result(self.sheet, at);
        report_unreadable(problems, at, &text, calculation, has_result);
        if has_result {
            return None;
        }

        match entry {
            Some(wrong) => Some(ReadCell::Formula(wrong)),
            None if text.is_empty() => None,
            None => Some(ReadCell::Text(text.into_owned())),
        }
    }

    /// The first cell of a group is read before the others, unless it was taken out.
    fn read_first_of(&mut self, group: u32, store: &CellStore, names: &NamesByValues) {
        if self.groups.contains_key(&group) {
            return;
        }

        let first = self.formulas.first_cell(group);
        let place = first.and_then(|at| self.formulas.place_of(at));
        let found = place.map(|index| self.formulas.formulas()[index]);
        let Some(UnreadFormula {
            at,
            source:
                Source::Own {
                    start,
                    length,
                    calculation,
                    ..
                },
            ..
        }) = found
        else {
            unreachable!("a formula copies only a group whose first cell is there")
        };
        let text = self.formulas.text(start, length);
        let on_sheet = names.on_sheet(self.sheet);
        let (shown, entry) = spell_and_parse(text, calculation, at, store, on_sheet);
        let read = FirstOfGroup {
            at,
            text: shown.into_owned(),
            calculation,
            entry,
        };
        self.groups.insert(group, read);
    }
}

/// `None` for a formula that Sheetwrite can't calculate. Only here are the names and tables of the
/// workbook known, so an old-style formula gets its `@` and `[@Price]` now, in its text too.
pub(crate) fn spell_and_parse<'t>(
    written: &'t str,
    calculation: Calculation,
    at: CellKey,
    store: &CellStore,
    names: NamesOnSheet<'_>,
) -> (Cow<'t, str>, Option<FormulaEntry>) {
    let with_own_names = store.with_own_names_beside_variables(written, names.sheet());
    let mut text = with_own_names.map_or(Cow::Borrowed(written), Cow::Owned);
    match calculation {
        Calculation::Outside => return (text, None),
        Calculation::OldStyle => {
            if let Some(changed) = with_intersections(&text, names) {
                text = Cow::Owned(changed);
            }
            let (row, column) = at;
            let sheet = names.sheet();
            let cell = AbsCellKey { sheet, row, column };
            let has_several_rows = |table: Option<&str>| store.has_several_rows(table, cell);
            if let Some(changed) = with_rows_of_columns(&text, has_several_rows) {
                text = Cow::Owned(changed);
            }
        }
        Calculation::WholeRanges => {}
    }

    let entry = store.parse_formula_entry(&text, names.sheet(), at.0, at.1);
    (text, Some(entry))
}

impl FirstOfGroup {
    const fn distance_to(&self, at: CellKey) -> (i32, i32) {
        (
            at.0.cast_signed() - self.at.0.cast_signed(),
            at.1.cast_signed() - self.at.1.cast_signed(),
        )
    }

    fn text_at(&self, at: CellKey) -> String {
        let (rows, columns) = self.distance_to(at);
        translate_formula(&self.text, rows, columns)
    }

    /// Moves the parsed formula, which costs no parse, or its text where that could differ.
    fn copied_to(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        at: CellKey,
    ) -> Option<FormulaEntry> {
        let entry = self.entry.as_ref()?;
        let (rows, columns) = self.distance_to(at);
        let scope = store.name_scope(sheet);
        let moved = entry.translated(scope, i64::from(rows), i64::from(columns));
        Some(moved.unwrap_or_else(|| {
            let text = translate_formula(&self.text, rows, columns);
            store.parse_formula_entry(&text, sheet, at.0, at.1)
        }))
    }
}

pub(crate) fn more_formulas(count: u32) -> String {
    match count {
        1 => "1 more formula like this was found.".to_owned(),
        _ => format!("{count} more formulas like this were found."),
    }
}

fn report_unreadable(
    problems: &mut FileProblems,
    at: CellKey,
    text: &str,
    calculation: Calculation,
    has_result: bool,
) {
    // A copied formula has no text when the cell that it copies comes too late.
    let formula = if text.is_empty() { "A formula" } else { text };
    let (code, reason) = if calculation == Calculation::Outside {
        let reason = "reads data from outside the workbook";
        (ProblemCode::OutsideFormulaNotLoaded, reason)
    } else {
        (ProblemCode::FormulaNotLoaded, "can't be calculated here")
    };
    let shown = if has_result {
        "The cell keeps the value from the file."
    } else {
        "The cell shows the formula as text."
    };
    let message = format!("{formula} {reason}. {shown}");
    problems.report_own((code, &message), more_formulas, cell_position(at));
}
