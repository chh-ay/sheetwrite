//! A workbook into the bytes of an `.xlsx` file, a few rows at a time.

use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

use js_sys::{Function, Reflect};
use sheetwrite_base::number::number_conversion::excel_integer;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::value::CellError;
use sheetwrite_document::document::problems_answer;
use sheetwrite_document::problem::FileProblems;
use sheetwrite_document::record::from_json;
use sheetwrite_document::style::NumberFormat;
use sheetwrite_document::style::Style;
use sheetwrite_engine::files::xlsx::export::written_value;
use sheetwrite_engine::files::xlsx::export::DeflatedBytes;
use sheetwrite_engine::files::xlsx::export::Error;
use sheetwrite_engine::files::xlsx::export::ErrorKind;
use sheetwrite_engine::files::xlsx::export::Excess;
use sheetwrite_engine::files::xlsx::export::ExtraPart;
use sheetwrite_engine::files::xlsx::export::HostSpelling;
use sheetwrite_engine::files::xlsx::export::Limits;
use sheetwrite_engine::files::xlsx::export::NewFormats;
use sheetwrite_engine::files::xlsx::export::NewRelationship;
use sheetwrite_engine::files::xlsx::export::NewSheet;
use sheetwrite_engine::files::xlsx::export::NewWorkbook;
use sheetwrite_engine::files::xlsx::export::Relationship;
use sheetwrite_engine::files::xlsx::export::ReplacedCell;
use sheetwrite_engine::files::xlsx::export::ReplacedValue;
use sheetwrite_engine::files::xlsx::export::RowHeight;
use sheetwrite_engine::files::xlsx::export::RowSettings;
use sheetwrite_engine::files::xlsx::export::SheetExport;
use sheetwrite_engine::files::xlsx::export::SheetOptions;
use sheetwrite_engine::files::xlsx::export::SheetPieces;
use sheetwrite_engine::files::xlsx::export::SheetWriter;
use sheetwrite_engine::files::xlsx::export::Target;
use sheetwrite_engine::files::xlsx::export::Visibility;
use sheetwrite_engine::files::xlsx::export::WorkbookCells;
use sheetwrite_engine::files::xlsx::export::WorkbookPieces;
use sheetwrite_engine::files::xlsx::export::WorkbookWriter;
use sheetwrite_engine::files::xlsx::export::WrittenCell;
use sheetwrite_engine::files::xlsx::export::WrittenValue;
use wasm_bindgen::prelude::*;

use crate::cell_store::{CellStore, Reader};
use crate::javascript::javascript_error;
use crate::styles::told;
use crate::xlsx::parse_area;

/// The bytes that JavaScript hasn't taken yet.
#[derive(Clone, Debug, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Debug)]
struct OpenSheet {
    writer: SheetWriter<Output>,
    /// `None` for a sheet whose cells no store has.
    export: Option<SheetExport>,
}

#[derive(Debug)]
enum Stage {
    Description(Box<NewWorkbook>),
    BetweenSheets(Box<WorkbookWriter<Output>>),
    InSheet(Box<OpenSheet>),
    /// After an error, or at the end.
    Over,
}

/// The formula speller of the page.
struct Speller<'a> {
    spell: Option<&'a Function>,
    failure: Option<JsValue>,
}

impl HostSpelling for Speller<'_> {
    fn spell(&mut self, formula: &str) -> Option<String> {
        let answer = self
            .spell?
            .call1(&JsValue::UNDEFINED, &JsValue::from_str(formula));
        match answer {
            Ok(text) => text.as_string(),
            Err(failure) => {
                self.failure.get_or_insert(failure);
                None
            }
        }
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "`map_err` hands the error over"
)]
fn failure(error: Error) -> JsValue {
    let thrown = JsValue::from(javascript_error(error.to_string()));
    if let ErrorKind::TooLarge(Excess { max, actual }) = error.kind() {
        let sizes = [max, actual].map(|bytes| u32::try_from(bytes).unwrap_or(u32::MAX));
        let excess = js_sys::Uint32Array::from(sizes.as_slice());
        let is_set = Reflect::set(&thrown, &JsValue::from_str("excess"), &excess);
        debug_assert!(is_set.is_ok(), "a new error isn't frozen");
    }
    thrown
}

fn parsed_style(json: &str) -> Result<Style, JsValue> {
    from_json(json).map_err(|error| told(&error).into())
}

fn misuse(expected: &str) -> JsValue {
    javascript_error(format!("the export expects {expected} here")).into()
}

/// Relationships as four texts each: a name, the kind, `part`, `location` or `external`, and the
/// target.
fn relationships(fields: &[String]) -> Result<Vec<NewRelationship>, JsValue> {
    let (listed, rest) = fields.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(misuse("four texts for each relationship"));
    }

    let relationship = |[name, kind, place, target]: &[String; 4]| {
        let address = target.clone();
        Ok(NewRelationship {
            name: name.clone(),
            kind: kind.clone(),
            target: match place.as_str() {
                "part" => Target::Part(address),
                "location" => Target::Location(address),
                "external" => Target::External(address),
                _ => return Err(misuse("a kind of target")),
            },
        })
    };
    listed.iter().map(relationship).collect()
}

/// Relationships with their id for a name.
fn kept_relationships(fields: &[String]) -> Result<Vec<Relationship>, JsValue> {
    let with_id = |NewRelationship { name, kind, target }| Relationship {
        id: name,
        kind,
        target,
    };
    Ok(relationships(fields)?.into_iter().map(with_id).collect())
}

/// As `XlsxImport.rowSettings` gives them.
fn row_settings(numbers: &[f64]) -> Result<Vec<RowSettings>, JsValue> {
    let (runs, _) = numbers.as_chunks::<6>();
    let whole = |number: f64| u32::try_from(excel_integer(number).ok()?).ok();
    let run = |&[first, last, height, style, level, marks]: &[f64; 6]| {
        let settings = whole(marks)?;
        Some(RowSettings {
            rows: Lines::between(Axis::Row, whole(first)?, whole(last)?)?,
            height: (height >= 0.0).then_some(RowHeight {
                points: height,
                is_custom: settings & 1 != 0,
            }),
            style: whole(style),
            is_hidden: settings & 2 != 0,
            outline_level: whole(level)?,
            is_collapsed: settings & 4 != 0,
        })
    };
    let parsed: Option<Vec<_>> = runs.iter().map(run).collect();
    parsed.ok_or_else(|| misuse("rows of a sheet"))
}

/// The pieces of XML in `texts`, by position; one that is missing is empty.
fn piece(texts: &mut [String], place: usize) -> String {
    texts.get_mut(place).map(std::mem::take).unwrap_or_default()
}

/// `places` has four numbers for each cell, by row and column: its row, its column, its format in the
/// file, and its kind: 0 for a number, 1 for TRUE or FALSE, 2 for a text, 3 for an error, 4 for a
/// blank cell, 5 for what the store has there. `texts` has one for each text and error.
fn replaced_cells(
    places: &[u32],
    numbers: &[f64],
    texts: &[String],
) -> Result<Vec<ReplacedCell>, JsValue> {
    let (listed, _) = places.as_chunks::<4>();

    let mut left_texts = texts.iter();
    let mut text = || {
        let next = left_texts.next();
        next.ok_or_else(|| misuse("a text for the cell"))
    };
    let replaced = |(&[row, column, format, kind], &number): (&[u32; 4], &f64)| {
        let value = match kind {
            0 => ReplacedValue::Number(number),
            1 => ReplacedValue::Bool(number != 0.0),
            2 => ReplacedValue::Text(text()?.clone()),
            3 => {
                let error = CellError::from_shown_text(text()?);
                ReplacedValue::Error(error.ok_or_else(|| misuse("an error"))?)
            }
            _ => ReplacedValue::Blank,
        };

        Ok(ReplacedCell {
            at: (row, column),
            format,
            value: (kind != 5).then_some(value),
        })
    };

    listed.iter().zip(numbers).map(replaced).collect()
}

/// All cells of a store as they are now. The store may change while they are written, and only frees
/// its memory for them once this is freed.
#[wasm_bindgen]
#[derive(Debug)]
pub struct XlsxCells(Rc<RefCell<WorkbookCells>>);

impl Reader for WorkbookCells {
    fn before_change(&mut self, store: &sheetwrite_engine::CellStore) {
        Self::before_change(self, store);
    }
}

#[wasm_bindgen]
impl XlsxCells {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(store: &mut CellStore) -> Self {
        let cells = Rc::new(RefCell::new(WorkbookCells::start(
            store.0.store_for_old_calls(),
        )));
        store.0.add_reader(&cells);
        Self(cells)
    }

    /// Each column of a sheet with a style that a cell of it has, two numbers for each.
    #[wasm_bindgen(js_name = columnStyles)]
    #[must_use]
    pub fn column_styles(&self, store: &CellStore, sheet: u32) -> Vec<u32> {
        let styles = self.0.borrow().column_styles(&store.0, sheet);
        styles.into_iter().flat_map(<[u32; 2]>::from).collect()
    }
}

/// An `.xlsx` file on its way out. First the workbook is described, then each sheet written in
/// order, with other parts between them. After an error it is of no more use.
#[wasm_bindgen]
#[derive(Debug)]
pub struct XlsxExport {
    stage: Stage,
    output: Output,
    problems: Vec<FileProblems>,
}

#[wasm_bindgen]
impl XlsxExport {
    /// `has_macros` is true when a part with macros will be added. The other two say how large one
    /// part and the whole file may be, unpacked. An error about one of them has `excess`: the limit
    /// and the size.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(has_macros: bool, part_bytes_max: u32, file_bytes_max: u32) -> Self {
        let workbook = NewWorkbook {
            has_macros,
            limits: Limits {
                part_bytes_max: part_bytes_max.into(),
                inflated_bytes_max: file_bytes_max.into(),
            },
            ..NewWorkbook::default()
        };
        Self {
            stage: Stage::Description(Box::new(workbook)),
            output: Output::default(),
            problems: Vec::new(),
        }
    }

    /// Sets the format of cells that name none. It comes before all other formats. Styles are JSON.
    #[wasm_bindgen(js_name = setUsualFormat)]
    pub fn set_usual_format(&mut self, style: &str) -> Result<(), JsValue> {
        *self.formats()? = NewFormats::new(parsed_style(style)?);
        Ok(())
    }

    /// The place of a cell's format in the file.
    #[wasm_bindgen(js_name = placeOfFormat)]
    pub fn place_of_format(&mut self, style: &str) -> Result<u32, JsValue> {
        Ok(self.formats()?.place_of(parsed_style(style)?))
    }

    /// The place of what a conditional format or a table style changes.
    #[wasm_bindgen(js_name = placeOfChange)]
    pub fn place_of_change(&mut self, style: &str) -> Result<u32, JsValue> {
        Ok(self.formats()?.place_of_change(&parsed_style(style)?))
    }

    /// The file's number for a number format, as JSON.
    #[wasm_bindgen(js_name = numberFormatId)]
    pub fn number_format_id(&mut self, format: &str) -> Result<u32, JsValue> {
        let parsed: NumberFormat = from_json(format).map_err(|error| told(&error))?;
        Ok(self.formats()?.number_format_id(&parsed))
    }

    /// Which formats the file couldn't take as they were, as JSON.
    #[wasm_bindgen(js_name = formatProblems)]
    pub fn format_problems(&mut self) -> Result<String, JsValue> {
        Ok(problems_answer([self.formats()?.problems().as_slice()]))
    }

    /// Adds a sheet to the description. `visibility` is 0 for a visible sheet, 1 for a hidden one,
    /// 2 for one that only a program can show. `used_area` is empty or an area, `rows` as
    /// `XlsxImport.rowSettings` gives them. `pieces` has `<sheetPr>`, the elements up to `<cols>`,
    /// those after the cells, and the content of `<extLst>`.
    #[wasm_bindgen(js_name = addSheet)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: JavaScript passes plain arguments, and a list of texts comes as a `Vec`"
    )]
    pub fn add_sheet(
        &mut self,
        name: String,
        visibility: u8,
        used_area: &[u32],
        rows: &[f64],
        mut pieces: Vec<String>,
        relationship_fields: Vec<String>,
    ) -> Result<(), JsValue> {
        let Stage::Description(workbook) = &mut self.stage else {
            return Err(misuse("no more sheets"));
        };

        workbook.sheets.push(NewSheet {
            name,
            visibility: match visibility {
                0 => Visibility::Visible,
                1 => Visibility::Hidden,
                _ => Visibility::VeryHidden,
            },
            used_area: if used_area.is_empty() {
                None
            } else {
                Some(parse_area(used_area)?)
            },
            rows: row_settings(rows)?,
            pieces: SheetPieces {
                properties: piece(&mut pieces, 0),
                before_cells: piece(&mut pieces, 1),
                after_cells: piece(&mut pieces, 2),
                extensions: piece(&mut pieces, 3),
                relationships: relationships(&relationship_fields)?,
            },
        });
        Ok(())
    }

    /// Starts the next sheet with the cells that `XlsxCells` has of `sheet`. `formats` has three
    /// numbers for each pair that its `columnStyles` gives: the pair and its place in the file's
    /// formats. `merged` has four numbers for each merged area. The other three name cells that the
    /// file shows in another way than the store, as `cells` has them; kind 5 changes only the format.
    #[wasm_bindgen(js_name = startSheet)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: JavaScript passes plain arguments, and a list of texts comes as a `Vec`"
    )]
    pub fn start_sheet(
        &mut self,
        sheet: u32,
        formats: &[u32],
        merged: &[u32],
        places: &[u32],
        numbers: &[f64],
        texts: Vec<String>,
    ) -> Result<(), JsValue> {
        let (areas, _) = merged.as_chunks::<4>();
        let (pairs, _) = formats.as_chunks::<3>();

        let options = SheetOptions {
            formats: pairs
                .iter()
                .map(|&[column, style, format]| ((column, style), format))
                .collect(),
            merged: areas
                .iter()
                .map(|area| parse_area(area))
                .collect::<Result<_, JsError>>()?,
            replaced: replaced_cells(places, numbers, &texts)?,
        };

        let export = SheetExport::new(sheet, options);
        self.open_sheet(Some(export))
    }

    /// Starts the next sheet with cells that no store has, which `cells` then writes.
    #[wasm_bindgen(js_name = startPlainSheet)]
    pub fn start_plain_sheet(&mut self) -> Result<(), JsValue> {
        self.open_sheet(None)
    }

    /// Writes up to `count` more rows that have cells; false after the last one. `spell` gives a
    /// formula's text another form, for a linked workbook or a measure, or `undefined`.
    #[wasm_bindgen(js_name = rows)]
    pub fn rows(
        &mut self,
        cells: &XlsxCells,
        store: &CellStore,
        count: usize,
        spell: Option<Function>,
    ) -> Result<bool, JsValue> {
        let Stage::InSheet(sheet) = &mut self.stage else {
            return Err(misuse("an open sheet"));
        };
        let OpenSheet {
            writer,
            export: Some(export),
        } = &mut **sheet
        else {
            return Err(misuse("a sheet of a store"));
        };

        let mut speller = Speller {
            spell: spell.as_ref(),
            failure: None,
        };
        let has_more = export
            .rows(&store.0, writer, &mut speller)
            .write(&mut cells.0.borrow_mut(), count)
            .map_err(failure)?;
        match speller.failure {
            Some(thrown) => Err(thrown),
            None => Ok(has_more),
        }
    }

    /// How many cells of the store the open sheet has so far.
    #[wasm_bindgen(js_name = cellCount)]
    #[must_use]
    pub fn cell_count(&self) -> usize {
        let Stage::InSheet(sheet) = &self.stage else {
            return 0;
        };
        sheet.export.as_ref().map_or(0, SheetExport::cell_count)
    }

    /// Writes cells of a plain sheet. `places` has four numbers for each, by row and column: its row,
    /// its column, its format in the file, and its kind: 0 for a number, 1 for TRUE or FALSE, 2 for a
    /// text, 3 for an error, 4 for a blank cell. `texts` has one for each text and error.
    #[wasm_bindgen(js_name = cells)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: a list of texts comes as a `Vec`"
    )]
    pub fn cells(
        &mut self,
        places: &[u32],
        numbers: &[f64],
        texts: Vec<String>,
    ) -> Result<(), JsValue> {
        let Stage::InSheet(sheet) = &mut self.stage else {
            return Err(misuse("an open sheet"));
        };

        for cell in replaced_cells(places, numbers, &texts)? {
            let (row, column) = cell.at;
            let known = Row::new(row).zip(Col::new(column));
            let place = known.ok_or_else(|| misuse("a cell of a sheet"))?;
            let at = CellPos {
                row: place.0,
                col: place.1,
            };
            let value = cell
                .value
                .as_ref()
                .map_or(WrittenValue::Blank, written_value);
            let mut written = WrittenCell::new(at, value);
            written.style = cell.format;
            sheet.writer.write_cell(&written).map_err(failure)?;
        }

        Ok(())
    }

    /// Ends the open sheet.
    #[wasm_bindgen(js_name = finishSheet)]
    pub fn finish_sheet(&mut self) -> Result<(), JsValue> {
        let Stage::InSheet(sheet) = self.take_stage() else {
            return Err(misuse("an open sheet"));
        };
        let OpenSheet { writer, export } = *sheet;

        self.problems.extend(export.map(SheetExport::into_problems));
        self.stage = Stage::BetweenSheets(Box::new(writer.finish().map_err(failure)?));
        Ok(())
    }

    /// Adds a part that was made elsewhere, such as a chart. Its relationships are those of
    /// `finish`; those of `kept` have their id for a name, because the part has it
    /// already.
    #[wasm_bindgen(js_name = addPart)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: a list of texts comes as a `Vec`"
    )]
    pub fn add_part(
        &mut self,
        name: String,
        content_type: String,
        relationship_fields: Vec<String>,
        kept: Vec<String>,
        bytes: &[u8],
    ) -> Result<(), JsValue> {
        self.start()?;
        let Stage::BetweenSheets(workbook) = self.take_stage() else {
            return Err(misuse("no open sheet"));
        };

        let part = ExtraPart {
            name,
            content_type,
            relationships: relationships(&relationship_fields)?,
            kept_relationships: kept_relationships(&kept)?,
        };
        self.stage =
            Stage::BetweenSheets(Box::new(workbook.add_part(part, bytes).map_err(failure)?));
        Ok(())
    }

    /// Adds a part as the opened file had it, compressed. `checksum` and `size` are those of the
    /// inflated bytes, which the caller has checked. `kept` is as for `addPart`.
    #[wasm_bindgen(js_name = copyPart)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: a list of texts comes as a `Vec`"
    )]
    pub fn copy_part(
        &mut self,
        name: &str,
        content_type: &str,
        kept: Vec<String>,
        data: &[u8],
        checksum: u32,
        size: u32,
    ) -> Result<(), JsValue> {
        self.start()?;
        let Stage::BetweenSheets(workbook) = self.take_stage() else {
            return Err(misuse("no open sheet"));
        };

        let bytes = DeflatedBytes {
            data,
            checksum,
            inflated_bytes: size,
        };
        let copied = workbook.copy_part(name, content_type, kept_relationships(&kept)?, bytes);
        self.stage = Stage::BetweenSheets(Box::new(copied.map_err(failure)?));
        Ok(())
    }

    /// The bytes since the last call.
    #[wasm_bindgen(js_name = take)]
    #[must_use]
    pub fn take(&self) -> Vec<u8> {
        self.output.0.take()
    }

    /// What the finished sheets of a store couldn't keep in the file, as JSON: a list of problems for
    /// each. Empty the second time.
    #[wasm_bindgen(js_name = takeProblems)]
    pub fn take_problems(&mut self) -> String {
        let finished = std::mem::take(&mut self.problems);
        problems_answer(finished.iter().map(FileProblems::as_slice))
    }

    /// Ends the file. Its last bytes are there for `take`.
    /// `pieces` are elements of `workbook.xml`: the views, linked workbooks, names, the attributes of
    /// `<calcPr>`, and what follows it. In them, `\u{1}name\u{1}` becomes the id of the relationship
    /// of that name. `of_package` has the relationships of the package itself.
    #[wasm_bindgen(js_name = finish)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: a list of texts comes as a `Vec`"
    )]
    pub fn finish(
        &mut self,
        mut pieces: Vec<String>,
        relationship_fields: Vec<String>,
        of_package: Vec<String>,
    ) -> Result<(), JsValue> {
        self.start()?;
        let Stage::BetweenSheets(mut workbook) = self.take_stage() else {
            return Err(misuse("no open sheet"));
        };

        workbook.set_pieces(WorkbookPieces {
            views: piece(&mut pieces, 0),
            external_references: piece(&mut pieces, 1),
            names: piece(&mut pieces, 2),
            calculation: piece(&mut pieces, 3),
            after_calculation: piece(&mut pieces, 4),
            relationships: relationships(&relationship_fields)?,
            of_package: relationships(&of_package)?,
        });
        workbook.finish().map_err(failure)?;
        Ok(())
    }
}

impl XlsxExport {
    fn formats(&mut self) -> Result<&mut NewFormats, JsValue> {
        Ok(match &mut self.stage {
            Stage::Description(workbook) => &mut workbook.formats,
            Stage::BetweenSheets(workbook) => workbook.formats(),
            Stage::InSheet(sheet) => sheet.writer.formats(),
            Stage::Over => return Err(misuse("a file that isn't over")),
        })
    }

    const fn take_stage(&mut self) -> Stage {
        std::mem::replace(&mut self.stage, Stage::Over)
    }

    /// Ends the description, once.
    fn start(&mut self) -> Result<(), JsValue> {
        self.stage = match self.take_stage() {
            Stage::Description(workbook) => {
                let output = self.output.clone();
                Stage::BetweenSheets(Box::new(workbook.write_to(output).map_err(failure)?))
            }
            later @ (Stage::BetweenSheets(_) | Stage::InSheet(_) | Stage::Over) => later,
        };
        Ok(())
    }

    fn open_sheet(&mut self, export: Option<SheetExport>) -> Result<(), JsValue> {
        self.start()?;
        let Stage::BetweenSheets(workbook) = self.take_stage() else {
            return Err(misuse("no open sheet"));
        };
        let writer = workbook.start_sheet().map_err(failure)?;
        self.stage = Stage::InSheet(Box::new(OpenSheet { writer, export }));
        Ok(())
    }
}
