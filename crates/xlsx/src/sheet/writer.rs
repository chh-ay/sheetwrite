//! Writes a worksheet part as its rows and cells arrive. The XML is built in
//! one buffer that is handed to the deflater every 64 KiB, so a sheet of any
//! size is written in constant memory.

use super::{Cell, Formula, FormulaKind, Row, SheetEvent, SheetSink, Value};
use crate::error::{FormatFault, Result};
use crate::io::Output;
use crate::number::{push_number, push_whole, NumberText};
use crate::record::Children;
use crate::reference::{push_cell, push_range, CellRange};
use crate::schema::XML_DECLARATION;
use crate::worksheet::Worksheet;
use crate::xml::markup::Markup;
use crate::xml::text::push_escaped;
use crate::zip::writer::ZipWriter;

/// The buffer goes to the deflater once it holds this much.
const FLUSH_BYTES: usize = 64 * 1024;

/// A worksheet part being written; a [`SheetSink`].
pub struct SheetWriter<'a, O> {
    zip: &'a mut ZipWriter<O>,
    xml: Vec<u8>,
    worksheet: Worksheet,
    /// The range the sheet's cells lie in; one that arrives after the first row is left out.
    dimension: Option<CellRange>,
    /// Whether `<sheetData>` is open: what precedes it can no longer be written.
    in_sheet_data: bool,
    /// The index of the open `<row>`.
    open_row: Option<u32>,
    /// The first row and, in the open row, the first column still to write.
    next_row: u32,
    next_column: u32,
    number_text: NumberText,
}

impl<O> std::fmt::Debug for SheetWriter<'_, O> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SheetWriter")
            .field("open_row", &self.open_row)
            .finish_non_exhaustive()
    }
}

impl<'a, O: Output> SheetWriter<'a, O> {
    /// Starts the worksheet in the entry `zip` has open; numbers that are
    /// not whole are spelled by `number_text`.
    pub(crate) fn new(zip: &'a mut ZipWriter<O>, number_text: NumberText) -> Self {
        Self {
            zip,
            xml: Vec::with_capacity(FLUSH_BYTES + FLUSH_BYTES),
            worksheet: Worksheet::default(),
            dimension: None,
            in_sheet_data: false,
            open_row: None,
            next_row: 0,
            next_column: 0,
            number_text,
        }
    }

    /// Sets what the worksheet says besides its rows. What the format puts
    /// before the rows is written with the first of them, so a copy can
    /// describe the sheet once it has read that far.
    pub fn describe(&mut self, worksheet: Worksheet) {
        self.worksheet = worksheet;
    }

    /// Ends the worksheet and its entry.
    pub fn finish(mut self) -> Result<()> {
        self.close_row();
        self.open_sheet_data()?;
        self.xml.extend_from_slice(b"</sheetData></worksheet>");
        self.zip.write(&self.xml)?;
        self.zip.end()
    }

    /// Writes what comes before the rows, once.
    fn open_sheet_data(&mut self) -> Result<()> {
        if self.in_sheet_data {
            return Ok(());
        }
        self.in_sheet_data = true;
        let mut opening = std::mem::take(&mut self.xml);
        opening.extend_from_slice(XML_DECLARATION.as_bytes());
        let mut markup = Markup::after(opening, self.number_text);
        let worksheet = &self.worksheet;
        worksheet.namespaces.push_root("worksheet", &mut markup)?;
        worksheet
            .properties
            .push_children("sheetPr", None, &mut markup)?;
        if let Some(range) = self.dimension {
            let mut element = b"<dimension ref=\"".to_vec();
            push_range(&mut element, range);
            element.extend_from_slice(b"\"/>");
            markup.raw(&element);
        }
        // Without a view, Excel halves the row heights the file sets.
        markup.raw(b"<sheetViews><sheetView workbookViewId=\"0\"/></sheetViews>");
        worksheet.head.push_fields(&mut markup)?;
        self.xml = markup.finish();
        self.xml.extend_from_slice(b"<sheetData>");
        Ok(())
    }

    fn close_row(&mut self) {
        if self.open_row.take().is_some() {
            self.xml.extend_from_slice(b"</row>");
        }
    }

    fn open_row(&mut self, row: &Row) -> Result<()> {
        if row.index < self.next_row {
            return Err(FormatFault::Order.into());
        }
        self.close_row();
        self.open_sheet_data()?;
        if self.xml.len() >= FLUSH_BYTES {
            self.zip.write(&self.xml)?;
            self.xml.clear();
        }
        self.open_row = Some(row.index);
        self.next_row = row.index.saturating_add(1);
        self.next_column = 0;
        push_row_tag(&mut self.xml, row, self.number_text)
    }
}

impl<O: Output> SheetSink for SheetWriter<'_, O> {
    fn event(&mut self, event: &SheetEvent<'_>) -> Result<()> {
        match event {
            SheetEvent::Dimension(range) => {
                self.dimension = Some(*range);
                Ok(())
            }
            SheetEvent::Row(row) => self.open_row(row),
            SheetEvent::Cell(cell) => self.write_cell(cell),
        }
    }
}

impl<O: Output> SheetWriter<'_, O> {
    fn write_cell(&mut self, cell: &Cell<'_>) -> Result<()> {
        if self.open_row != Some(cell.address.row) {
            self.open_row(&Row::plain(cell.address.row))?;
        }
        if cell.address.column < self.next_column {
            return Err(FormatFault::Order.into());
        }
        self.next_column = cell.address.column.saturating_add(1);
        push_cell_element(&mut self.xml, cell, self.number_text)
    }
}

fn push_attribute(xml: &mut Vec<u8>, name: &[u8], value: u32) {
    xml.extend_from_slice(name);
    push_whole(xml, u64::from(value));
    xml.push(b'"');
}

fn push_row_tag(xml: &mut Vec<u8>, row: &Row, number_text: NumberText) -> Result<()> {
    xml.extend_from_slice(b"<row r=\"");
    push_whole(xml, u64::from(row.index) + 1);
    xml.push(b'"');
    if let Some(style) = row.style {
        push_attribute(xml, b" s=\"", style);
    }
    if row.custom_format {
        xml.extend_from_slice(b" customFormat=\"1\"");
    }
    if let Some(height) = row.height {
        xml.extend_from_slice(b" ht=\"");
        push_number(xml, height, number_text)?;
        xml.push(b'"');
    }
    if row.custom_height {
        xml.extend_from_slice(b" customHeight=\"1\"");
    }
    if row.hidden {
        xml.extend_from_slice(b" hidden=\"1\"");
    }
    if row.outline_level > 0 {
        push_attribute(xml, b" outlineLevel=\"", u32::from(row.outline_level));
    }
    if row.collapsed {
        xml.extend_from_slice(b" collapsed=\"1\"");
    }
    xml.push(b'>');
    Ok(())
}

fn push_cell_element(xml: &mut Vec<u8>, cell: &Cell<'_>, number_text: NumberText) -> Result<()> {
    xml.extend_from_slice(b"<c r=\"");
    push_cell(xml, cell.address);
    xml.push(b'"');
    if let Some(style) = cell.style {
        push_attribute(xml, b" s=\"", style);
    }
    let type_attribute: &[u8] = match cell.value {
        Value::Blank | Value::Number(_) => b"",
        Value::Boolean(_) => b" t=\"b\"",
        Value::SharedString(_) => b" t=\"s\"",
        Value::InlineString(_) => b" t=\"inlineStr\"",
        Value::Text(_) => b" t=\"str\"",
        Value::Error(_) => b" t=\"e\"",
        Value::Date(_) => b" t=\"d\"",
    };
    xml.extend_from_slice(type_attribute);
    if cell.cell_metadata > 0 {
        push_attribute(xml, b" cm=\"", cell.cell_metadata);
    }
    if cell.value_metadata > 0 {
        push_attribute(xml, b" vm=\"", cell.value_metadata);
    }
    if cell.formula.is_none() && cell.value == Value::Blank {
        xml.extend_from_slice(b"/>");
        return Ok(());
    }
    xml.push(b'>');
    if let Some(formula) = &cell.formula {
        push_formula(xml, formula);
    }
    push_value(xml, &cell.value, number_text)?;
    xml.extend_from_slice(b"</c>");
    Ok(())
}

fn push_formula(xml: &mut Vec<u8>, formula: &Formula<'_>) {
    xml.extend_from_slice(b"<f");
    let kind: &[u8] = match formula.kind {
        FormulaKind::Normal | FormulaKind::Unknown => b"",
        FormulaKind::Array => b" t=\"array\"",
        FormulaKind::Shared(_) => b" t=\"shared\"",
        FormulaKind::DataTable => b" t=\"dataTable\"",
    };
    xml.extend_from_slice(kind);
    if let Some(range) = formula.range {
        xml.extend_from_slice(b" ref=\"");
        push_range(xml, range);
        xml.push(b'"');
    }
    if let FormulaKind::Shared(index) = formula.kind {
        push_attribute(xml, b" si=\"", index);
    }
    if formula.always {
        // Excel marks an array formula twice: as an array and as a cell's formula.
        if formula.kind == FormulaKind::Array {
            xml.extend_from_slice(b" aca=\"1\"");
        }
        xml.extend_from_slice(b" ca=\"1\"");
    }
    if formula.text.is_empty() {
        xml.extend_from_slice(b"/>");
    } else {
        xml.push(b'>');
        push_escaped(xml, formula.text);
        xml.extend_from_slice(b"</f>");
    }
}

fn push_value(xml: &mut Vec<u8>, value: &Value<'_>, number_text: NumberText) -> Result<()> {
    let text = match *value {
        Value::Blank => return Ok(()),
        Value::InlineString(text) => {
            xml.extend_from_slice(b"<is><t xml:space=\"preserve\">");
            push_escaped(xml, text);
            xml.extend_from_slice(b"</t></is>");
            return Ok(());
        }
        Value::Number(number) => {
            xml.extend_from_slice(b"<v>");
            push_number(xml, number, number_text)?;
            ""
        }
        Value::Boolean(boolean) => {
            xml.extend_from_slice(b"<v>");
            if boolean {
                "1"
            } else {
                "0"
            }
        }
        Value::SharedString(index) => {
            xml.extend_from_slice(b"<v>");
            push_whole(xml, u64::from(index));
            ""
        }
        Value::Text(text) | Value::Error(text) | Value::Date(text) => {
            xml.extend_from_slice(b"<v>");
            text
        }
    };
    push_escaped(xml, text);
    xml.extend_from_slice(b"</v>");
    Ok(())
}
