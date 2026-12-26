//! Reads what a chart over cells draws.

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, Axis, Col, Lines};
use sheetwrite_document::{
    BuiltInFormat, CellReference, CellText, ChartData, ChartSeries, ChartType, DocumentObject,
    FiniteNumber, NumberFormat, ObjectId, ObjectKey, ObjectScope, ObjectType, OnDemandObject,
    ScalarValue, SeriesName, SeriesSource, SeriesValue, SheetArea, SheetId, StyleId,
};

use super::answer::{Answer, Missing};
use super::plotted_chart::{
    Categories, CategoriesPlace, FormatPlace, Label, NoChartData, PlottedChart, PlottedSeries,
    SourceProblem,
};
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, u64_from_usize, usize_from_u32};
use crate::eval::{settled_cell_value, NamedCells};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, Value};

/// Nobody can read more below an axis. The innermost ones stay.
const LEVEL_COUNT_MAX: u32 = 32;

/// Nobody can read more in a legend.
const NAME_CELL_COUNT_MAX: usize = 32;

pub(super) fn plotted_chart(
    store: &CellStore,
    sheet_id: &SheetId,
    id: &ObjectId,
    most_points: usize,
) -> Result<Answer<PlottedChart>, NoChartData> {
    let key = ObjectKey {
        scope: ObjectScope::Sheet(sheet_id.clone()),
        object_type: ObjectType::Chart,
        id: id.clone(),
    };
    let object = store.document().objects().object(&key);
    let (Some(OnDemandObject::Chart(chart)), Some(sheet)) = (
        object.and_then(DocumentObject::on_demand),
        store.tabs.with_id(sheet_id),
    ) else {
        return Err(NoChartData::NoSuchChart);
    };
    let ChartData::Series(list) = &chart.data else {
        return Err(NoChartData::OverPivot);
    };

    let mut reader = ChartReader {
        store,
        sheet,
        most_points,
        formats: Vec::new(),
        formats_of_styles: FxHashMap::default(),
        waiting: Vec::new(),
    };
    let mut categories: Vec<(CategorySource<'_>, Categories)> = Vec::new();
    let series = list
        .as_slice()
        .iter()
        .map(|series| reader.series(series, chart.chart_type, &mut categories))
        .collect();

    let plotted = PlottedChart {
        categories: categories.into_iter().map(|(_, read)| read).collect(),
        series,
        series_count: list.as_slice().len(),
        formats: reader.formats,
    };
    Ok(match Missing::new(reader.waiting) {
        None => Answer::Final(plotted),
        Some(missing) => Answer::Unfinished {
            so_far: plotted,
            missing,
        },
    })
}

/// The first of the worst ones.
fn worst_problem(problems: [Option<SourceProblem>; 3]) -> Option<SourceProblem> {
    problems
        .into_iter()
        .flatten()
        .min_by_key(|problem| match problem {
            SourceProblem::Gone => 0,
            SourceProblem::NoArea(_) => 1,
            SourceProblem::NotCalculated => 2,
        })
}

/// The cells, and what each line of them is: one level of labels, or nothing for one level that
/// goes through all of them.
type CategorySource<'c> = (&'c SeriesSource, Option<Axis>);

type PlacedArea = (SheetHandle, Area);

struct ChartReader<'s> {
    store: &'s CellStore,
    /// The chart's own, where a name without a sheet is looked up first.
    sheet: SheetHandle,
    most_points: usize,
    formats: Vec<NumberFormat>,
    formats_of_styles: FxHashMap<StyleId, FormatPlace>,
    waiting: Vec<SheetArea>,
}

/// The cells of a source that are on a sheet.
#[derive(Default)]
struct SourceCells {
    areas: Vec<PlacedArea>,
    problem: Option<SourceProblem>,
}

impl SourceCells {
    fn count(&self) -> u64 {
        let counts = self.areas.iter().map(|(_, area)| {
            u64::from(area.lines(Axis::Row).count()) * u64::from(area.lines(Axis::Column).count())
        });
        counts.sum()
    }

    fn only_area(&self) -> Option<PlacedArea> {
        match self.areas[..] {
            [only] => Some(only),
            _ => None,
        }
    }
}

impl ChartReader<'_> {
    fn series<'c>(
        &mut self,
        series: &'c ChartSeries,
        chart_type: ChartType,
        known: &mut Vec<(CategorySource<'c>, Categories)>,
    ) -> PlottedSeries {
        let (name, name_problem) = self.name(series.name.as_ref());
        let cells = self.cells_of_source(&series.values);
        let mut values = Vec::new();
        let mut value_formats = Vec::new();
        let mut categories_problem = None;

        let point_count = if let SeriesSource::Values(typed) = &series.values {
            let general = self.place_of(None);
            for value in typed.as_slice().iter().take(self.most_points) {
                values.push(value.as_ref().map(|point| match point {
                    SeriesValue::Number(number) => number.get(),
                    SeriesValue::Text(_) => 0.0,
                }));
                value_formats.push(general);
            }
            u64_from_usize(typed.as_slice().len())
        } else {
            self.read_areas(&cells.areas, self.most_points, |value, format| {
                values.push(to_point(&value));
                value_formats.push(format);
            });
            cells.count()
        };

        let categories = series.categories.as_ref().map(|source| {
            let labels = self.cells_of_source(source);
            let lines = level_lines(chart_type, &cells, &labels);
            let known_place = known.iter().position(|(from, _)| *from == (source, lines));
            let place = known_place.unwrap_or_else(|| {
                known.push(((source, lines), self.categories(source, &labels, lines)));
                known.len() - 1
            });
            categories_problem = labels.problem;
            CategoriesPlace(place)
        });

        PlottedSeries {
            of_pivot: None,
            name,
            look: series.format.clone(),
            values,
            value_formats,
            number_locale: self.locale_of(&cells),
            categories,
            point_count,
            source_problem: worst_problem([cells.problem, categories_problem, name_problem]),
        }
    }

    /// Without its cells, it shows their error, as in Excel's legend.
    fn name(&mut self, name: Option<&SeriesName>) -> (Option<Vec<Label>>, Option<SourceProblem>) {
        let cells = match name {
            None => return (None, None),
            Some(SeriesName::Text(text)) => {
                let label = self.typed_label(ScalarValue::Text(shortened(text.as_str())));
                return (Some(vec![label]), None);
            }
            Some(SeriesName::Cells(reference)) => self.cells_of(reference),
        };
        if let Some(SourceProblem::Gone | SourceProblem::NoArea(_)) = cells.problem {
            let error = FormulaError::Ref.shown_text();
            let label = self.typed_label(ScalarValue::Text(shortened(error)));
            return (Some(vec![label]), cells.problem);
        }

        let mut parts = Vec::new();
        self.read_areas(&cells.areas, NAME_CELL_COUNT_MAX, |value, format| {
            parts.extend(to_label(&value, format));
        });
        (Some(parts), cells.problem)
    }

    fn categories(
        &mut self,
        source: &SeriesSource,
        cells: &SourceCells,
        lines: Option<Axis>,
    ) -> Categories {
        let (levels, label_count) = match (source, lines, cells.only_area()) {
            (SeriesSource::Values(typed), ..) => {
                let general = self.place_of(None);
                let labels = typed.as_slice().iter().take(self.most_points);
                let level = labels.map(|label| {
                    let value = match label.as_ref()? {
                        SeriesValue::Number(number) => ScalarValue::Number(*number),
                        SeriesValue::Text(text) => ScalarValue::Text(shortened(text.as_str())),
                    };
                    Some(Label {
                        value,
                        format: general,
                    })
                });
                let label_count = u64_from_usize(typed.as_slice().len());
                (vec![level.collect()], label_count)
            }
            (SeriesSource::Cells(_), Some(axis), Some((sheet, area))) => {
                let all = area.lines(axis);
                let first = all
                    .first()
                    .max(all.last().saturating_sub(LEVEL_COUNT_MAX - 1));
                let levels = (first..=all.last())
                    .filter_map(|line| Lines::between(axis, line, line))
                    .map(|line| self.level(&[(sheet, area.with_lines(line))]))
                    .collect();
                (levels, u64::from(area.lines(axis.other()).count()))
            }
            (SeriesSource::Cells(_), ..) => (vec![self.level(&cells.areas)], cells.count()),
        };

        Categories {
            levels,
            label_count,
            number_locale: self.locale_of(cells),
        }
    }

    fn level(&mut self, areas: &[PlacedArea]) -> Vec<Option<Label>> {
        let mut labels = Vec::new();
        self.read_areas(areas, self.most_points, |value, format| {
            labels.push(to_label(&value, format));
        });
        labels
    }

    fn cells_of_source(&self, source: &SeriesSource) -> SourceCells {
        match source {
            SeriesSource::Cells(reference) => self.cells_of(reference),
            SeriesSource::Values(_) => SourceCells::default(),
        }
    }

    fn cells_of(&self, reference: &CellReference) -> SourceCells {
        let found: Vec<Result<PlacedArea, SourceProblem>> = match reference {
            CellReference::Areas(areas) => {
                let on_sheets = areas.as_slice().iter().map(|source| {
                    let SheetArea { sheet_id, area } = source.as_ref()?;
                    Some((self.store.tabs.with_id(sheet_id)?, *area))
                });
                on_sheets
                    .map(|place| place.ok_or(SourceProblem::Gone))
                    .collect()
            }
            CellReference::Name(name) => {
                vec![match self.store.named_cells(name.as_str(), self.sheet) {
                    NamedCells::Range(range) => {
                        let first = (range.row_start, range.col_start);
                        area_between(first, (range.row_end, range.col_end))
                            .map(|area| (range.sheet, area))
                            .ok_or(SourceProblem::Gone)
                    }
                    NamedCells::Calculated => Err(SourceProblem::NotCalculated),
                    NamedCells::NoCells => Err(SourceProblem::NoArea(name.as_str().to_owned())),
                }]
            }
        };

        let problem = found.iter().find_map(|place| place.as_ref().err().cloned());
        let on_sheets = found.into_iter().flatten();
        SourceCells {
            areas: on_sheets
                .filter_map(|(sheet, area)| self.on_sheet(sheet, area))
                .collect(),
            problem,
        }
    }

    /// A chart can read whole columns, but the stored cells end earlier.
    fn on_sheet(&self, sheet: SheetHandle, area: Area) -> Option<PlacedArea> {
        let cells = &self.store.sheets.get(sheet.index())?.cells;
        let last_row = u32_from_usize(cells.row_count()).checked_sub(1)?;
        let last_column = u32_from_usize(cells.n_cols()).checked_sub(1)?;
        let stored = area_between((0, 0), (last_row, last_column))?;
        Some((sheet, stored.intersection(area)?))
    }

    fn read_areas(
        &mut self,
        areas: &[PlacedArea],
        most: usize,
        mut each: impl FnMut(Value, FormatPlace),
    ) {
        let mut left = most;
        for &area in areas {
            left -= self.read(area, left, &mut each);
        }
    }

    /// Row by row, and returns how many it read. Hidden rows are read, too.
    fn read(
        &mut self,
        (sheet, area): PlacedArea,
        most: usize,
        each: &mut impl FnMut(Value, FormatPlace),
    ) -> usize {
        let store = self.store;
        let (Some(data), Some(sheet_id)) = (store.sheets.get(sheet.index()), store.tabs.id(sheet))
        else {
            return 0;
        };
        let columns: Vec<_> = area
            .columns()
            .take(most)
            .map(|column| (column, self.format_of_column(sheet_id, column)))
            .collect();
        let places = area.rows().flat_map(|row| {
            columns
                .iter()
                .map(move |&(column, format)| (row, column, format))
        });

        let mut count = 0;
        let mut waits = false;
        for (at_row, at_column, of_column) in places.take(most) {
            let row = usize_from_u32(at_row.index());
            let column = usize_from_u32(at_column.index());
            let (value, style) = if data.cells.is_loaded(row, column) {
                let index = data.cells.index(row, column);
                (
                    settled_cell_value(data, &store.strings, row, column, &store.formula_slots),
                    StyleId::from_number(data.cells.style_at(index)),
                )
            } else {
                (Value::Error(FormulaError::Loading), StyleId::NOT_LISTED)
            };
            waits |= matches!(value, Value::Error(FormulaError::Loading));
            count += 1;
            each(
                value,
                if style == StyleId::NOT_LISTED {
                    of_column
                } else {
                    self.format_of_style(style)
                },
            );
        }

        if waits {
            let without = SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            };
            if !self.waiting.contains(&without) {
                self.waiting.push(without);
            }
        }
        count
    }

    fn format_of_style(&mut self, style: StyleId) -> FormatPlace {
        if let Some(&known) = self.formats_of_styles.get(&style) {
            return known;
        }

        let whole = self.store.styles.get(style);
        let place = self.place_of(whole.and_then(|format| format.number_format.as_ref()));
        self.formats_of_styles.insert(style, place);
        place
    }

    fn format_of_column(&mut self, sheet_id: &SheetId, column: Col) -> FormatPlace {
        let settings = self.store.document().settings(sheet_id);
        let whole = settings
            .and_then(|sheet| sheet.columns.get(column.index()))
            .and_then(|own| own.format.as_deref());
        self.place_of(whole.and_then(|format| format.number_format.as_ref()))
    }

    /// A cell without a format of its own shows General.
    fn place_of(&mut self, own: Option<&NumberFormat>) -> FormatPlace {
        let format = own.unwrap_or(&NumberFormat::BuiltIn(BuiltInFormat::GENERAL));
        let place = self.formats.iter().position(|known| known == format);
        FormatPlace(place.unwrap_or_else(|| {
            self.formats.push(format.clone());
            self.formats.len() - 1
        }))
    }

    fn locale_of(&self, cells: &SourceCells) -> Option<String> {
        let &(sheet, area) = cells.areas.first()?;
        let sheet_id = self.store.tabs.id(sheet)?;
        let settings = self.store.document().settings(sheet_id)?;
        let column = settings.columns.get(area.first().col.index())?;
        column.number_locale.clone()
    }

    fn typed_label(&mut self, value: ScalarValue) -> Label {
        Label {
            value,
            format: self.place_of(None),
        }
    }
}

/// As in Excel, labels in several rows and several columns have a level in each column, or in
/// each row when the values run along a row. A scatter chart reads numbers there, not labels.
fn level_lines(chart_type: ChartType, values: &SourceCells, labels: &SourceCells) -> Option<Axis> {
    let has_several = |area: Area, axis| area.lines(axis).count() > 1;
    let (_, area) = labels.only_area()?;
    if chart_type == ChartType::Scatter
        || !has_several(area, Axis::Row)
        || !has_several(area, Axis::Column)
    {
        return None;
    }

    let run_along_a_row = values.only_area().is_some_and(|(_, numbers)| {
        !has_several(numbers, Axis::Row) && has_several(numbers, Axis::Column)
    });
    Some(if run_along_a_row {
        Axis::Row
    } else {
        Axis::Column
    })
}

/// Recorded in Excel. A value that isn't loaded is a gap, too, and the answer says so.
const fn to_point(shown: &Value) -> Option<f64> {
    match shown {
        Value::Number(number) => Some(*number),
        Value::Bool(true) => Some(1.0),
        Value::Blank | Value::Error(FormulaError::Na | FormulaError::Loading) => None,
        Value::Bool(false) | Value::Text(_) | Value::Error(_) => Some(0.0),
    }
}

fn to_label(shown: &Value, format: FormatPlace) -> Option<Label> {
    let value = match shown {
        Value::Blank => return None,
        Value::Number(number) => ScalarValue::Number(FiniteNumber::new(*number)?),
        Value::Text(text) => ScalarValue::Text(shortened(text)),
        Value::Bool(logical) => ScalarValue::Logical(*logical),
        Value::Error(error) => ScalarValue::Text(shortened(error.shown_text())),
    };
    Some(Label { value, format })
}

/// A formula can give a longer text than Excel lets a cell hold. No label shows that much.
fn shortened(text: &str) -> CellText {
    CellText::new(text).unwrap_or_else(|| {
        let mut units = 0;
        let too_far = text.char_indices().find(|(_, character)| {
            units += character.len_utf16();
            units > CellText::UNITS_MAX
        });
        let end = too_far.map_or(text.len(), |(at, _)| at);
        CellText::new(&text[..end]).expect("it was cut to what a cell holds")
    })
}

#[cfg(test)]
mod tests;
