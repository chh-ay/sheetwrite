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
        let settings = self.objects.document().settings(&cells.sheet_id);
        let format = settings
            .and_then(|own| own.columns.get(column.index()))
            .and_then(|own| own.format.as_deref().cloned());
        let of_column = format.map_or(StyleId::PLAIN, |style| self.styles.add(style));

        let [first, last] = [cells.area.first(), cells.area.last()].map(|corner| CellPos {
            col: column,
            ..corner
        });
        let mut looks: Vec<_> = (first.row.index()..=last.row.index())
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
        for header in self.document().headers_in(&cells.sheet_id, asked) {
            let row = usize_from_u32(header.first().row.index() - first.row.index());
            looks[row].is_header = true;
        }
        let linked = self.linked_areas(&cells.sheet_id, asked);
        if !linked.is_empty() {
            let of_link = self.styles.changed(of_column, &link_style());
            for area in linked {
                show_as_link(&mut looks, asked, area, of_link);
            }
        }
        alike_cells(&looks, asked)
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

/// `LINK_STYLE` in `style-list.ts` is the same for the grid.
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
