//! What somebody sees in a sheet: the shown texts and looks of the cells that a reader names.

mod memory;
mod shown_lines;

use std::borrow::Cow;

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellError, CellPos, Col, Row};
use sheetwrite_document::{
    DocumentObject, MergeArea, NumberFormat, ObjectScope, ObjectType, Problem, ProblemCode,
    SheetId, Style, StyleId,
};

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::number_format::{changes_texts, format_text};
use crate::eval::number_locale::{NumberLocale, NumberLocales};
use crate::sheet_handle::SheetHandle;
use crate::store::cell_look::{link_style, shown_look};
use crate::store::CellStore;
use crate::types::{KIND_BOOL, KIND_ERROR, KIND_NUMBER, KIND_STRING};
use crate::window::WindowCells;
use memory::FormatPlace;
use shown_lines::ShownLines;

pub use memory::ViewMemory;

/// More than twice the cells of a 4K screen at a quarter of the size.
const CELLS_MAX: usize = 262_144;

/// The cells where these rows and columns cross, in this order. A reader names them, because
/// only it knows which lines it shows and how many fit.
#[derive(Clone, Debug)]
pub struct ViewedPart {
    pub sheet_id: SheetId,
    pub rows: Vec<Row>,
    pub columns: Vec<Col>,
}

#[derive(Debug)]
pub struct View<'w> {
    /// Row by row. After them come the first cells of merges that begin outside of the part.
    pub cells: Vec<ViewedCell>,
    /// The texts of all cells, one after the other.
    pub texts: String,
    pub looks: Vec<Cow<'w, Style>>,
    /// The number locales that its texts are written in. US English can be an empty tag.
    pub locales: Vec<&'w str>,
    /// Those of its columns that nobody has added. Their numbers show as in US English.
    pub unknown_locales: Vec<&'w str>,
    /// Those with a cell in the part.
    pub merges: Vec<ViewedMerge>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewedCell {
    pub value: ViewedValue,
    /// Its place in the looks of the view.
    pub look: u32,
    /// Where its text ends in the texts of the view. It begins where the one before ends.
    pub text_end: u32,
    /// Of the number format's section, 1 to 56 as in `[Color 10]`; 0 without one.
    pub section_color: u8,
    /// Only for a number shown as General: the place of its number locale in the locales of the
    /// view, of which there are at most as many as columns, 16,384. Its text has all digits, and
    /// whoever draws it shortens it to the width of the cell.
    pub general_locale: Option<u16>,
}

#[expect(
    variant_size_differences,
    reason = "a number is eight bytes, and most shown cells hold one"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewedValue {
    Blank,
    Number(f64),
    Boolean(bool),
    Text,
    Error,
    /// The cell or something that its formula needs isn't there yet.
    Waiting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewedMerge {
    pub area: MergeArea,
    /// The place of its first cell in the cells of the view.
    pub first_cell: u32,
}

/// What the cells of a column show that have no format of their own.
struct ColumnBeneath<'w> {
    look: Cow<'w, Style>,
    locale: &'w str,
}

impl CellStore {
    pub(crate) fn view(
        &self,
        parts: &[ViewedPart],
        locales: &NumberLocales,
        memory: &mut ViewMemory,
    ) -> Result<Vec<View<'_>>, Problem> {
        let beneath = |sheet_id: &SheetId, column| self.column_beneath(sheet_id, column);
        self.view_over(parts, &beneath, locales, memory)
    }

    // The document doesn't have the grid's columns yet, so the grid brings them, until it switches.
    // Really wanted: `view`.
    pub(crate) fn slop_view_beneath<'w>(
        &'w self,
        parts: &[ViewedPart],
        columns: &'w [(StyleId, String)],
        locales: &NumberLocales,
        memory: &mut ViewMemory,
    ) -> Result<Vec<View<'w>>, Problem> {
        let beneath = |_: &SheetId, column: Col| {
            let own = columns.get(usize_from_u32(column.index()));
            let look = own.and_then(|&(style, _)| self.styles.get(style));
            ColumnBeneath {
                look: Cow::Borrowed(look.unwrap_or_else(|| self.styles.plain())),
                locale: own.map_or("", |(_, tag)| tag),
            }
        };
        self.view_over(parts, &beneath, locales, memory)
    }

    fn view_over<'w>(
        &'w self,
        parts: &[ViewedPart],
        beneath: &dyn Fn(&SheetId, Col) -> ColumnBeneath<'w>,
        locales: &NumberLocales,
        memory: &mut ViewMemory,
    ) -> Result<Vec<View<'w>>, Problem> {
        let cell_count = parts.iter().fold(0_usize, |count, part| {
            count.saturating_add(part.rows.len().saturating_mul(part.columns.len()))
        });
        if cell_count > CELLS_MAX {
            return Err(Problem::new(
                ProblemCode::TooManyCells,
                format!(
                    "A view has at most {CELLS_MAX} cells, and this one would have {cell_count}."
                ),
            ));
        }
        memory.make_room(cell_count);

        parts
            .iter()
            .map(|part| self.view_part(part, beneath, locales, memory))
            .collect()
    }

    fn column_beneath(&self, sheet_id: &SheetId, column: Col) -> ColumnBeneath<'_> {
        let settings = self.objects.document().settings(sheet_id);
        let own = settings.and_then(|sheet| sheet.columns.get(column.index()));
        ColumnBeneath {
            look: match own.and_then(|column| column.format.as_deref()) {
                Some(format) => Cow::Owned(format.clone().as_whole_format()),
                None => Cow::Borrowed(self.styles.plain()),
            },
            locale: own
                .and_then(|column| column.number_locale.as_deref())
                .unwrap_or_default(),
        }
    }

    fn view_part<'w>(
        &'w self,
        part: &ViewedPart,
        beneath: &dyn Fn(&SheetId, Col) -> ColumnBeneath<'w>,
        locales: &NumberLocales,
        memory: &mut ViewMemory,
    ) -> Result<View<'w>, Problem> {
        let sheet = self.tabs.with_id(&part.sheet_id).ok_or_else(|| {
            Problem::new(
                ProblemCode::SheetNotFound,
                format!("No sheet has the id \"{}\".", part.sheet_id.as_str()),
            )
        })?;
        let mut reader = Reader {
            store: self,
            sheet,
            sheet_id: &part.sheet_id,
            beneath,
            locales,
            memory,
            view: View {
                cells: Vec::with_capacity(part.rows.len() * part.columns.len()),
                texts: String::new(),
                looks: Vec::new(),
                locales: Vec::new(),
                unknown_locales: Vec::new(),
                merges: Vec::new(),
            },
            own_looks: FxHashMap::default(),
            column_looks: Vec::new(),
            link_looks: FxHashMap::default(),
            formats: FxHashMap::default(),
        };
        reader.add_cells(&part.rows, &part.columns);
        reader.add_merges(part);
        Ok(reader.view)
    }
}

struct Reader<'w, 'r> {
    store: &'w CellStore,
    sheet: SheetHandle,
    sheet_id: &'r SheetId,
    beneath: &'r dyn Fn(&SheetId, Col) -> ColumnBeneath<'w>,
    locales: &'r NumberLocales,
    memory: &'r mut ViewMemory,
    view: View<'w>,
    // The places in the looks of the view of what cells show.
    own_looks: FxHashMap<StyleId, u32>,
    column_looks: Vec<u32>,
    /// A linked cell's look by that of its column.
    link_looks: FxHashMap<u32, u32>,
    /// By look and number locale.
    formats: FxHashMap<(u32, u16), ViewedFormat>,
}

/// What a column gives to its cells, with places in the lists of the view.
struct ViewedColumn<'r> {
    look: u32,
    locale: &'r NumberLocale,
    locale_place: u16,
}

impl<'w, 'r> Reader<'w, 'r> {
    fn add_cells(&mut self, rows: &[Row], columns: &[Col]) {
        let Some(bounds) = bounds_of(rows, columns) else {
            return;
        };
        let store = self.store;
        let row_indexes: Vec<u32> = rows.iter().map(|row| row.index()).collect();
        let column_indexes: Vec<u32> = columns.iter().map(|column| column.index()).collect();
        let stored = store
            .read_rows(self.sheet, &row_indexes, &column_indexes)
            .expect("a view of so few cells has room");

        let own_looks: Vec<Option<u32>> = stored
            .styles()
            .iter()
            .map(|&number| self.own_look(StyleId::from_number(number)))
            .collect();
        let shown_columns: Vec<ViewedColumn<'_>> = columns
            .iter()
            .map(|&column| self.shown_column(column))
            .collect();
        let is_linked = self.linked_cells(bounds, rows, columns);

        let columns_of_cells = rows.iter().flat_map(|_| &shown_columns);
        for (slot, column) in columns_of_cells.enumerate() {
            let own = own_looks[stored.style_index(slot)];
            let shows_link = own.is_none() && is_linked.get(slot) == Some(&true);
            let of_link = shows_link.then(|| self.link_look(column.look));
            let look = shown_look(own, of_link, column.look);
            let format = self.format_of(look, column);
            self.add_cell(&stored, slot, look, format);
        }
    }

    fn shown_column(&mut self, column: Col) -> ViewedColumn<'r> {
        let beneath = (self.beneath)(self.sheet_id, column);
        let look = self.column_look(beneath.look);
        if let Some(locale) = self.locales.get(beneath.locale) {
            return ViewedColumn {
                look,
                locale,
                locale_place: place_in(&mut self.view.locales, beneath.locale),
            };
        }

        place_in(&mut self.view.unknown_locales, beneath.locale);
        ViewedColumn {
            look,
            locale: NumberLocale::us(),
            locale_place: place_in(&mut self.view.locales, ""),
        }
    }

    /// Whether each cell has a link, row by row. Empty when none has.
    fn linked_cells(&self, bounds: Area, rows: &[Row], columns: &[Col]) -> Vec<bool> {
        let links = self.store.linked_areas(self.sheet_id, bounds);
        if links.is_empty() {
            return Vec::new();
        }

        let mut is_linked = vec![false; rows.len() * columns.len()];
        let shown_rows = ShownLines::of_rows(rows);
        let shown_columns = ShownLines::of_columns(columns);
        for area in links {
            for down in shown_rows.places_in(area) {
                for right in shown_columns.places_in(area) {
                    is_linked[down * columns.len() + right] = true;
                }
            }
        }
        is_linked
    }

    /// The number format comes from the look, and the locale from the column.
    fn format_of(&mut self, look: u32, column: &ViewedColumn<'_>) -> ViewedFormat {
        let Self {
            view,
            memory,
            formats,
            ..
        } = self;
        let known = formats.entry((look, column.locale_place));
        *known.or_insert_with(|| {
            let code = code_of(&view.looks[usize_from_u32(look)]);
            ViewedFormat {
                place: memory.format(code, column.locale),
                general_locale: code.is_empty().then_some(column.locale_place),
                changes_text: changes_texts(code),
            }
        })
    }

    fn add_cell(&mut self, stored: &WindowCells, slot: usize, look: u32, format: ViewedFormat) {
        let mut section_color = 0;
        let mut general_locale = None;
        let value = match stored.kind(slot) {
            KIND_NUMBER => {
                let number = stored.number(slot);
                let (text, color) = self.memory.shown_number(number, format.place);
                self.view.texts.push_str(text);
                section_color = color;
                general_locale = format.general_locale;
                ViewedValue::Number(number)
            }
            KIND_BOOL => {
                let is_true = stored.number(slot) != 0.0;
                let text = if is_true { "TRUE" } else { "FALSE" };
                self.view.texts.push_str(text);
                ViewedValue::Boolean(is_true)
            }
            KIND_STRING | KIND_ERROR => match stored.error_text(slot) {
                Some(error) => self.add_error(error),
                None => self.add_text(stored.pool_string_id(slot), look, format),
            },
            _ => ViewedValue::Blank,
        };

        self.view.cells.push(ViewedCell {
            value,
            look,
            text_end: u32_from_usize(self.view.texts.len()),
            section_color,
            general_locale,
        });
    }

    fn add_error(&mut self, error: &str) -> ViewedValue {
        self.view.texts.push_str(error);
        // Only the engine writes errors here: a typed `#GETTING_DATA` is a text.
        if error == CellError::Loading.shown_text() {
            ViewedValue::Waiting
        } else {
            ViewedValue::Error
        }
    }

    fn add_text(&mut self, string_id: u32, look: u32, format: ViewedFormat) -> ViewedValue {
        let pooled = self.store.strings.get(string_id);
        let text = pooled.expect("a stored text cell has its text in the pool");
        if format.changes_text {
            let code = code_of(&self.view.looks[usize_from_u32(look)]);
            self.view.texts.push_str(&format_text(text, code));
        } else {
            self.view.texts.push_str(text);
        }
        ViewedValue::Text
    }

    fn add_merges(&mut self, part: &ViewedPart) {
        let Some(bounds) = bounds_of(&part.rows, &part.columns) else {
            return;
        };
        let scope = ObjectScope::Sheet(part.sheet_id.clone());
        let objects = self.store.objects.document().objects();
        let merges = objects.meeting(&scope, ObjectType::Merge, &[bounds]);
        let shown_rows = ShownLines::of_rows(&part.rows);
        let shown_columns = ShownLines::of_columns(&part.columns);
        for object in merges {
            let DocumentObject::Merge(merge) = object else {
                continue;
            };
            let covered = merge.area.area();
            let mut places = [&shown_rows, &shown_columns].map(|lines| lines.places_in(covered));
            if places.iter_mut().any(|lines| lines.next().is_none()) {
                continue;
            }

            let first = merge.area.first();
            let corner = Area::new(first, first);
            let at_row = shown_rows.places_in(corner).next();
            let at_column = shown_columns.places_in(corner).next();
            let first_cell = if let (Some(down), Some(right)) = (at_row, at_column) {
                down * part.columns.len() + right
            } else {
                self.add_cells(&[first.row], &[first.col]);
                self.view.cells.len() - 1
            };
            self.view.merges.push(ViewedMerge {
                area: merge.area,
                first_cell: u32_from_usize(first_cell),
            });
        }
    }

    /// `None` for a cell without a format of its own.
    fn own_look(&mut self, id: StyleId) -> Option<u32> {
        let looks = &mut self.view.looks;
        let styles = &self.store.styles;
        let known = (id != StyleId::NOT_LISTED).then(|| self.own_looks.entry(id))?;
        Some(*known.or_insert_with(|| {
            let style = styles.get(id).unwrap_or_else(|| styles.plain());
            added(looks, Cow::Borrowed(style))
        }))
    }

    /// Neighbouring columns mostly look alike.
    fn column_look(&mut self, look: Cow<'w, Style>) -> u32 {
        let looks = &mut self.view.looks;
        let mut known = self.column_looks.iter();
        let same = known.find(|&&place| *looks[usize_from_u32(place)] == *look);
        same.copied().unwrap_or_else(|| {
            let place = added(looks, look);
            self.column_looks.push(place);
            place
        })
    }

    fn link_look(&mut self, of_column: u32) -> u32 {
        let looks = &mut self.view.looks;
        *self.link_looks.entry(of_column).or_insert_with(|| {
            let beneath = &looks[usize_from_u32(of_column)];
            let as_link = beneath.with(&link_style()).as_whole_format();
            added(looks, Cow::Owned(as_link))
        })
    }
}

fn added<'w>(looks: &mut Vec<Cow<'w, Style>>, look: Cow<'w, Style>) -> u32 {
    looks.push(look);
    u32_from_usize(looks.len() - 1)
}

fn place_in<'w>(tags: &mut Vec<&'w str>, tag: &'w str) -> u16 {
    let known = tags.iter().position(|&one| one == tag);
    let place = known.unwrap_or_else(|| {
        tags.push(tag);
        tags.len() - 1
    });
    u16::try_from(place).expect("a sheet has fewer columns than this can count")
}

#[derive(Clone, Copy)]
struct ViewedFormat {
    place: FormatPlace,
    general_locale: Option<u16>,
    changes_text: bool,
}

/// Empty for General.
fn code_of(style: &Style) -> &str {
    let format = style.number_format.as_ref();
    format
        .and_then(NumberFormat::shown_code)
        .unwrap_or_default()
}

/// `None` when there is no row or no column.
fn bounds_of(rows: &[Row], columns: &[Col]) -> Option<Area> {
    let first = CellPos {
        row: *rows.iter().min()?,
        col: *columns.iter().min()?,
    };
    let last = CellPos {
        row: *rows.iter().max()?,
        col: *columns.iter().max()?,
    };
    Some(Area::new(first, last))
}

#[cfg(test)]
mod tests;
