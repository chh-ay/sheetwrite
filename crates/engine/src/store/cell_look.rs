//! Which style a cell shows: its own, else that of its link on that of its column.

use std::borrow::Cow;

use sheetwrite_base::number_conversion::u64_from_usize;
use sheetwrite_base::{Area, Axis, CellPos, Col, Lines};
use sheetwrite_document::{
    Color, DocumentObject, Font, ObjectScope, ObjectType, Rgb, SheetArea, SheetId, Style, StyleId,
    StyleRuns, Tint, Underline,
};

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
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

impl AlikeCells {
    pub(in crate::store) fn cell_count(&self) -> u64 {
        u64::from(self.area.lines(Axis::Row).count())
    }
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
        let asked = Area::new(first, last);

        // From below: what the column gives, the links on it, and the cells' own styles.
        let row_count = u64::from(asked.lines(Axis::Row).count());
        let linked = cells_on(&self.linked_areas(&cells.sheet_id, asked), asked);
        let mut of_link = None;
        let beneath: Vec<_> = overlaps([(row_count, of_column)], linked)
            .map(|(count, given, is_linked)| {
                let mut as_link = || self.styles.changed(given, &link_style());
                let linked = is_linked.then(|| *of_link.get_or_insert_with(&mut as_link));
                (count, shown_look(None, linked, given))
            })
            .collect();
        let styles = overlaps(self.own_styles(sheet, asked), beneath)
            .map(|(count, own, given)| (count, [own, given]));
        let headers = self.document().headers_in(&cells.sheet_id, asked);
        alike_cells(asked, overlaps(styles, cells_on(&headers, asked)))
    }

    /// Of one column, from the top: how many cells have a style of their own. Most of a sheet's
    /// rows aren't stored, and have none.
    fn own_styles(&self, sheet: SheetHandle, asked: Area) -> Vec<(u64, StyleId)> {
        let cells = &self.sheets[sheet].cells;
        let column = usize_from_u32(asked.first().col.index());
        let rows = asked.lines(Axis::Row);
        let end_of_stored = if column < cells.n_cols() {
            u32_from_usize(cells.row_count())
        } else {
            0
        };
        let stored_count = end_of_stored
            .min(rows.last() + 1)
            .saturating_sub(rows.first());

        let mut own = Vec::new();
        if stored_count > 0 {
            let first = usize_from_u32(rows.first());
            let stored = first..=first + usize_from_u32(stored_count) - 1;
            let styles: Cow<'_, [u32]> = match cells.dense_column(column) {
                Some(dense) => dense.styles(stored).into(),
                None => stored
                    .map(|row| self.cell_style_id(sheet.raw(), row, column))
                    .collect(),
            };
            for run in styles.chunk_by(|above, below| above == below) {
                let style = run.first().copied().map(StyleId::from_number);
                own.extend(style.map(|number| (u64_from_usize(run.len()), number)));
            }
        }
        if stored_count < rows.count() {
            let blank_count = u64::from(rows.count() - stored_count);
            own.push((blank_count, StyleId::NOT_LISTED));
        }
        own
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

    /// The cells that these styles would unlock, or whose hidden formula they would show.
    pub(in crate::store) fn less_protected_by(
        &mut self,
        sheet_id: &SheetId,
        styles: &StyleRuns,
    ) -> Vec<Area> {
        let mut weaker = Vec::new();
        for (style, area) in styles.styled_columns() {
            let column = area.first().col;
            let after = match StyleId::from_number(style) {
                StyleId::NOT_LISTED => self.style_of_column(sheet_id, column),
                own => own,
            };
            let (locks, hides) = (self.is_locked_by(after), self.hides_formula(after));
            let cells = SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            };
            let looks = self.looks(&cells, column).into_iter();
            let losing = looks.filter(|alike| {
                let now = alike.look.shown;
                (!locks && self.is_locked_by(now)) || (!hides && self.hides_formula(now))
            });
            weaker.extend(losing.map(|alike| alike.area));
        }
        weaker
    }

    fn hides_formula(&self, shown: StyleId) -> bool {
        let style = self.styles.get(shown);
        style.is_some_and(|own| own.protection.formula_hidden == Some(true))
    }

    fn is_locked_by(&self, shown: StyleId) -> bool {
        let style = self.styles.get(shown);
        style.is_none_or(|own| own.protection.locked != Some(false))
    }

    pub(in crate::store) fn linked_areas(&self, sheet_id: &SheetId, asked: Area) -> Vec<Area> {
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

/// The format of the cell itself, else that of its link, else that of its column.
pub(in crate::store) fn shown_look<T>(own: Option<T>, of_link: Option<T>, of_column: T) -> T {
    own.or(of_link).unwrap_or(of_column)
}

/// The blue and the underline of Excel's Hyperlink style.
pub(in crate::store) fn link_style() -> Style {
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

/// The cells of `asked`, which is one column, by what they have and what is beneath, and by
/// whether they are headers.
fn alike_cells(
    asked: Area,
    looks: impl Iterator<Item = (u64, [StyleId; 2], bool)>,
) -> Vec<AlikeCells> {
    let mut alike: Vec<AlikeCells> = Vec::new();
    let mut start = asked.first().row.index();
    for (row_count, [own, beneath], is_header) in looks {
        let listed = (own != StyleId::NOT_LISTED).then_some(own);
        let look = Look {
            own,
            shown: shown_look(listed, None, beneath),
            is_header,
        };
        let found = u32::try_from(row_count).ok();
        let Some(rows) = found.and_then(|count| Lines::new(Axis::Row, start, count)) else {
            continue;
        };
        start += rows.count();

        let area = asked.with_lines(rows);
        match alike.last_mut() {
            // A link begins or ends beneath cells with a style of their own.
            Some(above) if above.look == look => {
                above.area = Area::new(above.area.first(), area.last());
            }
            _ => alike.push(AlikeCells { area, look }),
        }
    }
    alike
}

/// Of `asked`, which is one column, from the top: how many cells are on these areas, or on none.
fn cells_on(areas: &[Area], asked: Area) -> Vec<(u64, bool)> {
    let mut parts: Vec<_> = areas.iter().map(|area| area.lines(Axis::Row)).collect();
    parts.sort_unstable_by_key(|rows| rows.first());

    let mut cells = Vec::new();
    let mut next = asked.first().row.index();
    for rows in parts {
        let from = rows.first().max(next);
        let end = rows.last() + 1;
        if from < end {
            cells.push((u64::from(from - next), false));
            cells.push((u64::from(end - from), true));
            next = end;
        }
    }

    cells.push((u64::from(asked.last().row.index() + 1 - next), false));
    cells
}

/// Two lists of how many cells have something, about the same cells: how many have both.
pub(in crate::store) fn overlaps<A: Copy, B: Copy>(
    one: impl IntoIterator<Item = (u64, A)>,
    other: impl IntoIterator<Item = (u64, B)>,
) -> impl Iterator<Item = (u64, A, B)> {
    let [mut left_of_one, mut left_of_other] = [0, 0];
    let mut runs_of_one = one.into_iter().filter(|run| run.0 > 0);
    let mut runs_of_other = other.into_iter().filter(|run| run.0 > 0);
    let (mut of_one, mut of_other) = (None, None);
    std::iter::from_fn(move || {
        if left_of_one == 0 {
            let (count, next) = runs_of_one.next()?;
            (left_of_one, of_one) = (count, Some(next));
        }
        if left_of_other == 0 {
            let (count, next) = runs_of_other.next()?;
            (left_of_other, of_other) = (count, Some(next));
        }

        let count = left_of_one.min(left_of_other);
        left_of_one -= count;
        left_of_other -= count;
        Some((count, of_one?, of_other?))
    })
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

#[cfg(test)]
mod tests;
