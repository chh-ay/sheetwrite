use std::fmt::Write as _;
use std::io::Cursor;
use std::path::Path;

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{BlockCell, CellOffset, Style};

use crate::{
    FileFormula, FormulaKind, FormulaText, Limits, LinkedWorkbook, NewSheet, PlacedBlock, Result,
    Table, WorkbookParts, WorkbookReader, WorkbookWriter, WrittenCell, WrittenFormula,
    WrittenValue,
};

/// Keeps the kind of a formula in front of its text.
struct KindAndText;

impl FormulaText for KindAndText {
    fn convert(&mut self, _at: CellPos, formula: FileFormula<'_>, text: &mut String) {
        let kind = match formula.kind {
            FormulaKind::Normal => "normal".to_owned(),
            FormulaKind::Shared(index) => format!("shared {index}"),
            FormulaKind::Array if formula.is_marked => "spill".to_owned(),
            FormulaKind::Array => "array".to_owned(),
        };
        write!(text, "{kind}:{}", formula.text).unwrap();
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Blank,
    Number(f64),
    Bool(bool),
    Error(sheetwrite_base::CellError),
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    at: CellPos,
    style: u32,
    /// Its kind and text, and the area it fills.
    formula: Option<(String, Area)>,
    value: Value,
}

fn value_of(cell: BlockCell<'_>) -> Value {
    match cell {
        BlockCell::Blank | BlockCell::NotLoaded | BlockCell::Formula(_) => Value::Blank,
        BlockCell::Number(number) => Value::Number(number),
        BlockCell::Bool(is_true) => Value::Bool(is_true),
        BlockCell::Error(error) => Value::Error(error),
        BlockCell::Text(text) => Value::Text(text.to_owned()),
    }
}

fn moved(from: CellPos, rows: u32, columns: u32) -> CellPos {
    CellPos {
        row: Row::new(from.row.index() + rows).unwrap(),
        col: Col::new(from.col.index() + columns).unwrap(),
    }
}

type OpenWorkbook<'a> = WorkbookReader<Cursor<&'a [u8]>>;

/// The cells of a sheet, by row and column.
type Cells = Vec<Cell>;

fn read_sheets(workbook: &mut OpenWorkbook<'_>) -> Result<Vec<Cells>> {
    let mut sheets = Vec::new();
    for index in 0..workbook.sheets().len() {
        let mut cells = Vec::new();
        if let Some(mut sheet) = workbook.sheet(index)? {
            while let Some(placed) = sheet.next_block(&mut KindAndText)? {
                cells.extend(cells_of(&placed));
            }
        }

        cells.sort_by_key(|cell| cell.at);
        sheets.push(cells);
    }

    Ok(sheets)
}

fn cells_of(placed: &PlacedBlock) -> Cells {
    let size = placed.block.size();
    let offsets = (0..size.rows.get())
        .flat_map(|row| (0..size.columns.get()).map(move |column| CellOffset { row, column }));
    let cells = offsets.map(|offset| {
        let at = moved(placed.first, offset.row, offset.column);
        let styles = placed.block.styles();
        let blank = Cell {
            at,
            style: styles.map_or(0, |known| known.style(offset).unwrap()),
            formula: None,
            value: Value::Blank,
        };
        let content = placed.block.content();
        let cell = content.map_or(BlockCell::Blank, |known| known.cell(offset).unwrap());
        let BlockCell::Formula(formula) = cell else {
            return Cell {
                value: value_of(cell),
                ..blank
            };
        };

        let end = formula.held_spill().map_or(at, |area| {
            moved(at, area.rows.get() - 1, area.columns.get() - 1)
        });
        Cell {
            formula: Some((formula.text().to_owned(), Area::new(at, end))),
            value: formula.saved().map_or(Value::Blank, value_of),
            ..blank
        }
    });
    let is_something =
        |cell: &Cell| cell.formula.is_some() || cell.value != Value::Blank || cell.style != 0;
    cells.filter(is_something).collect()
}

/// Every format of the workbook, in its place.
fn formats(workbook: &OpenWorkbook<'_>) -> Vec<Style> {
    (0..workbook.cell_format_count())
        .map(|index| workbook.cell_format(index).unwrap())
        .collect()
}

fn written(cell: &Cell) -> WrittenCell<'_> {
    let formula = cell.formula.as_ref().map(|(spelled, filled)| {
        let (kind, text) = spelled.split_once(':').unwrap();
        let area = *filled;
        match kind.split_once(' ') {
            None if kind == "normal" => WrittenFormula::Normal(text),
            None if kind == "array" => WrittenFormula::Array { area, text },
            None => WrittenFormula::Spilling { area, text },
            Some((_, number)) => {
                let index = number.parse().unwrap();
                if text.is_empty() {
                    WrittenFormula::SharedUse { index }
                } else {
                    WrittenFormula::SharedFirst { index, area, text }
                }
            }
        }
    });

    WrittenCell {
        at: cell.at,
        style: cell.style,
        other_attributes: "",
        formula,
        value: match &cell.value {
            Value::Blank => WrittenValue::Blank,
            Value::Number(number) => WrittenValue::Number(*number),
            Value::Bool(is_true) => WrittenValue::Bool(*is_true),
            Value::Error(error) => WrittenValue::Error(*error),
            Value::Text(text) if formula.is_some() => WrittenValue::ResultText(text),
            Value::Text(text) => WrittenValue::TypedText(text),
        },
    }
}

fn copy(workbook: &OpenWorkbook<'_>, sheets: &[Cells]) -> Result<Vec<u8>> {
    let mut writer = WorkbookWriter::new(Vec::new());
    for (index, (sheet, cells)) in workbook.sheets().iter().zip(sheets).enumerate() {
        let on_sheet = workbook
            .tables()
            .iter()
            .filter(|table| table.sheet == index);
        let tables: Vec<Table> = on_sheet.cloned().collect();
        let mut sheet_writer = writer.start_sheet(&NewSheet {
            name: &sheet.name,
            visibility: sheet.visibility,
            used_area: None,
            hidden_rows: &[],
            tables: &tables,
        })?;
        for cell in cells {
            sheet_writer.write_cell(&written(cell))?;
        }
        writer = sheet_writer.finish()?;
    }

    let links: Vec<LinkedWorkbook> = workbook
        .linked_workbooks()
        .iter()
        .flatten()
        .cloned()
        .collect();
    writer.finish(&WorkbookParts {
        cell_formats: &formats(workbook),
        date_system: workbook.date_system(),
        names: workbook.names(),
        linked_workbooks: &links,
        recalculates_on_open: false,
    })
}

/// Every workbook of the repository that the reader opens is written from what it read, and then
/// reads the same.
#[test]
fn a_copy_of_every_workbook_reads_the_same() {
    let mut copied_count = 0;
    for folder in ["packages/xlsx/test/fixtures", "test/fixtures/excel-checks"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(folder);
        for entry in std::fs::read_dir(path).unwrap() {
            let file_path = entry.unwrap().path();
            let name = file_path.file_name().unwrap().to_string_lossy();
            let file = std::fs::read(&file_path).unwrap();
            let limits = Limits::default();
            let Ok(mut original) = WorkbookReader::open(Cursor::new(file.as_slice()), &limits)
            else {
                continue;
            };
            let Ok(sheets) = read_sheets(&mut original) else {
                continue;
            };

            let bytes = copy(&original, &sheets).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut read = WorkbookReader::open(Cursor::new(bytes.as_slice()), &limits)
                .unwrap_or_else(|error| panic!("{name}: {error}"));

            assert_eq!(read_sheets(&mut read).unwrap(), sheets, "{name}");
            assert_eq!(formats(&read), formats(&original), "{name}");
            assert_eq!(read.tables(), original.tables(), "{name}");
            assert_eq!(read.names(), original.names(), "{name}");
            let links = original.linked_workbooks().iter().flatten();
            assert!(read.linked_workbooks().iter().flatten().eq(links), "{name}");
            copied_count += 1;
        }
    }

    assert!(copied_count > 25, "{copied_count} workbooks");
}
