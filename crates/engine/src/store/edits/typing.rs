//! What a typed text and a new format make of cells, by what each of them shows.

use std::borrow::Cow;
use std::iter::repeat_n;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Col, Lines};
use sheetwrite_document::{
    from_json, CellInput, DocumentObject, FormatCode, NumberFormat, ObjectScope, ObjectType,
    SheetArea, SheetId, Style, StyleId, StyleRuns, TypedCells,
};

use crate::convert::u32_from_usize;
use crate::store::CellStore;

const LINK: &str = r##"{"font":{"color":"#0563c1","underline":"single"}}"##;

/// Reads a typed text for a cell that may be a text cell, in a number locale. Gives the
/// input, and the code of the format that shows it as typed, empty for General.
pub(crate) type ReadTyping<'r> =
    dyn Fn(&str, bool, &str) -> (CellInput<'static>, Cow<'static, str>) + 'r;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Look {
    own: StyleId,
    shown: StyleId,
    is_header: bool,
}

/// Cells of one column, one below the other.
struct AlikeCells {
    area: Area,
    look: Look,
}

impl CellStore {
    pub(super) fn typed_cells(
        &mut self,
        cells: &SheetArea,
        text: &str,
        read_typing: &ReadTyping<'_>,
    ) -> Vec<TypedCells> {
        let mut typed = Vec::new();
        for column in columns_of(cells.area) {
            let locale = self.number_locale(cells, column);
            let mut known: FxHashMap<_, TypedCells> = FxHashMap::default();

            for alike in self.looks(cells, column) {
                let first = known
                    .entry((alike.look.shown, alike.look.is_header))
                    .or_insert_with(|| self.typed_into(&alike, text, &locale, read_typing));
                typed.push(TypedCells {
                    area: alike.area,
                    ..first.clone()
                });
            }
        }

        typed
    }

    /// The entry brings its format only to a cell that shows General.
    fn typed_into(
        &mut self,
        cells: &AlikeCells,
        text: &str,
        locale: &str,
        read_typing: &ReadTyping<'_>,
    ) -> TypedCells {
        let shown = cells.look.shown;
        let style = self
            .styles
            .get(shown)
            .unwrap_or_else(|| self.styles.plain());
        let format = style.number_format.as_ref();
        let shown_code = format.and_then(NumberFormat::shown_code);
        let (mut input, entry_code) = read_typing(text, shown_code == Some("@"), locale);
        // The header of a table column keeps what the person sees while typing.
        if cells.look.is_header && matches!(input, CellInput::Number(_)) {
            input = CellInput::Text(Cow::Owned(text.trim().to_owned()));
        }

        let entry_format =
            FormatCode::new(&entry_code).filter(|_| shown_code.is_none() && !cells.look.is_header);
        let after = entry_format.map(|code| {
            let change = Style {
                number_format: Some(NumberFormat::Code(code)),
                ..Style::default()
            };
            self.styles.changed(shown, &change).number()
        });
        TypedCells {
            area: cells.area,
            input,
            style: after,
        }
    }

    pub(super) fn styles_after(
        &mut self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Option<StyleRuns> {
        let mut known: FxHashMap<StyleId, StyleId> = FxHashMap::default();
        let mut after = Vec::new();
        for column in columns_of(cells.area) {
            for AlikeCells { area, look } in self.looks(cells, column) {
                let entry = known.entry(look.shown);
                let style = *entry.or_insert_with(|| match change {
                    Some(laid_over) => self.styles.changed(look.shown, laid_over),
                    None => StyleId::NOT_LISTED,
                });
                let changed = (style != look.own).then_some(style.number());
                after.extend(repeat_n(changed, usize_from_u32(row_count(area))));
            }
        }

        StyleRuns::new(cells.area, after)
    }

    /// What the cells of one column have and show: their own style, else that of their
    /// link on that of the column.
    fn looks(&mut self, cells: &SheetArea, column: Col) -> Vec<AlikeCells> {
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
            if let Some(look) = looks.get_mut(row) {
                look.is_header = true;
            }
        }
        let linked = self.linked_areas(&cells.sheet_id, asked);
        if !linked.is_empty() {
            let link_style: Style = from_json(LINK).unwrap_or_default();
            let of_link = self.styles.changed(of_column, &link_style);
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

    fn number_locale(&self, cells: &SheetArea, column: Col) -> String {
        let settings = self.objects.document().settings(&cells.sheet_id);
        settings
            .and_then(|own| own.columns.get(column.index()))
            .and_then(|own| own.number_locale.clone())
            .unwrap_or_default()
    }
}

fn show_as_link(looks: &mut [Look], asked: Area, linked: Area, of_link: StyleId) {
    let start = usize_from_u32(linked.first().row.index() - asked.first().row.index());
    let rows = looks
        .iter_mut()
        .skip(start)
        .take(usize_from_u32(row_count(linked)));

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

fn columns_of(area: Area) -> impl Iterator<Item = Col> {
    (area.first().col.index()..=area.last().col.index()).filter_map(Col::new)
}

const fn row_count(area: Area) -> u32 {
    area.lines(Axis::Row).count()
}
