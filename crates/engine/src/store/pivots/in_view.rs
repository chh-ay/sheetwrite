//! What the visible part of a sheet shows of its pivots, besides their values.

use std::ops::Range;

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    BuiltInFormat, NumberFormat, ObjectId, Pivot as DocumentPivot, PivotValueId, PivotValueSource,
    SheetId,
};

use super::{Pivot, SourceRef};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::pivot::{CellArea, CellPath, PivotCache, PivotLayout, GROUP_FIELD_BASE};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::CellKey;

/// Hidden rows aren't among them, so the rows are a list.
#[derive(Clone, Debug)]
pub struct VisibleCells<'r> {
    /// Ascending.
    pub rows: &'r [u32],
    pub columns: Range<u32>,
}

impl VisibleCells<'_> {
    /// Which places of `rows` are rows of `shown`.
    fn rows_in(&self, shown: SpillRange) -> Range<usize> {
        let first = self.rows.partition_point(|&row| row < shown.anchor.0);
        first..self.rows.partition_point(|&row| row <= shown.row_end)
    }

    /// Those in `shown`, each with its place among all, row by row.
    fn cells_in(&self, shown: SpillRange) -> impl Iterator<Item = (usize, CellKey)> + '_ {
        let Range { start, end } = self.columns;
        let columns = start.max(shown.anchor.1)..end.min(shown.col_end + 1);
        self.rows_in(shown).flat_map(move |at| {
            let first = at * self.columns.len();
            columns.clone().map(move |column| {
                let place = first + usize_from_u32(column - start);
                (place, (self.rows[at], column))
            })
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
    /// Of the visible rows below the header.
    pub row_depths: Vec<PivotRowDepth>,
    /// In the visible rows. There are none when the pivot hides them.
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
        cells: &VisibleCells<'_>,
    ) -> Option<PivotFormats> {
        let sheet = self.tabs.with_id(sheet_id)?;
        let mut found = PivotFormats {
            formats: Vec::new(),
            places: Vec::new(),
        };

        for (pivot, shown) in self.shown_pivots_on(sheet) {
            let mut seen = cells.cells_in(shown).peekable();
            if seen.peek().is_none() {
                continue;
            }
            let Some(((cache, layout), own)) = self.answers_of(pivot).zip(self.own_formats(pivot))
            else {
                continue;
            };
            let count = cells.rows.len() * cells.columns.len();
            found.places.resize(count, None);
            for (place, cell) in seen {
                let format = own.of_cell(&path_of(cache, layout, shown, cell));
                let known = format.map(|own_format| place_of(&mut found.formats, own_format));
                found.places[place] = known.or(found.places[place]);
            }
        }
        (!found.formats.is_empty()).then_some(found)
    }

    /// Those that have some of the cells.
    pub fn pivots_in_view(&self, sheet_id: &SheetId, cells: &VisibleCells<'_>) -> Vec<PivotInView> {
        let Some(sheet) = self.tabs.with_id(sheet_id) else {
            return Vec::new();
        };
        let pivots = self.shown_pivots_on(sheet);
        let seen = pivots.filter(|&(_, shown)| cells.cells_in(shown).next().is_some());
        seen.filter_map(|(pivot, shown)| {
            self.pivot_in_view(pivot, shown, &cells.rows[cells.rows_in(shown)])
        })
        .collect()
    }

    /// `seen` are the visible rows of its output, at least one.
    fn pivot_in_view(&self, pivot: &Pivot, shown: SpillRange, seen: &[u32]) -> Option<PivotInView> {
        let (cache, layout) = self.answers_of(pivot)?;
        let (first_row, first_column) = shown.anchor;
        let body = first_row + u32_from_usize(layout.header_rows);
        let row_depths = seen.iter().filter(|&&row| row >= body).filter_map(|&row| {
            Some(PivotRowDepth {
                row: Row::new(row)?,
                depth: cache.row_depth(layout, usize_from_u32(row - body))?,
            })
        });

        let from_first = |row: u32| usize_from_u32(row - first_row);
        let lines = from_first(*seen.first()?)..from_first(*seen.last()?) + 1;
        let listed = if self
            .pivot_of_document(&pivot.saved.id)?
            .hides_expand_buttons
        {
            Vec::new()
        } else {
            cache.expand_buttons(layout, lines)
        };
        let buttons = listed.into_iter().filter_map(|button| {
            let row = first_row + button.row;
            seen.binary_search(&row).ok()?;
            Some(PivotButton {
                cell: CellPos {
                    row: Row::new(row)?,
                    col: Col::new(first_column + button.column)?,
                },
                is_collapsed: button.is_collapsed,
                depth: button.depth,
            })
        });

        Some(PivotInView {
            pivot_id: ObjectId::new(&pivot.saved.id)?,
            area: area_of(shown)?,
            header_row_count: u32_from_usize(layout.header_rows),
            report_filter_row_count: u32_from_usize(layout.page_rows),
            label_column_count: u32_from_usize(layout.label_cols),
            row_depths: row_depths.collect(),
            buttons: buttons.collect(),
        })
    }

    /// Those of the document that show no error, with their output.
    fn shown_pivots_on(&self, sheet: SheetHandle) -> impl Iterator<Item = (&Pivot, SpillRange)> {
        let registry = self.pivots.as_deref();
        let pivots = registry.and_then(|own| own.sheets.get(&sheet));
        let own = pivots.into_iter().flatten();
        own.filter(|pivot| pivot.saved.is_of_document && pivot.error().is_none())
            .filter_map(|pivot| Some((pivot, pivot.attempt?)))
    }

    /// `None` when all are General.
    fn own_formats(&self, pivot: &Pivot) -> Option<OwnFormats> {
        let of_document = self.pivot_of_document(&pivot.saved.id)?;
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

pub(super) fn area_of(shown: SpillRange) -> Option<Area> {
    let corner = |row: u32, column: u32| {
        Some(CellPos {
            row: Row::new(row)?,
            col: Col::new(column)?,
        })
    };
    let (first_row, first_column) = shown.anchor;
    Some(Area::new(
        corner(first_row, first_column)?,
        corner(shown.row_end, shown.col_end)?,
    ))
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
