use std::fmt::Write as _;
use std::io::Cursor;
use std::path::Path;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    BlockCell, CellOffset, ColumnId, FormatCode, NumberFormat, ObjectId, Style, Table, TableColumn,
    TableColumns, TableFilter, TableFilterColumn, TableFilterColumns, TableSortKey, TableSortKeys,
};

use super::shown;
use crate::{
    FileFormula, FileTable, FormulaKind, FormulaText, Limits, NewFormats, NewSheet, NewWorkbook,
    PlacedBlock, Result, RowSettings, WorkbookReader, WrittenCell, WrittenFormula, WrittenValue,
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
pub(super) enum Value {
    Blank,
    Number(f64),
    Bool(bool),
    Error(sheetwrite_base::CellError),
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Cell {
    pub(super) at: CellPos,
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

pub(super) type OpenWorkbook<'a> = WorkbookReader<Cursor<&'a [u8]>>;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ReadSheet {
    /// By row and column.
    pub(super) cells: Vec<Cell>,
    pub(super) rows: Vec<RowSettings>,
}

pub(super) fn read_sheets(workbook: &mut OpenWorkbook<'_>) -> Result<Vec<ReadSheet>> {
    let mut sheets = Vec::new();
    for index in 0..workbook.sheets().len() {
        let mut read = ReadSheet {
            cells: Vec::new(),
            rows: Vec::new(),
        };
        if let Some(mut sheet) = workbook.sheet(index)? {
            while let Some(placed) = sheet.next_block(&mut KindAndText)? {
                read.cells.extend(cells_of(&placed));
            }
            read.rows = sheet.rows().to_vec();
        }

        read.cells.sort_by_key(|cell| cell.at);
        sheets.push(read);
    }

    Ok(sheets)
}

pub(super) fn value_at(sheet: &ReadSheet, at: CellPos) -> Option<&Value> {
    let mut cells = sheet.cells.iter();
    cells.find(|cell| cell.at == at).map(|cell| &cell.value)
}

fn cells_of(placed: &PlacedBlock) -> Vec<Cell> {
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
    cells.filter(is_something).collect()
}

fn is_something(cell: &Cell) -> bool {
    cell.formula.is_some() || cell.value != Value::Blank || cell.style != 0
}

/// The tables with new ids, because a new file counts them anew.
fn renumbered(workbook: &OpenWorkbook<'_>) -> Vec<FileTable> {
    let tables = workbook.tables().iter().map(|own| {
        let listed = own.table.columns.as_slice();
        let new_id = |id: &ColumnId| {
            let place = listed.iter().position(|column| column.id == *id).unwrap();
            ColumnId::new(&format!("column-{place}")).unwrap()
        };
        let columns = listed.iter().map(|column| TableColumn {
            id: new_id(&column.id),
            ..column.clone()
        });
        let filter = own.table.filter.as_ref().map(|filter| {
            let columns = filter.columns.as_slice().iter();
            let filtered = columns.map(|column| TableFilterColumn {
                column_id: new_id(&column.column_id),
                ..column.clone()
            });
            TableFilter {
                columns: TableFilterColumns::new(filtered.collect()).unwrap(),
            }
        });
        let sort_keys = own.table.sort_keys.as_ref().map(|keys| {
            let sorted = keys.as_slice().iter().map(|key| TableSortKey {
                column_id: new_id(&key.column_id),
                ..key.clone()
            });
            TableSortKeys::new(sorted.collect()).unwrap()
        });
        let table = Table {
            id: ObjectId::new("table").unwrap(),
            columns: TableColumns::new(columns.collect()).unwrap(),
            filter,
            sort_keys,
            ..own.table.clone()
        };

        FileTable {
            table,
            ..own.clone()
        }
    });
    tables.collect()
}

/// Every format of the workbook, in its place, without what it only says to be off.
fn formats(workbook: &OpenWorkbook<'_>) -> Vec<Style> {
    (0..workbook.cell_format_count())
        .map(|index| workbook.cell_format(index).unwrap().as_whole_format())
        .collect()
}

/// With the code of a built-in number format, since a file can have either.
fn by_code(format: &Style) -> Style {
    let code = match &format.number_format {
        Some(NumberFormat::BuiltIn(built_in)) => built_in.code().and_then(FormatCode::new),
        Some(NumberFormat::Code(_)) | None => None,
    };
    let mut spelled = format.clone();
    if let Some(known) = code {
        spelled.number_format = Some(NumberFormat::Code(known));
    }
    spelled
}

/// The formats of a new file for these, and the place of each.
fn placed_formats(listed: &[Style]) -> (NewFormats, Vec<u32>) {
    let mut formats = NewFormats::new(listed[0].clone());
    let places = listed
        .iter()
        .map(|format| formats.place_of(format.clone()))
        .collect();
    (formats, places)
}

fn with_places(sheets: &[ReadSheet], places: &[u32]) -> Vec<ReadSheet> {
    let place = |style: u32| places[usize_from_u32(style)];
    let mut moved = sheets.to_vec();
    for sheet in &mut moved {
        for cell in &mut sheet.cells {
            cell.style = place(cell.style);
        }
        for row in &mut sheet.rows {
            row.style = row.style.map(place);
        }
        // A cell with the usual format and nothing else isn't written.
        sheet.cells.retain(is_something);
    }
    moved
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

    let value = match &cell.value {
        Value::Blank => WrittenValue::Blank,
        Value::Number(number) => WrittenValue::Number(*number),
        Value::Bool(is_true) => WrittenValue::Bool(*is_true),
        Value::Error(error) => WrittenValue::Error(*error),
        Value::Text(text) if formula.is_some() => WrittenValue::ResultText(text),
        Value::Text(text) => WrittenValue::TypedText(text),
    };
    WrittenCell {
        style: cell.style,
        formula,
        ..WrittenCell::new(cell.at, value)
    }
}

fn copy(workbook: &OpenWorkbook<'_>, sheets: &[ReadSheet], formats: NewFormats) -> Result<Vec<u8>> {
    let listed = workbook.sheets().iter();
    let new_sheets: Vec<_> = listed
        .zip(sheets)
        .map(|(sheet, read)| NewSheet {
            name: sheet.name.clone(),
            visibility: sheet.visibility,
            rows: read.rows.clone(),
            ..NewSheet::default()
        })
        .collect();
    let new_workbook = NewWorkbook {
        sheets: new_sheets,
        formats,
        date_system: workbook.date_system(),
        names: workbook.names().to_vec(),
        tables: renumbered(workbook),
        linked_workbooks: workbook.linked_workbooks().to_vec(),
        ..NewWorkbook::default()
    };

    let mut writer = new_workbook.write_to(Vec::new())?;
    for read in sheets {
        let mut sheet = writer.start_sheet()?;
        for cell in &read.cells {
            sheet.write_cell(&written(cell))?;
        }
        writer = sheet.finish()?;
    }

    writer.finish()
}

/// Its header cells contradict its tables, with which Excel opens no workbook.
const DAMAGED: &str = "sheetwrite-0.8.1-table-headers.xlsx";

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
            let Ok(in_original) = read_sheets(&mut original) else {
                continue;
            };

            let listed = formats(&original);
            let (new_formats, places) = placed_formats(&listed);
            let sheets = with_places(&in_original, &places);
            let copied = copy(&original, &sheets, new_formats);
            if name == DAMAGED {
                assert!(copied.is_err(), "{name} is written as damaged as it was");
                continue;
            }

            let bytes = copied.unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut read = WorkbookReader::open(Cursor::new(bytes.as_slice()), &limits)
                .unwrap_or_else(|error| panic!("{name}: {error}"));

            assert_eq!(read_sheets(&mut read).unwrap(), sheets, "{name}");
            let written_formats = formats(&read);
            for (place, format) in places.iter().zip(&listed) {
                let expected = shown(format, &listed[0]);
                let written = &written_formats[usize_from_u32(*place)];
                assert_eq!(by_code(written), by_code(&expected), "{name}");
            }
            assert_eq!(renumbered(&read), renumbered(&original), "{name}");
            assert_eq!(read.names(), original.names(), "{name}");
            assert_eq!(
                read.linked_workbooks(),
                original.linked_workbooks(),
                "{name}"
            );
            copied_count += 1;
        }
    }

    assert!(copied_count > 25, "{copied_count} workbooks");
}
