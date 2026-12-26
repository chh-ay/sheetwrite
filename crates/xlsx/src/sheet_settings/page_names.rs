use sheetwrite_base::a1_notation::AreaEnd;
use sheetwrite_base::{Area, Axis};
use sheetwrite_document::{
    Areas, FileProblems, Loss, PageSetup, ProblemCode, TitleColumns, TitleRows,
};

use super::FoundSettings;
use crate::defined_names::DefinedName;

const PRINT_AREA: &str = "_xlnm.Print_Area";
const PRINT_TITLES: &str = "_xlnm.Print_Titles";

const UNKNOWN_PAGE_NAME: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "The print area or the print titles can't be read here, for example because they are a formula.",
);

impl FoundSettings {
    /// Excel keeps what a sheet prints, and which lines it repeats on each page, as two names.
    pub(crate) fn read_page_names(
        &mut self,
        names: &[DefinedName],
        sheet: usize,
        problems: &mut FileProblems,
    ) {
        let setup = &mut self.settings.page_setup;
        for name in names.iter().filter(|name| name.sheet == Some(sheet)) {
            let is_read = match name.name.as_str() {
                PRINT_AREA => read_print_area(&name.formula, setup),
                PRINT_TITLES => read_print_titles(&name.formula, setup),
                _ => continue,
            };
            if is_read.is_none() {
                problems.report(UNKNOWN_PAGE_NAME, None);
            }
        }
    }
}

fn read_print_area(formula: &str, setup: &mut PageSetup) -> Option<()> {
    setup.areas = Some(Areas::new(parse_references(formula)?)?);
    Some(())
}

/// Whole rows, whole columns, or one of each.
fn read_print_titles(formula: &str, setup: &mut PageSetup) -> Option<()> {
    let (mut rows, mut columns) = (None, None);
    for area in parse_references(formula)? {
        let (own_rows, own_columns) = (area.lines(Axis::Row), area.lines(Axis::Column));
        if own_columns.is_whole_sheet() && rows.is_none() {
            rows = Some(TitleRows::new(own_rows.first(), own_rows.last())?);
        } else if own_rows.is_whole_sheet() && columns.is_none() {
            columns = Some(TitleColumns::new(own_columns.first(), own_columns.last())?);
        } else {
            return None;
        }
    }

    setup.title_rows = rows;
    setup.title_columns = columns;
    Some(())
}

/// `None` for anything but a list of areas, such as `Sheet1!$A$1:$B$9,'My sheet'!$D:$E`. Excel
/// writes the sheet that has the name before each of them.
fn parse_references(formula: &str) -> Option<Vec<Area>> {
    let mut areas = Vec::new();
    let mut rest = formula;
    loop {
        let after_name = after_sheet_name(rest)?;
        let (area, others) = match after_name.split_once(',') {
            Some((first, others)) => (first, Some(others)),
            None => (after_name, None),
        };

        let (start, end) = area.split_once(':').unwrap_or((area, area));
        areas.push(AreaEnd::read(start)?.area_to(AreaEnd::read(end)?)?);
        match others {
            Some(next) => rest = next,
            None => return Some(areas),
        }
    }
}

/// A quoted name can have commas and `!`, and two quotes stand for one.
fn after_sheet_name(reference: &str) -> Option<&str> {
    let Some(mut quoted) = reference.strip_prefix('\'') else {
        return Some(reference.split_once('!')?.1);
    };

    loop {
        let after_quote = quoted.split_once('\'')?.1;
        match after_quote.strip_prefix('\'') {
            Some(rest_of_name) => quoted = rest_of_name,
            None => return after_quote.strip_prefix('!'),
        }
    }
}
