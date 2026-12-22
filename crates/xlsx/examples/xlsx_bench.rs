//! Times the reader and the writer on a workbook file.
//!
//! ```sh
//! cargo run --release --example xlsx_bench -- <mode> <input.xlsx> [output.xlsx] [rounds]
//! ```
//!
//! - `inflate`: inflates and checks every entry of the archive.
//! - `scan`: reads every sheet and keeps nothing.
//! - `load`: reads every sheet into a store, as an import does.
//! - `copy`: streams the input into the output, reader to writer.
//! - `save`: loads, then times writing the store to the output, as an export does.
//!
//! Prints one line per round: the mode, milliseconds, cells and bytes
//! written. Run it under `/usr/bin/time -l` for the peak memory.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;

use sheetwrite_xlsx::{
    copy_workbook, Archive, Cell, CellAddress, Formula, FormulaKind, Input, Limits, Result,
    Seekable, SharedStrings, SheetEvent, SheetInfo, SheetSink, SheetSource, StringTable, Value,
    WorkbookReader, WorkbookWriter, WriteOptions,
};

const DEFAULT_ROUNDS: usize = 5;
const MILLISECONDS_PER_SECOND: f64 = 1e3;
const INFLATED_BYTES: usize = 64 * 1024;
/// Cells a sheet's declared range may reserve room for before any is read.
const RESERVED_CELLS_MAX: u64 = 4 * 1024 * 1024;
/// `Stored::style` of a cell without a style of its own.
const NO_STYLE: u32 = u32::MAX;

/// What a stored cell's value is; its number or its text says the rest.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    Number,
    Boolean,
    /// An index of the workbook's string table.
    String,
    Text,
    Error,
}

/// One cell of the store, with its text in the store's buffers.
#[derive(Clone, Copy)]
struct Stored {
    address: CellAddress,
    style: u32,
    kind: Kind,
    has_formula: bool,
    /// The number, or the boolean as 0 or 1.
    number: f64,
    /// The string's index in the workbook's table.
    string: u32,
    /// Where the cell's text and its formula end in the store's buffers.
    text_end: usize,
    formula_end: usize,
}

/// A sheet's cells in file order: a minimal stand-in for a cell store.
#[derive(Default)]
struct Store {
    cells: Vec<Stored>,
    text: String,
    formulas: String,
}

/// A workbook as an import holds it: one string table, one store per sheet.
#[derive(Default)]
struct Loaded {
    table: StringTable,
    sheets: Vec<(SheetInfo, Store)>,
}

/// Loads one sheet: the [`SheetSink`] of a store. Every string cell is
/// interned into the workbook's table, as a store with a string pool does.
struct Loading<'a> {
    store: Store,
    strings: &'a SharedStrings,
    table: &'a mut StringTable,
}

impl SheetSink for Loading<'_> {
    fn event(&mut self, event: &SheetEvent<'_>) -> Result<()> {
        let cell = match event {
            SheetEvent::Dimension(range) => {
                let rows = range.last.row.saturating_sub(range.first.row);
                let columns = range.last.column.saturating_sub(range.first.column);
                let cells = u64::from(rows + 1) * u64::from(columns + 1);
                // The file's own count sizes the store once; a wrong one only costs a regrow.
                self.store
                    .cells
                    .reserve(usize::try_from(cells.min(RESERVED_CELLS_MAX)).unwrap_or(0));
                return Ok(());
            }
            SheetEvent::Row(_) => return Ok(()),
            SheetEvent::Cell(cell) => cell,
        };
        let store = &mut self.store;
        let mut string = 0;
        let (kind, number) = match cell.value {
            Value::Blank => (Kind::Blank, 0.0),
            Value::Number(number) => (Kind::Number, number),
            Value::Boolean(boolean) => (Kind::Boolean, f64::from(u8::from(boolean))),
            Value::SharedString(index) => {
                string = self
                    .table
                    .intern(self.strings.get(index).unwrap_or_default());
                (Kind::String, 0.0)
            }
            Value::InlineString(text) => {
                string = self.table.intern(text);
                (Kind::String, 0.0)
            }
            Value::Text(text) => {
                store.text.push_str(text);
                (Kind::Text, 0.0)
            }
            Value::Error(text) | Value::Date(text) => {
                store.text.push_str(text);
                (Kind::Error, 0.0)
            }
        };
        if let Some(formula) = cell.formula {
            store.formulas.push_str(formula.text);
        }
        store.cells.push(Stored {
            address: cell.address,
            style: cell.style.unwrap_or(NO_STYLE),
            kind,
            has_formula: cell.formula.is_some(),
            number,
            string,
            text_end: store.text.len(),
            formula_end: store.formulas.len(),
        });
        Ok(())
    }
}

/// Saves one sheet: the [`SheetSource`] of a store.
struct Saving<'a> {
    store: &'a Store,
    next: usize,
}

impl SheetSource for Saving<'_> {
    fn next_event(&mut self) -> Result<Option<SheetEvent<'_>>> {
        let store = self.store;
        let Some(stored) = store.cells.get(self.next) else {
            return Ok(None);
        };
        let before = self
            .next
            .checked_sub(1)
            .and_then(|index| store.cells.get(index));
        let (text_start, formula_start) =
            before.map_or((0, 0), |cell| (cell.text_end, cell.formula_end));
        self.next += 1;
        let text = &store.text[text_start..stored.text_end];
        let value = match stored.kind {
            Kind::Blank => Value::Blank,
            Kind::Number => Value::Number(stored.number),
            Kind::Boolean => Value::Boolean(stored.number != 0.0),
            Kind::String => Value::SharedString(stored.string),
            Kind::Text => Value::Text(text),
            Kind::Error => Value::Error(text),
        };
        let formula = stored.has_formula.then(|| Formula {
            text: &store.formulas[formula_start..stored.formula_end],
            kind: FormulaKind::Normal,
            range: None,
            always: false,
        });
        Ok(Some(SheetEvent::Cell(Cell {
            address: stored.address,
            style: (stored.style != NO_STYLE).then_some(stored.style),
            value,
            formula,
            cell_metadata: 0,
            value_metadata: 0,
        })))
    }
}

/// Counts cells and adds up numbers: the cheapest sink, which keeps nothing.
#[derive(Default)]
struct Tally {
    cells: u64,
    sum: f64,
}

impl SheetSink for Tally {
    fn event(&mut self, event: &SheetEvent<'_>) -> Result<()> {
        if let SheetEvent::Cell(cell) = event {
            self.cells += 1;
            if let Value::Number(number) = cell.value {
                self.sum += number;
            }
        }
        Ok(())
    }
}

fn open(path: &str) -> Result<WorkbookReader<Seekable<File>>> {
    WorkbookReader::open(Seekable::new(File::open(path)?)?, Limits::DEFAULT)
}

/// Inflates every entry of the archive at `path`; returns the bytes it held.
fn inflate(path: &str) -> Result<u64> {
    let mut archive = Archive::open(Seekable::new(File::open(path)?)?, &Limits::DEFAULT)?;
    let mut inflated = vec![0; INFLATED_BYTES];
    let mut total = 0;
    for index in 0..archive.entries().len() {
        let mut entry = archive.read(index)?;
        loop {
            let count = entry.read(&mut inflated)?;
            if count == 0 {
                break;
            }
            total += u64::try_from(count).unwrap_or(u64::MAX);
        }
    }
    Ok(total)
}

/// Reads every sheet of `path` and keeps nothing; returns the cells it saw.
fn scan(path: &str) -> Result<u64> {
    let mut reader = open(path)?;
    let strings = reader.shared_strings()?;
    let mut tally = Tally::default();
    for index in 0..reader.workbook().sheets.len() {
        if let Some(mut source) = reader.sheet(u32::try_from(index).unwrap_or(u32::MAX))? {
            source.copy_to(&mut tally)?;
        }
    }
    std::hint::black_box((strings.count(), tally.sum));
    Ok(tally.cells)
}

/// Reads every sheet of `path` into a store.
fn load(path: &str) -> Result<Loaded> {
    let mut reader = open(path)?;
    let strings = reader.shared_strings()?;
    let mut loaded = Loaded::default();
    for (index, info) in (0_u32..).zip(reader.workbook().sheets.clone()) {
        let mut loading = Loading {
            store: Store::default(),
            strings: &strings,
            table: &mut loaded.table,
        };
        if let Some(mut source) = reader.sheet(index)? {
            source.copy_to(&mut loading)?;
        }
        loaded.sheets.push((info, loading.store));
    }
    Ok(loaded)
}

/// Writes `loaded` to `path`; returns the bytes of the file.
fn save(loaded: &Loaded, path: &str) -> Result<u64> {
    let file = BufWriter::new(File::create(path)?);
    let mut writer = WorkbookWriter::new(file, &WriteOptions::DEFAULT);
    for (info, store) in &loaded.sheets {
        let mut sink = writer.sheet(info.clone())?;
        Saving { store, next: 0 }.copy_to(&mut sink)?;
        sink.finish()?;
    }
    writer.shared_strings(loaded.table.strings())?;
    writer.finish()?.flush()?;
    Ok(std::fs::metadata(path)?.len())
}

/// What one run of a mode took and handled.
struct Round {
    milliseconds: f64,
    cells: u64,
    bytes: u64,
}

/// Runs `mode` once.
fn run(mode: &str, input: &str, output: &str) -> Result<Round> {
    let mut started = Instant::now();
    let (cells, bytes) = match mode {
        "inflate" => (0, inflate(input)?),
        "scan" => (scan(input)?, 0),
        "load" => (count(&load(input)?), 0),
        "copy" => {
            let file = BufWriter::new(File::create(output)?);
            copy_workbook(&mut open(input)?, file, &WriteOptions::DEFAULT)?.flush()?;
            (0, std::fs::metadata(output)?.len())
        }
        _ => {
            let loaded = load(input)?;
            started = Instant::now();
            (count(&loaded), save(&loaded, output)?)
        }
    };
    let milliseconds = started.elapsed().as_secs_f64() * MILLISECONDS_PER_SECOND;
    Ok(Round {
        milliseconds,
        cells,
        bytes,
    })
}

fn count(loaded: &Loaded) -> u64 {
    let stores = loaded.sheets.iter();
    let cells: usize = stores.map(|(_, store)| store.cells.len()).sum();
    u64::try_from(cells).unwrap_or(u64::MAX)
}

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [mode, input, rest @ ..] = arguments.as_slice() else {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).into());
    };
    let output = rest.first().map_or("", String::as_str);
    let rounds = rest.get(1).and_then(|rounds| rounds.parse().ok());
    let mut report = Vec::new();
    for _ in 0..rounds.unwrap_or(DEFAULT_ROUNDS) {
        let Round {
            milliseconds,
            cells,
            bytes,
        } = run(mode, input, output)?;
        writeln!(
            report,
            "{mode} {milliseconds:.1} ms, {cells} cells, {bytes} bytes"
        )?;
    }
    std::io::stdout().write_all(&report)?;
    Ok(())
}
