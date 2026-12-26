//! Which style a cell shows: its own, else that of its row, else that of its column. The last two
//! have the look of a link on top where the cell has one. As in Excel, two are never mixed.

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines};
use sheetwrite_document::{
    Color, DocumentObject, Font, ObjectScope, ObjectType, Rgb, SheetArea, SheetId, Style, StyleId,
    Tint, Underline,
};

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::store::CellStore;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::store) struct Look {
    pub own: StyleId,
    /// That of the row or column.
    pub of_line: StyleId,
    pub shown: StyleId,
}

/// Cells of one column, one below the other.
pub(in crate::store) struct AlikeCells {
    pub area: Area,
    pub look: Look,
}

impl CellStore {
    /// `of_rows` is what [`Self::styles_of_rows`] gave for the rows of `cells`.
    pub(in crate::store) fn looks(
        &mut self,
        cells: &SheetArea,
        column: Col,
        of_rows: &[(Lines, StyleId)],
    ) -> Vec<AlikeCells> {
        let Some(sheet) = self.tabs.with_id(&cells.sheet_id) else {
            return Vec::new();
        };
        let of_column = self.style_of_column(&cells.sheet_id, column);
        let [first, last] = [cells.area.first(), cells.area.last()].map(|corner| CellPos {
            col: column,
            ..corner
        });
        let mut looks: Vec<_> = (first.row.index()..=last.row.index())
            .map(|row| {
                let place = (usize_from_u32(row), usize_from_u32(column.index()));
                let cell = self.get_cell(sheet.raw(), place.0, place.1);
                Look {
                    own: StyleId::from_number(cell.style()),
                    of_line: of_column,
                    shown: of_column,
                }
            })
            .collect();

        let asked = Area::new(first, last);
        let rows = asked.lines(Axis::Row);
        for &(formatted, style) in of_rows {
            for look in looks_in(&mut looks, rows, formatted) {
                look.of_line = style;
                look.shown = style;
            }
        }

        // Cells below each other mostly show one style.
        let mut last = None;
        for area in self.linked_areas(&cells.sheet_id, asked) {
            for look in looks_in(&mut looks, rows, area.lines(Axis::Row)) {
                let of_link = match last {
                    Some((shown, linked)) if shown == look.shown => linked,
                    _ => self.styles.changed(look.shown, &link_style()),
                };
                last = Some((look.shown, of_link));
                look.shown = of_link;
            }
        }
        for look in &mut looks {
            if look.own != StyleId::NOT_LISTED {
                look.shown = look.own;
            }
        }
        alike_cells(&looks, asked)
    }

    /// Those of `rows` with a format, which their cells without one of their own show.
    pub(in crate::store) fn styles_of_rows(
        &mut self,
        sheet_id: &SheetId,
        rows: Lines,
    ) -> Vec<(Lines, StyleId)> {
        let Some(settings) = self.objects.document().settings(sheet_id) else {
            return Vec::new();
        };
        let runs = settings.rows.iter_in(rows);
        let formats: Vec<_> = runs
            .filter_map(|(run, own)| Some((run, own.format.as_deref()?.clone())))
            .collect();
        formats
            .into_iter()
            .map(|(run, format)| (run, self.styles.add(format)))
            .collect()
    }

    /// What a cell without a format of its own shows there, in a row that has none either.
    pub(in crate::store) fn style_of_column(&mut self, sheet_id: &SheetId, column: Col) -> StyleId {
        let settings = self.objects.document().settings(sheet_id);
        let format = settings
            .and_then(|own| own.columns.get(column.index()))
            .and_then(|own| own.format.as_deref().cloned());
        format.map_or(StyleId::PLAIN, |style| self.styles.add(style))
    }

    /// Without a format, a cell is locked. Joined column by column, because `Areas` compares
    /// each piece with all others, and here every second row can be one.
    pub(in crate::store) fn locked_by_format(&mut self, cells: &SheetArea) -> Vec<Area> {
        let mut locked: Vec<Area> = Vec::new();
        let mut in_last_column = Vec::new();
        let of_rows = self.styles_of_rows(&cells.sheet_id, cells.area.lines(Axis::Row));
        let columns = cells.area.lines(Axis::Column);
        for column in (columns.first()..=columns.last()).filter_map(Col::new) {
            let looks = self.looks(cells, column, &of_rows).into_iter();
            let shown = looks.filter(|alike| self.is_locked_by(alike.look.shown));
            let in_column = joined_rows(shown.map(|alike| alike.area));

            if rows_of(&in_column) == rows_of(&in_last_column) {
                let start = locked.len() - in_column.len();
                widen(&mut locked[start..], &in_column);
            } else {
                locked.extend(&in_column);
            }
            in_last_column = in_column;
        }

        locked
    }

    fn is_locked_by(&self, shown: StyleId) -> bool {
        let style = self.styles.get(shown);
        style.is_none_or(|own| own.protection.locked != Some(false))
    }

    fn linked_areas(&self, sheet_id: &SheetId, asked: Area) -> Vec<Area> {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let objects = self.objects.document().objects();
        let links = objects.meeting(&scope, ObjectType::Link, &[asked]);

        links
            .into_iter()
            .filter_map(|object| {
                if let DocumentObject::Link(link) = object {
                    Some(link.areas.as_slice())
                } else {
                    None
                }
            })
            .flatten()
            .filter_map(|area| area.intersection(asked))
            .collect()
    }
}

/// The blue and the underline of Excel's Hyperlink style.
fn link_style() -> Style {
    let blue = Rgb {
        red: 0x05,
        green: 0x63,
        blue: 0xc1,
    };
    Style {
        font: Font {
            color: Some(Color::Rgb {
                color: blue,
                tint: Tint::NONE,
            }),
            underline: Some(Underline::Single),
            ..Font::default()
        },
        ..Style::default()
    }
}

/// Those of the cells in `wanted`. `looks` has one for each of `rows`.
fn looks_in(looks: &mut [Look], rows: Lines, wanted: Lines) -> impl Iterator<Item = &mut Look> {
    let start = usize_from_u32(wanted.first() - rows.first());
    let within = looks.iter_mut().skip(start);
    within.take(usize_from_u32(wanted.count()))
}

/// `looks` has one for each row of `asked`, which is one column.
fn alike_cells(looks: &[Look], asked: Area) -> Vec<AlikeCells> {
    let mut start = asked.first().row.index();
    looks
        .chunk_by(|above, below| above == below)
        .filter_map(|alike| {
            let rows = Lines::new(Axis::Row, start, u32_from_usize(alike.len()))?;
            start += rows.count();
            Some(AlikeCells {
                area: asked.with_lines(rows),
                look: *alike.first()?,
            })
        })
        .collect()
}

/// Each area by the part at its right side.
fn widen(areas: &mut [Area], parts: &[Area]) {
    for (whole, part) in areas.iter_mut().zip(parts) {
        *whole = Area::new(whole.first(), part.last());
    }
}

fn rows_of(areas: &[Area]) -> Vec<Lines> {
    let rows = areas.iter().map(|area| area.lines(Axis::Row));
    rows.collect()
}

/// Of one column, from the top. Those without a row between them become one.
fn joined_rows(areas: impl Iterator<Item = Area>) -> Vec<Area> {
    let mut joined: Vec<Area> = Vec::new();
    for area in areas {
        match joined.last_mut() {
            Some(above) if above.last().row.index() + 1 == area.first().row.index() => {
                *above = Area::new(above.first(), area.last());
            }
            _ => joined.push(area),
        }
    }

    joined
}
