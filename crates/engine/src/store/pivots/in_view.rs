//! What the visible part of a sheet shows of its pivots, besides their values.

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    BuiltInFormat, NumberFormat, ObjectId, ObjectScope, ObjectType, Pivot as DocumentPivot,
    PivotValueId, PivotValueSource, SheetId,
};

use super::from_document::pivot_of;
use super::{Pivot, SourceRef};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::pivot::{CellArea, CellPath, PivotCache, PivotLayout, GROUP_FIELD_BASE};
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::CellKey;

/// In the order in which they are shown: a sorted view has its rows in any order, and hidden rows
/// and columns are missing.
#[derive(Clone, Copy, Debug)]
pub struct VisibleCells<'v> {
    pub rows: &'v [Row],
    pub columns: &'v [Col],
}

impl<'v> VisibleCells<'v> {
    fn has_some_of(self, shown: SpillRange) -> bool {
        self.rows_in(shown).next().is_some() && self.columns_in(shown).next().is_some()
    }

    /// Those in `shown`, each with its place among all.
    fn rows_in(self, shown: SpillRange) -> impl Iterator<Item = (usize, Row)> + 'v {
        let rows = self.rows.iter().copied().enumerate();
        rows.filter(move |(_, row)| (shown.anchor.0..=shown.row_end).contains(&row.index()))
    }

    /// Those in `shown`, each with its place among all.
    fn columns_in(self, shown: SpillRange) -> impl Iterator<Item = (usize, Col)> + 'v {
        let columns = self.columns.iter().copied().enumerate();
        columns
            .filter(move |(_, column)| (shown.anchor.1..=shown.col_end).contains(&column.index()))
    }

    /// Those in `shown`, each with its place among all, row by row.
    fn cells_in(self, shown: SpillRange) -> impl Iterator<Item = (usize, CellKey)> + 'v {
        self.rows_in(shown).flat_map(move |(row_at, row)| {
            let first = row_at * self.columns.len();
            let columns = self.columns_in(shown);
            columns.map(move |(at, column)| (first + at, (row.index(), column.index())))
        })
    }
}

/// The number formats that pivots give to cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotFormats {
    /// Each one once.
    pub formats: Vec<NumberFormat>,
    /// For each cell that was asked for, row by row: its place in `formats`.
    pub places: Vec<Option<u32>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotInView {
    pub pivot_id: ObjectId,
    /// The whole output.
    pub area: Area,
    /// With the report filters.
    pub header_row_count: u32,
    /// With the blank row below them.
    pub report_filter_row_count: u32,
    pub label_column_count: u32,
    /// Of the visible rows below the header, in the order shown.
    pub row_depths: Vec<PivotRowDepth>,
    /// In the visible cells. There are none when the pivot hides them.
    pub buttons: Vec<PivotButton>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PivotRowDepth {
    pub row: Row,
    /// Which row field the row belongs to, counted from 1. The grand total has 0.
    pub depth: u32,
}

/// Shows or hides what is in an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PivotButton {
    pub cell: CellPos,
    pub is_collapsed: bool,
    /// Of the item's field on its axis, counted from 1.
    pub depth: u32,
}

/// Of each field on an axis and of each value, as the plan counts them.
struct OwnFormats {
    rows: Vec<Option<NumberFormat>>,
    columns: Vec<Option<NumberFormat>>,
    values: Vec<Option<NumberFormat>>,
}

impl CellStore {
    /// A label takes the format of its source column, a value that of its value field. `None` when
    /// no pivot formats any of the cells, as on nearly every sheet.
    pub fn pivot_formats(
        &self,
        sheet_id: &SheetId,
        cells: VisibleCells<'_>,
    ) -> Option<PivotFormats> {
        let mut found = PivotFormats {
            formats: Vec::new(),
            places: Vec::new(),
        };

        for (of_document, pivot, shown) in self.shown_pivots_on(sheet_id) {
            if !cells.has_some_of(shown) {
                continue;
            }
            let Some(own) = self.own_formats(of_document, pivot) else {
                continue;
            };
            let Some((cache, layout)) = self.answers_of(pivot) else {
                continue;
            };
            let count = cells.rows.len() * cells.columns.len();
            found.places.resize(count, None);
            for (place, cell) in cells.cells_in(shown) {
                let format = own.of_cell(&path_of(cache, layout, shown, cell));
                let known = format.map(|own_format| place_of(&mut found.formats, own_format));
                found.places[place] = known.or(found.places[place]);
            }
        }
        (!found.formats.is_empty()).then_some(found)
    }

    /// Those that have some of the cells.
    pub fn pivots_in_view(&self, sheet_id: &SheetId, cells: VisibleCells<'_>) -> Vec<PivotInView> {
        let pivots = self.shown_pivots_on(sheet_id);
        let seen = pivots.filter(|&(_, _, shown)| cells.has_some_of(shown));
        seen.filter_map(|(of_document, pivot, shown)| {
            let (cache, layout) = self.answers_of(pivot)?;
            Some(pivot_in_view(of_document, (cache, layout), shown, cells))
        })
        .collect()
    }

    /// Those of the document that show no error, with their output.
    fn shown_pivots_on<'s>(
        &'s self,
        sheet_id: &'s SheetId,
    ) -> impl Iterator<Item = (&'s DocumentPivot, &'s Pivot, SpillRange)> {
        let objects = self.document().objects();
        let pivots = objects.iter(&ObjectScope::Workbook, ObjectType::Pivot);
        let on_sheet = pivots
            .filter_map(pivot_of)
            .filter(move |pivot| pivot.start_cell.sheet_id == *sheet_id);
        on_sheet.filter_map(|of_document| {
            let pivot = self.pivot_in_cells(of_document.id.as_str())?;
            let shown = pivot.attempt.filter(|_| pivot.error().is_none())?;
            Some((of_document, pivot, shown))
        })
    }

    /// `None` when all are General.
    fn own_formats(&self, of_document: &DocumentPivot, pivot: &Pivot) -> Option<OwnFormats> {
        let definition = &pivot.calculation.built_from.plan.definition;
        let of_source = |fields: &[usize]| -> Vec<_> {
            fields
                .iter()
                .map(|&field| self.source_format(pivot, field))
                .collect()
        };
        let values = definition.ids.values.iter();
        let own = OwnFormats {
            rows: of_source(&definition.rows),
            columns: of_source(&definition.columns),
            values: values.map(|id| value_format(of_document, id)).collect(),
        };

        let mut all = own.rows.iter().chain(&own.columns).chain(&own.values);
        all.any(Option::is_some).then_some(own)
    }

    /// Of the first value of a source column. The items of a group are texts, such as "Jan".
    fn source_format(&self, pivot: &Pivot, field: usize) -> Option<NumberFormat> {
        if field >= GROUP_FIELD_BASE {
            return None;
        }

        let rows = self.model_rows();
        if let SourceRef::Model { fields, .. } = &pivot.calculation.built_from.plan.source {
            return rows.format_of_column(fields.get(field)?);
        }
        let source = pivot.calculation.source?;
        rows.format_at(
            source.sheet,
            source.first,
            source.col_start + u32_from_usize(field),
        )
    }
}

fn pivot_in_view(
    of_document: &DocumentPivot,
    (cache, layout): (&PivotCache, &PivotLayout),
    shown: SpillRange,
    cells: VisibleCells<'_>,
) -> PivotInView {
    let (first_row, first_column) = shown.anchor;
    let mut row_depths = Vec::new();
    let mut buttons = Vec::new();
    for (_, row) in cells.rows_in(shown) {
        let line = usize_from_u32(row.index() - first_row);
        let below_header = line.checked_sub(layout.header_rows);
        let depth = below_header.and_then(|at| cache.row_depth(layout, at));
        row_depths.extend(depth.map(|of_row| PivotRowDepth { row, depth: of_row }));
        if of_document.hides_expand_buttons {
            continue;
        }

        for button in cache.expand_buttons(layout, line..line + 1) {
            let mut columns = cells.columns.iter();
            let visible = columns.find(|column| column.index() == first_column + button.column);
            buttons.extend(visible.map(|&column| PivotButton {
                cell: CellPos { row, col: column },
                is_collapsed: button.is_collapsed,
                depth: button.depth,
            }));
        }
    }

    PivotInView {
        pivot_id: of_document.id.clone(),
        area: area_of(shown),
        header_row_count: u32_from_usize(layout.header_rows),
        report_filter_row_count: u32_from_usize(layout.page_rows),
        label_column_count: u32_from_usize(layout.label_cols),
        row_depths,
        buttons,
    }
}

impl OwnFormats {
    fn of_cell(&self, path: &CellPath) -> Option<&NumberFormat> {
        match path.area {
            CellArea::RowLabel | CellArea::ColumnLabel => {
                let (is_on_rows, depth) = path.field?;
                let fields = if is_on_rows {
                    &self.rows
                } else {
                    &self.columns
                };
                fields[usize_from_u32(depth) - 1].as_ref()
            }
            CellArea::Value => self.values[path.slot?].as_ref(),
            CellArea::Outside
            | CellArea::Page
            | CellArea::RowHeader
            | CellArea::ColumnHeader
            | CellArea::ValueHeader
            | CellArea::Blank => None,
        }
    }
}

/// Its own, else `0.00%` for a share, which Excel sets when somebody chooses one.
fn value_format(pivot: &DocumentPivot, id: &PivotValueId) -> Option<NumberFormat> {
    let value = pivot.values.get(id)?;
    if let Some(code) = &value.number_format {
        return Some(NumberFormat::Code(code.clone()));
    }

    let PivotValueSource::Field(summary) = &value.source else {
        return None;
    };
    let is_share = summary.shown_as.as_ref()?.is_share();
    let percent = || BuiltInFormat::new(10).map(NumberFormat::BuiltIn);
    is_share.then(percent)?
}

#[expect(
    clippy::expect_used,
    reason = "a pivot without its area would vanish without a word"
)]
pub(super) fn area_of(shown: SpillRange) -> Area {
    let corner = |row: u32, column: u32| CellPos {
        row: Row::new(row).expect("an output ends on the sheet"),
        col: Col::new(column).expect("an output ends on the sheet"),
    };
    let (first_row, first_column) = shown.anchor;
    Area::new(
        corner(first_row, first_column),
        corner(shown.row_end, shown.col_end),
    )
}

fn path_of(
    cache: &PivotCache,
    layout: &PivotLayout,
    shown: SpillRange,
    (row, column): CellKey,
) -> CellPath {
    let (first_row, first_column) = shown.anchor;
    let row_place = usize_from_u32(row - first_row);
    cache.cell_path(layout, row_place, usize_from_u32(column - first_column))
}

fn place_of(formats: &mut Vec<NumberFormat>, format: &NumberFormat) -> u32 {
    let known = formats.iter().position(|one| one == format);
    let place = known.unwrap_or_else(|| {
        formats.push(format.clone());
        formats.len() - 1
    });
    u32_from_usize(place)
}
