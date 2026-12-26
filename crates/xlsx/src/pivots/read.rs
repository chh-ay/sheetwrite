//! Turns the two parts of a pivot into the document's pivot. What the document can't hold is an
//! obstacle for the whole pivot, or a refresh would show other numbers than Excel.

mod fields;
mod filters;
mod groupings;
mod layout;
mod values;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{name_key, sheet_name_key, Area, CellPos, Col, Row};
use sheetwrite_document::{
    DefinedName, FormatCode, NameTarget, ObjectId, Pivot, PivotAxes, PivotAxis, PivotAxisPosition,
    PivotCaption, PivotFieldId, PivotFieldSource, PivotFields, PivotForm, PivotOwnText,
    PivotSheetColumn, PivotSource, PivotStyle, SheetArea, SheetCell, SheetId, Table, Tabs,
};

use self::fields::FilePivotFields;
use self::layout::SharedLayout;
use super::cache::{FileCache, FileSource};
use super::table::{AxisPlace, FileStyle, FileTable};
use super::PivotObstacle;

/// What was read, or why the pivot can't be.
type Read<T> = Result<T, PivotObstacle>;

const DEFAULT_STYLE: &str = "PivotStyleLight16";
/// Each report filter beside another one has its name, its value and a blank column.
const FILTER_COLUMN_COUNT: usize = 3;

/// What a pivot of the file can read.
#[derive(Debug, Clone, Copy)]
pub struct PivotSources<'w> {
    pub tabs: &'w Tabs,
    pub tables: &'w [Table],
    /// Of the workbook, not of a sheet.
    pub names: &'w [DefinedName],
}

#[derive(Debug)]
pub struct ReadPivot {
    pub pivot: Pivot,
    /// Cells that the pivot fills, which have no values of their own.
    pub body: Area,
    pub report_filters: Option<Area>,
}

/// Where the values of a pivot's source stand.
struct KnownSource {
    source: PivotSource,
    columns: Vec<PivotFieldSource>,
}

/// `number_format` gives the code of a format's number in the file, `None` for General.
pub(super) fn read_pivot(
    (table, cache): (&FileTable, &FileCache),
    start: (&SheetId, ObjectId),
    sources: PivotSources<'_>,
    number_format: impl Fn(u32) -> Option<FormatCode>,
) -> Read<ReadPivot> {
    let name = PivotCaption::new(&table.name).ok_or(PivotObstacle::NoName)?;
    let KnownSource { source, columns } = sources.find(&cache.source)?;
    if table.fields.len() != cache.fields.len() {
        return Err(PivotObstacle::OtherFields);
    }

    let fields = FilePivotFields::new(table, cache, &columns)?;
    let values = values::read_values(&fields, number_format)?;
    let axes = PivotAxes {
        report_filters: fields.axis(&table.report_filter_places())?,
        rows: fields.axis(&table.rows)?,
        columns: fields.axis(&table.columns)?,
    };
    let filters = filters::read_filters(&fields, &values)?;
    let settings = fields.with_settings(&values)?;
    let used = |id: &PivotFieldId| {
        [&axes.report_filters, &axes.rows, &axes.columns]
            .iter()
            .any(|axis| axis.as_slice().contains(id))
            || filters.get(id).is_some()
            || values::reads_field(&values, id)
    };
    let kept = fields::used_ones(settings, used);

    let body = table.body.ok_or(PivotObstacle::NoPlace)?;
    let (sheet_id, id) = start;
    let layout = SharedLayout::of(table);
    let options = &table.options;
    let text = |written: &Option<String>| PivotOwnText::new(written.as_deref()?);
    let pivot = Pivot {
        id,
        name,
        source,
        start_cell: SheetCell {
            sheet_id: sheet_id.clone(),
            cell: first_cell(table, body),
        },
        fields: PivotFields::new(kept).ok_or(PivotObstacle::TooLarge)?,
        filters,
        axes,
        values,
        form: Some(layout.form).filter(|form| *form != PivotForm::Compact),
        subtotals: layout.subtotals,
        repeats_labels: options.repeats_labels,
        has_blank_line_after_items: layout.has_blank_lines,
        indent: None,
        has_values_on_rows: table.rows.contains(&AxisPlace::Values),
        values_position: values_position(table),
        hides_grand_total_row: options.hides_grand_total_row,
        hides_grand_total_column: options.hides_grand_total_column,
        hides_field_headers: options.hides_field_headers,
        hides_expand_buttons: options.hides_expand_buttons,
        row_header: text(&options.row_header),
        column_header: text(&options.column_header),
        empty_text: text(&options.empty_text),
        error_text: text(&options.error_text),
        keeps_column_widths: options.keeps_column_widths,
        resets_formats: options.resets_formats,
        hides_details: options.hides_details,
        style: style_of(table.style.as_ref()),
    };
    Ok(ReadPivot {
        pivot,
        body,
        report_filters: report_filter_area(table, body),
    })
}

impl PivotSources<'_> {
    fn find(self, source: &FileSource) -> Read<KnownSource> {
        match source {
            FileSource::Other => Err(PivotObstacle::OtherSource),
            FileSource::OtherWorkbook => Err(PivotObstacle::OtherWorkbook),
            FileSource::Name(name) => self.named(name),
            FileSource::Cells { sheet_name, area } => {
                let written = sheet_name.as_ref().zip(*area);
                let (name, own_area) = written.ok_or(PivotObstacle::NoSourceArea)?;
                let known = self.tabs.sheet_id_of_name_key(&sheet_name_key(name));
                let sheet_id = known.ok_or(PivotObstacle::MissingSourceSheet)?.clone();
                Ok(KnownSource::cells(SheetArea {
                    sheet_id,
                    area: own_area,
                }))
            }
        }
    }

    fn named(self, name: &str) -> Read<KnownSource> {
        let key = name_key(name);
        let mut tables = self.tables.iter();
        if let Some(table) = tables.find(|table| name_key(table.name.as_str()) == key) {
            let columns = table.columns.as_slice().iter();
            return Ok(KnownSource {
                source: PivotSource::Table(table.id.clone()),
                columns: columns
                    .map(|column| PivotFieldSource::TableColumn(column.id.clone()))
                    .collect(),
            });
        }

        let mut names = self.names.iter();
        let known = names.find(|own| name_key(own.name.as_str()) == key);
        match known.map(|own| &own.target) {
            Some(NameTarget::Cells(cells)) => Ok(KnownSource::cells(cells.clone())),
            Some(NameTarget::Formula(_)) | None => Err(PivotObstacle::UnknownSourceName),
        }
    }
}

impl KnownSource {
    fn cells(cells: SheetArea) -> Self {
        let (first, last) = (cells.area.first().col, cells.area.last().col);
        let all = (first.index()..=last.index()).filter_map(Col::new);
        let sources = all.map(|column| {
            PivotFieldSource::CellsColumn(PivotSheetColumn {
                sheet_id: cells.sheet_id.clone(),
                column,
            })
        });
        let columns = sources.collect();
        Self {
            source: PivotSource::Cells(cells),
            columns,
        }
    }
}

impl FileTable {
    fn report_filter_places(&self) -> Vec<AxisPlace> {
        let filters = self.report_filters.iter();
        filters
            .map(|filter| AxisPlace::Field(filter.field))
            .collect()
    }
}

/// A pivot starts with its report filters and the blank row below them.
fn first_cell(table: &FileTable, body: Area) -> CellPos {
    let first = body.first();
    let above = match table.report_filters.len() {
        0 => 0,
        count => u32_from_usize(count) + 1,
    };
    let row = first.row.index().checked_sub(above).and_then(Row::new);
    CellPos {
        row: row.unwrap_or(first.row),
        col: first.col,
    }
}

/// `None` for a pivot whose output isn't in the file, such as one that Excel makes when it opens
/// the file.
fn report_filter_area(table: &FileTable, body: Area) -> Option<Area> {
    let is_shown = body.first() != body.last();
    if !is_shown || table.filter_row_count == 0 || table.report_filters.is_empty() {
        return None;
    }

    let first = body.first();
    let last_row = first.row.index().checked_sub(2)?;
    let more_rows = u32::try_from(table.filter_row_count - 1).ok()?;
    let width = FILTER_COLUMN_COUNT.checked_mul(table.filter_column_count)?;
    let more_columns = u32::try_from(width.checked_sub(2)?).ok()?;
    let top = CellPos {
        row: Row::new(last_row.saturating_sub(more_rows))?,
        col: first.col,
    };
    let bottom = CellPos {
        row: Row::new(last_row)?,
        col: Col::new(first.col.index() + more_columns)?,
    };
    Some(Area::new(top, bottom))
}

/// `None` when the values are innermost, or there is at most one.
fn values_position(table: &FileTable) -> Option<PivotAxisPosition> {
    let place_in = |axis: &[AxisPlace]| {
        let place = axis.iter().position(|field| *field == AxisPlace::Values)?;
        (place + 1 < axis.len()).then_some(place)
    };
    let place = place_in(&table.rows).or_else(|| place_in(&table.columns))?;
    PivotAxisPosition::new(u16::try_from(place).ok()?)
}

fn style_of(style: Option<&FileStyle>) -> Option<PivotStyle> {
    let found = style.map_or_else(
        || plain_style(None),
        |written| PivotStyle {
            name: written.name.as_deref().and_then(PivotCaption::new),
            hides_row_headers: !written.has_row_headers,
            hides_column_headers: !written.has_column_headers,
            has_banded_rows: written.has_banded_rows,
            has_banded_columns: written.has_banded_columns,
        },
    );
    (found != plain_style(Some(DEFAULT_STYLE))).then_some(found)
}

fn plain_style(name: Option<&str>) -> PivotStyle {
    PivotStyle {
        name: name.and_then(PivotCaption::new),
        hides_row_headers: false,
        hides_column_headers: false,
        has_banded_rows: false,
        has_banded_columns: false,
    }
}

impl FilePivotFields<'_> {
    fn axis(&self, places: &[AxisPlace]) -> Read<PivotAxis> {
        let fields = places.iter().filter_map(|place| match place {
            AxisPlace::Values => None,
            AxisPlace::Field(at) => Some(self.on_axis(*at).map(|field| field.id.clone())),
        });
        PivotAxis::new(fields.collect::<Read<_>>()?).ok_or(PivotObstacle::TooLarge)
    }
}
