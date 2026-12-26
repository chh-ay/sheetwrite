//! Which style a cell shows: its own, else that of its link on that of its column.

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
    pub shown: StyleId,
    pub is_header: bool,
}

/// Cells of one column, one below the other.
pub(in crate::store) struct AlikeCells {
    pub area: Area,
    pub look: Look,
}

impl CellStore {
    pub(in crate::store) fn looks(&mut self, cells: &SheetArea, column: Col) -> Vec<AlikeCells> {
        let Some(sheet) = self.tabs.with_id(&cells.sheet_id) else {
            return Vec::new();
        };
        let of_column = self.style_of_column(&cells.sheet_id, column);
        let [first, last] = [cells.area.first(), cells.area.last()].map(|corner| CellPos {
            col: column,
            ..corner
        });
        let is_stored = usize_from_u32(column.index()) < self.col_count(sheet.raw());
        let row_count = if is_stored {
            u32_from_usize(self.row_count(sheet.raw()))
        } else {
            0
        };
        let mut looks: Vec<_> = (first.row.index()..row_count.min(last.row.index() + 1))
            .map(|row| {
                let place = (usize_from_u32(row), usize_from_u32(column.index()));
                let cell = self.get_cell(sheet.raw(), place.0, place.1);
                let own = StyleId::from_number(cell.style());
                let shown = if own == StyleId::NOT_LISTED {
                    of_column
                } else {
                    own
                };
                Look {
                    own,
                    shown,
                    is_header: false,
                }
            })
            .collect();

        let asked = Area::new(first, last);
        // A header cell holds the name of its column, so the sheet stores it.
        let stored = Lines::new(Axis::Row, first.row.index(), u32_from_usize(looks.len()));
        if let Some(rows) = stored {
            let headers = self
                .document()
                .headers_in(&cells.sheet_id, asked.with_lines(rows));
            for header in headers {
                let row = usize_from_u32(header.first().row.index() - first.row.index());
                looks[row].is_header = true;
            }
        }
        let linked = self.linked_areas(&cells.sheet_id, asked);
        let mut of_link = of_column;
        if !linked.is_empty() {
            of_link = self.styles.changed(of_column, &link_style());
            for &area in &linked {
                show_as_link(&mut looks, asked, area, of_link);
            }
        }

        let mut alike = alike_cells(&looks, asked);
        let below = first.row.index() + u32_from_usize(looks.len());
        alike.extend(blank_cells(asked, below, &linked, [of_column, of_link]));
        alike
    }

    /// What a cell without a format of its own shows there.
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
        let columns = cells.area.lines(Axis::Column);
        for column in (columns.first()..=columns.last()).filter_map(Col::new) {
            let looks = self.looks(cells, column).into_iter();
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

fn show_as_link(looks: &mut [Look], asked: Area, linked: Area, of_link: StyleId) {
    let start = usize_from_u32(linked.first().row.index() - asked.first().row.index());
    let row_count = usize_from_u32(linked.lines(Axis::Row).count());

    let rows = looks.iter_mut().skip(start).take(row_count);
    for look in rows.filter(|look| look.own == StyleId::NOT_LISTED) {
        look.shown = of_link;
    }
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

/// The rows of `asked` from `start` on, which the sheet doesn't store. There can be a million
/// of them, so they are not looked up one by one.
fn blank_cells(
    asked: Area,
    start: u32,
    links: &[Area],
    [of_column, of_link]: [StyleId; 2],
) -> Vec<AlikeCells> {
    let part = |from: u32, end: u32, shown: StyleId| {
        let rows = Lines::new(Axis::Row, from, end.checked_sub(from)?)?;
        let own = StyleId::NOT_LISTED;
        Some(AlikeCells {
            area: asked.with_lines(rows),
            look: Look {
                own,
                shown,
                is_header: false,
            },
        })
    };
    let mut linked: Vec<_> = links.iter().map(|area| area.lines(Axis::Row)).collect();
    linked.sort_unstable_by_key(|rows| rows.first());

    let mut cells = Vec::new();
    let mut next = start;
    for rows in linked {
        let from = rows.first().max(next);
        let end = rows.last() + 1;
        if from < end {
            cells.extend(part(next, from, of_column));
            cells.extend(part(from, end, of_link));
            next = end;
        }
    }

    cells.extend(part(next, asked.last().row.index() + 1, of_column));
    cells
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
