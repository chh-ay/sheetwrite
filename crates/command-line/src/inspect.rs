use std::io::{self, Write};

use serde::Serialize;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis};
use sheetwrite_document::{A1Reference, Problem, ProblemCode};
use sheetwrite_xlsx::{Skipped, SkippedEffect, Visibility};

use crate::arguments::InspectArguments;
use crate::cell_content::CellContent;
use crate::report::{counted, write_json_line, ExitStatus, Failure, Outcome, Report};
use crate::workbook_file::{moved, FileSheet, WorkbookFile};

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
    name: String,
    count: u32,
    can_change_results: bool,
}

#[derive(Debug, Serialize)]
struct CellsReport {
    file: String,
    ranges: Vec<RangeReport>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RangeReport {
    /// What was asked for, without the rows and columns past the last used cell.
    range: String,
    rows: Vec<Vec<CellContent>>,
    /// The rest, where `--max-bytes` ended the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    not_shown: Option<String>,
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
    })
}

fn describe_workbook(workbook: WorkbookFile) -> WorkbookReport {
    WorkbookReport {
        file: workbook.name,
        sheets: workbook.sheets.iter().map(describe_sheet).collect(),
        not_read: workbook.skipped.iter().map(NotRead::of).collect(),
    }
}

fn describe_sheet(sheet: &FileSheet) -> SheetReport {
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
        cell_count: sheet.counts.cells,
        formula_count: sheet.counts.formulas,
        error_count: sheet.counts.errors,
        not_read: sheet.skipped.iter().map(NotRead::of).collect(),
    }
}

impl NotRead {
    fn of(content: &Skipped) -> Self {
        Self {
            name: content.name.to_string(),
            count: content.count,
            can_change_results: content.effect != SkippedEffect::NoFormula,
        }
    }
}

fn read_cells(workbook: WorkbookFile, asked: &InspectArguments) -> Result<CellsReport, Failure> {
    let wrong_arguments = |problem| Failure::new(ExitStatus::WrongArguments, vec![problem]);
    let mut ranges = Vec::new();
    let mut shown_count = 0;
    let mut bytes_left = asked.max_bytes.unwrap_or(usize::MAX);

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

            let range = shown.unwrap_or(area);
            let mut rows = shown.map_or_else(Vec::new, |part| rows_of(sheet, part, asked.formulas));
            let row_count = rows.len();
            rows.truncate(fitting_rows(&rows, &mut bytes_left));
            let rest = rows_after(range, rows.len()).filter(|_| rows.len() < row_count);
            ranges.push(RangeReport {
                range: A1Reference::new(Some(&sheet.name), range).to_string(),
                rows,
                not_shown: rest.map(|part| A1Reference::new(Some(&sheet.name), part).to_string()),
            });
        }
    }

    Ok(CellsReport {
        file: workbook.name,
        ranges,
    })
}

/// How many rows fit into `bytes_left` as JSON, the one that goes past it included, so that each
/// call shows something new. Takes their size away.
fn fitting_rows(rows: &[Vec<CellContent>], bytes_left: &mut usize) -> usize {
    let mut count = 0;
    for row in rows {
        if *bytes_left == 0 {
            break;
        }

        let size = serde_json::to_string(row).map_or(usize::MAX, |json| json.len());
        *bytes_left = bytes_left.saturating_sub(size);
        count += 1;
    }

    count
}

fn rows_after(range: Area, row_count: usize) -> Option<Area> {
    let first = moved(range.first(), u32_from_usize(row_count), 0)?;
    (first.row <= range.last().row).then(|| Area::new(first, range.last()))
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

    for (at, cell) in sheet.cells().filter(|(at, _)| area.contains(*at)) {
        let row = usize_from_u32(at.row.index() - area.first().row.index());
        let column = usize_from_u32(at.col.index() - area.first().col.index());
        let content = if wants_formulas {
            CellContent::input_of(cell)
        } else {
            CellContent::value_of(cell).unwrap_or(CellContent::Blank)
        };

        if let Some(target) = rows.get_mut(row).and_then(|cells| cells.get_mut(column)) {
            *target = content;
        }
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
    if contents.is_empty() {
        return Ok(());
    }

    let named: Vec<String> = contents
        .iter()
        .map(|content| match content.count {
            1 => content.name.clone(),
            count => format!("{} ({count})", content.name),
        })
        .collect();
    writeln!(
        output,
        "{indent}In the file, but not read: {}",
        named.join(", ")
    )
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

            if let Some(rest) = &range.not_shown {
                writeln!(output, "not shown: {rest} (--max-bytes)")?;
            }
        }

        Ok(())
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}
