use std::io::{self, Write};

use serde::Serialize;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_document::address::A1Reference;
use sheetwrite_document::problem::AffectedFormulas;
use sheetwrite_document::problem::Problem;
use sheetwrite_document::problem::ProblemCode;
use sheetwrite_xlsx::workbook::Visibility;

use crate::arguments::InspectArguments;
use crate::cell_content::CellContent;
use crate::report::{counted, write_json_line, ExitStatus, Failure, Outcome, Report};
use crate::workbook_file::{FileSheet, WorkbookFile};

/// A whole sheet of blanks could be asked for, and each cell takes memory.
const SHOWN_CELLS_MAX: usize = 1_000_000;

#[derive(Debug, Serialize)]
struct WorkbookReport {
    file: String,
    sheets: Vec<SheetReport>,
    #[serde(rename = "notRead")]
    not_read: Vec<NotRead>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SheetReport {
    name: String,
    visibility: &'static str,
    /// `null` for an empty sheet.
    used_range: Option<String>,
    cell_count: usize,
    formula_count: usize,
    error_count: usize,
    not_read: Vec<NotRead>,
}

/// The file keeps it. This program doesn't show it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NotRead {
    message: String,
    count: u32,
    can_change_results: bool,
}

#[derive(Debug, Serialize)]
struct CellsReport {
    file: String,
    ranges: Vec<RangeReport>,
}

#[derive(Debug, Serialize)]
struct RangeReport {
    /// What was asked for, without the rows and columns past the last used cell.
    range: String,
    rows: Vec<Vec<CellContent>>,
}

pub(crate) fn run(asked: &InspectArguments) -> Result<Outcome, Failure> {
    let workbook = WorkbookFile::open(&asked.source)?;
    let report: Box<dyn Report> = if asked.ranges.is_empty() {
        Box::new(describe_workbook(workbook))
    } else {
        Box::new(read_cells(workbook, asked)?)
    };

    Ok(Outcome {
        status: ExitStatus::Done,
        report,
        missing_zone: None,
        saved_to: None,
    })
}

fn describe_workbook(workbook: WorkbookFile) -> WorkbookReport {
    WorkbookReport {
        file: workbook.name,
        sheets: workbook.sheets.iter().map(describe_sheet).collect(),
        not_read: workbook.problems.iter().map(NotRead::of).collect(),
    }
}

fn describe_sheet(sheet: &FileSheet) -> SheetReport {
    let filled = sheet.filled_cells();
    let filled_values: Vec<_> = filled
        .filter_map(|cell| CellContent::value_of(cell.value))
        .collect();
    let filled_errors = filled_values.iter().filter(|value| value.is_error());

    SheetReport {
        name: sheet.name.clone(),
        visibility: match sheet.visibility {
            Visibility::Visible => "visible",
            Visibility::Hidden => "hidden",
            Visibility::VeryHidden => "veryHidden",
        },
        used_range: sheet
            .used_area
            .map(|area| A1Reference::new(None, area).to_string()),
        cell_count: sheet.counts.cells + filled_values.len(),
        formula_count: sheet.counts.formulas,
        error_count: sheet.counts.errors + filled_errors.count(),
        not_read: sheet.problems.iter().map(NotRead::of).collect(),
    }
}

impl NotRead {
    fn of(content: &Problem) -> Self {
        Self {
            message: content.message.clone(),
            count: content.count,
            can_change_results: content.code.affected_formulas() != AffectedFormulas::None,
        }
    }
}

fn read_cells(workbook: WorkbookFile, asked: &InspectArguments) -> Result<CellsReport, Failure> {
    let wrong_arguments = |problem| Failure::new(ExitStatus::WrongArguments, vec![problem]);
    let mut ranges = Vec::new();
    let mut shown_count = 0;

    for text in &asked.ranges {
        let FoundRange { sheet, areas } = find_range(&workbook, text).map_err(wrong_arguments)?;
        for area in areas {
            let shown = sheet.used_area.and_then(|used| used.intersection(area));
            shown_count += shown.map_or(0, cell_count);
            if shown_count > SHOWN_CELLS_MAX {
                let message =
                    format!("The ranges have more than {SHOWN_CELLS_MAX} cells together.");
                let problem = Problem::new(ProblemCode::TooManyCells, message);
                return Err(wrong_arguments(problem));
            }

            ranges.push(RangeReport {
                range: A1Reference::new(Some(&sheet.name), shown.unwrap_or(area)).to_string(),
                rows: shown.map_or_else(Vec::new, |part| rows_of(sheet, part, asked.formulas)),
            });
        }
    }

    Ok(CellsReport {
        file: workbook.name,
        ranges,
    })
}

struct FoundRange<'a> {
    sheet: &'a FileSheet,
    areas: Vec<Area>,
}

/// A range without a sheet name is enough in a workbook with one sheet.
fn find_range<'a>(workbook: &'a WorkbookFile, text: &str) -> Result<FoundRange<'a>, Problem> {
    let reference = A1Reference::read(text).map_err(|error| {
        let message = format!("{text}: {error} {}", error.hint());
        Problem::new(ProblemCode::InvalidAddress, message)
    })?;

    let sheet = match (reference.sheet_name(), workbook.sheets.as_slice()) {
        (Some(name), _) => workbook.sheet_named(name)?,
        (None, [only]) => only,
        (None, _) => {
            let message = format!("{text} names no sheet, and the workbook has several.");
            return Err(Problem::new(ProblemCode::InvalidAddress, message));
        }
    };

    Ok(FoundRange {
        sheet,
        areas: reference.areas().to_vec(),
    })
}

fn size_of(area: Area) -> (usize, usize) {
    let count_of = |axis| usize_from_u32(area.lines(axis).count());
    (count_of(Axis::Row), count_of(Axis::Column))
}

fn cell_count(area: Area) -> usize {
    let (row_count, column_count) = size_of(area);
    row_count.saturating_mul(column_count)
}

fn rows_of(sheet: &FileSheet, area: Area, wants_formulas: bool) -> Vec<Vec<CellContent>> {
    let (row_count, column_count) = size_of(area);
    let mut rows = vec![vec![CellContent::Blank; column_count]; row_count];

    let mut show = |at: CellPos, content| {
        let row = usize_from_u32(at.row.index() - area.first().row.index());
        let column = usize_from_u32(at.col.index() - area.first().col.index());
        rows[row][column] = content;
    };

    if wants_formulas {
        for (at, cell) in sheet.cells().filter(|(at, _)| area.contains(*at)) {
            show(at, CellContent::input_of(cell));
        }
        return rows;
    }

    let filled = sheet.filled_cells().map(|cell| (cell.at, cell.value));
    let cells = sheet.cells().chain(filled);
    for (at, cell) in cells.filter(|(at, _)| area.contains(*at)) {
        show(
            at,
            CellContent::value_of(cell).unwrap_or(CellContent::Blank),
        );
    }

    rows
}

impl Report for WorkbookReport {
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        writeln!(output, "{}", self.file)?;
        for sheet in &self.sheets {
            let hidden = if sheet.visibility == "visible" {
                ""
            } else {
                " (hidden)"
            };
            let used = sheet.used_range.as_deref().unwrap_or("empty");
            writeln!(
                output,
                "  {}{hidden}: {used}, {}, {}, {}",
                sheet.name,
                counted(sheet.cell_count, "cell"),
                counted(sheet.formula_count, "formula"),
                counted(sheet.error_count, "error")
            )?;
            write_not_read(&sheet.not_read, "    ", output)?;
        }

        write_not_read(&self.not_read, "  ", output)
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}

fn write_not_read(contents: &[NotRead], indent: &str, output: &mut dyn Write) -> io::Result<()> {
    for content in contents {
        match content.count {
            1 => writeln!(output, "{indent}{}", content.message)?,
            count => writeln!(output, "{indent}{} ({count} times)", content.message)?,
        }
    }

    Ok(())
}

impl Report for CellsReport {
    /// Tabs between the cells, so that it pastes into a sheet.
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        for range in &self.ranges {
            writeln!(output, "{}", range.range)?;
            for row in &range.rows {
                let cells: Vec<String> = row.iter().map(ToString::to_string).collect();
                writeln!(output, "{}", cells.join("\t"))?;
            }
        }

        Ok(())
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}
