//! Writes a workbook with its edits and new results. Only the changed cells of the file are written
//! anew, so what this program doesn't know stays in it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Cursor, Write};
use std::path::{Path, PathBuf};

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{A1Reference, BlockCell, Problem, ProblemCode};
use sheetwrite_xlsx::{CellChange, Limits, NewContent, SheetChanges, WorkbookReader, WrittenValue};

use crate::arguments::{FileArguments, SaveArguments};
use crate::calculation::{cell_at, CalculatedFormula, Calculation, ResultKind, Spill};
use crate::cell_content::CellContent;
use crate::formula_text::{formula_in_file, moved_formula, FormulaInFile};
use crate::report::{ExitStatus, Failure};
use crate::workbook_file::{FileSheet, WorkbookFile};

/// Where the workbook goes. It is decided before anything is calculated, so that a wrong name
/// costs no time.
#[derive(Debug)]
pub(crate) struct SaveTarget {
    path: PathBuf,
    is_source: bool,
}

impl SaveTarget {
    /// `None` when nothing is to be saved.
    pub(crate) fn of(
        source: &FileArguments,
        asked: &SaveArguments,
    ) -> Result<Option<Self>, Failure> {
        // The name may be a link. Writing goes to the file behind it.
        let source_path =
            fs::canonicalize(&source.file).map_err(|error| file_failure(&source.file, &error))?;
        if asked.in_place {
            let metadata =
                fs::metadata(&source_path).map_err(|error| file_failure(&source.file, &error))?;
            if metadata.permissions().readonly() {
                let message = format!("{} is marked as read-only.", source.file.display());
                let problem = Problem::new(ProblemCode::FileAccess, message)
                    .with_hint("Save to a new file with --output.");
                return Err(Failure::new(ExitStatus::Refused, vec![problem]));
            }

            return Ok(Some(Self {
                path: source_path,
                is_source: true,
            }));
        }

        let Some(output) = &asked.output else {
            return Ok(None);
        };

        if output.exists() {
            let message = format!("{} exists already.", output.display());
            let problem = Problem::new(ProblemCode::FileExists, message);
            return Err(Failure::new(ExitStatus::Refused, vec![problem]));
        }

        // The file says inside whether it may have macros, and Excel opens none whose name says
        // something else.
        let needed = source_path.extension().unwrap_or_default();
        let chosen = output.extension().unwrap_or_default();
        if !chosen.eq_ignore_ascii_case(needed) {
            let ending = needed.display();
            let message = format!(
                "{} needs the ending .{ending}, as the workbook has.",
                output.display()
            );
            let problem = Problem::new(ProblemCode::FileAccess, message)
                .with_hint("Change the name of the new file.");
            return Err(Failure::new(ExitStatus::WrongArguments, vec![problem]));
        }

        Ok(Some(Self {
            path: output.clone(),
            is_source: false,
        }))
    }

    /// Writes the workbook and gives the path it has now.
    pub(crate) fn save(
        &self,
        workbook: &WorkbookFile,
        calculation: &Calculation<'_>,
    ) -> Result<String, Failure> {
        let bytes = write_workbook(workbook, calculation)?;

        if self.is_source {
            self.replace_source(workbook, &bytes)?;
        } else {
            write_new_file(&self.path, &bytes).map_err(|error| self.failure(&error))?;
        }

        Ok(self.path.display().to_string())
    }

    /// For edits that change nothing: whoever named a new file gets it, as the workbook is. `None`
    /// when the workbook itself was to be written.
    pub(crate) fn save_unchanged(
        &self,
        workbook: &WorkbookFile,
    ) -> Result<Option<String>, Failure> {
        if self.is_source {
            return Ok(None);
        }

        write_new_file(&self.path, &workbook.bytes).map_err(|error| self.failure(&error))?;
        Ok(Some(self.path.display().to_string()))
    }

    /// Writes beside the file and then puts the new one in its place, so that a failure leaves the
    /// old one whole.
    fn replace_source(&self, workbook: &WorkbookFile, bytes: &[u8]) -> Result<(), Failure> {
        let mut name = self.path.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{}.tmp", std::process::id()));
        let beside = self.path.with_file_name(name);

        write_new_file(&beside, bytes).map_err(|error| self.failure(&error))?;
        let result = self.put_in_place(workbook, &beside);
        if result.is_err() {
            // The first failure is the one to report. A file left over harms nothing.
            let _left_over = fs::remove_file(&beside);
        }

        result
    }

    fn put_in_place(&self, workbook: &WorkbookFile, beside: &Path) -> Result<(), Failure> {
        let failure = |error: io::Error| self.failure(&error);
        let metadata = fs::metadata(&self.path).map_err(failure)?;
        fs::set_permissions(beside, metadata.permissions()).map_err(failure)?;

        if fs::read(&self.path).map_err(failure)? != workbook.bytes {
            let message = format!("{} changed while this command ran.", self.path.display());
            let problem = Problem::new(ProblemCode::FileChanged, message);
            return Err(Failure::new(ExitStatus::Refused, vec![problem]));
        }

        fs::rename(beside, &self.path).map_err(failure)
    }

    fn failure(&self, error: &io::Error) -> Failure {
        file_failure(&self.path, error)
    }
}

fn write_new_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    make_new_file(path, |file| {
        file.write_all(bytes)?;
        file.sync_all()
    })
}

/// Leaves no file behind when it can't be filled, on a full disk for example.
fn make_new_file(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let mut options = OpenOptions::new();
    let opened = options.write(true).create_new(true).open(path);
    // The file is closed before it is removed, because Windows removes no open one.
    let filled = opened.map(|mut file| fill(&mut file))?;
    let Err(error) = filled else {
        return Ok(());
    };

    match fs::remove_file(path) {
        Ok(()) => Err(error),
        Err(left_over) => Err(io::Error::new(
            error.kind(),
            format!("{error}. An incomplete file is left there: {left_over}"),
        )),
    }
}

fn file_failure(path: &Path, error: &io::Error) -> Failure {
    let message = format!("{}: {error}", path.display());
    let problem = Problem::new(ProblemCode::FileAccess, message);
    Failure::new(ExitStatus::FileFailed, vec![problem])
}

fn write_workbook(
    workbook: &WorkbookFile,
    calculation: &Calculation<'_>,
) -> Result<Vec<u8>, Failure> {
    let mut written_formulas = Vec::with_capacity(workbook.sheets.len());
    for sheet in &workbook.sheets {
        written_formulas.push(formulas_in_file(sheet)?);
    }

    let mut cells: Vec<Vec<CellChange<'_>>> = Vec::with_capacity(workbook.sheets.len());
    for (sheet_index, formulas) in written_formulas.iter().enumerate() {
        cells.push(changes_of(workbook, calculation, sheet_index, formulas));
    }

    let changes: Vec<SheetChanges<'_>> = cells
        .iter()
        .enumerate()
        .map(|(sheet, changed)| SheetChanges {
            sheet,
            cells: changed,
        })
        .collect();
    let move_in_file = |text: &str, from: CellPos, to: CellPos| {
        let moved = moved_formula(&format!("={text}"), from, to);
        moved.strip_prefix('=').unwrap_or(&moved).to_owned()
    };

    // It was opened once already, with the limits that its reader asked for.
    let no_limits = Limits::NONE;
    WorkbookReader::open(Cursor::new(workbook.bytes.as_slice()), &no_limits)
        .and_then(|mut reader| reader.write_changed(&changes, move_in_file, Vec::new()))
        .map_err(|error| Failure::new(ExitStatus::Refused, vec![error.to_problem()]))
}

type FormulasInFile = BTreeMap<CellPos, String>;

/// The formulas that edits wrote on the sheet, in the spelling of a file.
fn formulas_in_file(sheet: &FileSheet) -> Result<FormulasInFile, Failure> {
    let mut formulas = BTreeMap::new();
    for (at, cell) in sheet.changed_cells() {
        let BlockCell::Formula(formula) = cell else {
            continue;
        };

        let FormulaInFile { text, needs_mark } = formula_in_file(formula.text());
        if needs_mark {
            let message = format!(
                "{} works on whole arrays, and such a formula can't be written into an existing \
                 file yet.",
                formula.text()
            );
            let location = A1Reference::new(Some(&sheet.name), Area::new(at, at));
            let problem = Problem::new(ProblemCode::EditNotSupported, message)
                .at(location)
                .with_hint(
                    "Use a formula with one result, such as SUMPRODUCT, or enter it in Excel.",
                );
            return Err(Failure::new(ExitStatus::Refused, vec![problem]));
        }

        formulas.insert(at, text);
    }

    Ok(formulas)
}

fn changes_of<'a>(
    workbook: &'a WorkbookFile,
    calculation: &'a Calculation<'_>,
    sheet_index: usize,
    formulas: &'a FormulasInFile,
) -> Vec<CellChange<'a>> {
    let Some(sheet) = workbook.sheets.get(sheet_index) else {
        return Vec::new();
    };

    let mut contents: BTreeMap<CellPos, NewContent<'a>> = BTreeMap::new();
    for (at, cell) in sheet.changed_cells() {
        if !matches!(cell, BlockCell::Formula(_)) {
            contents.insert(at, NewContent::Value(typed_value(cell)));
        }
    }

    let SheetFormulas { unreached, reached } = SheetFormulas::of(calculation, sheet_index);
    let spills: BTreeMap<CellPos, &Spill> = calculation
        .spills
        .iter()
        .filter(|spill| spill.sheet_index == sheet_index)
        .filter(|spill| !unreached.contains(&spill.area.first()))
        .map(|spill| (spill.area.first(), spill))
        .collect();
    for spill in spills.values() {
        for (at, result) in &spill.results {
            contents.insert(*at, NewContent::Result(result_value(result)));
        }
    }

    // What a formula of the file no longer fills is blank.
    for filled in &sheet.filled_areas {
        let first = filled.area.first();
        if unreached.contains(&first) {
            continue;
        }

        let alone = Area::new(first, first);
        let area = spills.get(&first).map_or(alone, |spill| spill.area);
        for left in filled.area.without(area) {
            for at in cells_of(left) {
                contents
                    .entry(at)
                    .or_insert(NewContent::Value(WrittenValue::Blank));
            }
        }
    }

    for formula in reached {
        let value = result_value(&formula.calculated);
        let first = formula.at;
        let alone = Area::new(first, first);
        let is_filling = sheet
            .filled_areas
            .iter()
            .any(|filled| filled.area.first() == first);
        let content = if let Some(text) = formulas.get(&first) {
            NewContent::Formula {
                text,
                result: value,
            }
        } else if is_filling {
            let area = spills.get(&first).map_or(alone, |spill| spill.area);
            NewContent::ResultWithArea { value, area }
        } else if matches!(formula.kind, ResultKind::Same | ResultKind::Circular) {
            continue;
        } else {
            NewContent::Result(value)
        };
        contents.insert(first, content);
    }

    contents
        .into_iter()
        .map(|(at, content)| CellChange { at, content })
        .collect()
}

/// The formulas of one sheet.
struct SheetFormulas<'a> {
    /// The cells of those that keep their results.
    unreached: BTreeSet<CellPos>,
    reached: Vec<&'a CalculatedFormula<'a>>,
}

impl<'a> SheetFormulas<'a> {
    fn of(calculation: &'a Calculation<'_>, sheet_index: usize) -> Self {
        let of_sheet = calculation
            .formulas
            .iter()
            .filter(|formula| usize_from_u32(formula.sheet_index) == sheet_index);
        let (unreached, reached): (Vec<_>, Vec<_>) =
            of_sheet.partition(|formula| formula.kind == ResultKind::NotReached);

        Self {
            unreached: unreached.iter().map(|formula| formula.at).collect(),
            reached,
        }
    }
}

fn cells_of(area: Area) -> impl Iterator<Item = CellPos> {
    let (first, last) = (area.first(), area.last());
    let columns = first.col.index()..=last.col.index();
    let rows = first.row.index()..=last.row.index();
    rows.flat_map(move |row| {
        let in_row = columns.clone();
        in_row.filter_map(move |column| cell_at(row, column))
    })
}

const fn typed_value(cell: BlockCell<'_>) -> WrittenValue<'_> {
    match cell {
        BlockCell::Blank | BlockCell::NotLoaded | BlockCell::Formula(_) => WrittenValue::Blank,
        BlockCell::Number(number) => WrittenValue::Number(number),
        BlockCell::Bool(is_true) => WrittenValue::Bool(is_true),
        BlockCell::Error(error) => WrittenValue::Error(error),
        BlockCell::Text(text) => WrittenValue::TypedText(text),
    }
}

fn result_value(result: &CellContent) -> WrittenValue<'_> {
    match result {
        // Excel saves the blank that a formula gives as 0.
        CellContent::Blank => WrittenValue::Number(0.0),
        CellContent::Number(number) => WrittenValue::Number(*number),
        CellContent::Logical(is_true) => WrittenValue::Bool(*is_true),
        CellContent::Text(text) | CellContent::Formula(text) => WrittenValue::ResultText(text),
        CellContent::Error(error) => WrittenValue::Error(*error),
    }
}

#[cfg(test)]
mod tests;
