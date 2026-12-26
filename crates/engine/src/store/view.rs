//! What somebody sees in a sheet: the shown texts and looks of the cells that a reader names.

mod memory;

use std::borrow::Cow;

use sheetwrite_base::{Area, Axis, CellError, CellPos, Col, Row};
use sheetwrite_document::{
    DocumentObject, MergeArea, NumberFormat, ObjectScope, ObjectType, Problem, ProblemCode,
    SheetId, Style, StyleId,
};

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::number_format::format_text;
use crate::eval::number_locale::{NumberLocale, NumberLocales};
use crate::sheet_handle::SheetHandle;
use crate::store::cell_look::{link_style, shown_look};
use crate::store::CellStore;
use crate::types::{KIND_BOOL, KIND_ERROR, KIND_NUMBER, KIND_STRING};
use crate::window::WindowCells;
use memory::FormatPlace;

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
    /// The number locales of its columns. US English can be an empty tag.
    pub locales: Vec<&'w str>,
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
    /// view. Its text has all digits, and whoever draws it shortens it to the width of the cell.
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
            .map(|part| {
                let beneath = |column| self.column_beneath(&part.sheet_id, column);
                self.view_over(part, &beneath, locales, memory)
            })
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

    fn view_over<'w>(
        &'w self,
        part: &ViewedPart,
        beneath: &dyn Fn(Col) -> ColumnBeneath<'w>,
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
                merges: Vec::new(),
            },
        };
        reader.add_cells(&part.rows, &part.columns)?;
        reader.add_merges(part)?;
        Ok(reader.view)
    }
}

struct Reader<'w, 'r> {
    store: &'w CellStore,
    sheet: SheetHandle,
    sheet_id: &'r SheetId,
    beneath: &'r dyn Fn(Col) -> ColumnBeneath<'w>,
    locales: &'r NumberLocales,
    memory: &'r mut ViewMemory,
    view: View<'w>,
}

/// What a column gives to its cells, with places in the looks of the view.
struct ViewedColumn<'r> {
    look: u32,
    locale: &'r NumberLocale,
    locale_place: u16,
}

impl<'w> Reader<'w, '_> {
    fn add_cells(&mut self, rows: &[Row], columns: &[Col]) -> Result<(), Problem> {
        let Some(bounds) = bounds_of(rows, columns) else {
            return Ok(());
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
        let locales = self.locales;
        let shown_columns: Vec<ViewedColumn<'_>> = columns
            .iter()
            .map(|&column| {
                let beneath = (self.beneath)(column);
                Ok(ViewedColumn {
                    look: self.place_of(beneath.look),
                    locale: known_locale(locales, beneath.locale)?,
                    locale_place: self.place_of_locale(beneath.locale),
                })
            })
            .collect::<Result<_, Problem>>()?;
        let links = store.linked_areas(self.sheet_id, bounds);
        let link_looks: Vec<Option<u32>> = shown_columns
            .iter()
            .map(|column| {
                (!links.is_empty()).then(|| {
                    let look = &self.view.looks[usize_from_u32(column.look)];
                    let as_link = look.with(&link_style()).as_whole_format();
                    self.place_of(Cow::Owned(as_link))
                })
            })
            .collect();

        // A cell's number format comes from its look, and the locale from its column.
        let mut formats: Vec<Option<ViewedFormat>> =
            vec![None; self.view.looks.len() * columns.len()];
        let places = rows.iter().flat_map(|&row| {
            columns
                .iter()
                .enumerate()
                .map(move |(at, &column)| (at, CellPos { row, col: column }))
        });
        for (slot, (at, cell)) in places.enumerate() {
            let is_linked = links.iter().any(|area| area.contains(cell));
            let look = shown_look(
                own_looks[stored.style_index(slot)],
                link_looks[at].filter(|_| is_linked),
                shown_columns[at].look,
            );
            let known = &mut formats[usize_from_u32(look) * columns.len() + at];
            let format = *known.get_or_insert_with(|| {
                let style = &self.view.looks[usize_from_u32(look)];
                let code = code_of(style);
                ViewedFormat {
                    place: self.memory.format(code, shown_columns[at].locale),
                    general_locale: code.is_empty().then_some(shown_columns[at].locale_place),
                    changes_text: may_change_text(code),
                }
            });
            self.add_cell(&stored, slot, look, format);
        }

        Ok(())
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

    fn add_merges(&mut self, part: &ViewedPart) -> Result<(), Problem> {
        let Some(bounds) = bounds_of(&part.rows, &part.columns) else {
            return Ok(());
        };
        let scope = ObjectScope::Sheet(part.sheet_id.clone());
        let objects = self.store.objects.document().objects();
        for object in objects.meeting(&scope, ObjectType::Merge, &[bounds]) {
            let DocumentObject::Merge(merge) = object else {
                continue;
            };
            let covered = merge.area.area();
            let in_rows = |row: &Row| covered.lines(Axis::Row).contains(row.index());
            let in_columns = |column: &Col| covered.lines(Axis::Column).contains(column.index());
            if !part.rows.iter().any(in_rows) || !part.columns.iter().any(in_columns) {
                continue;
            }

            let first = merge.area.first();
            let at_row = part.rows.iter().position(|&row| row == first.row);
            let at_column = part.columns.iter().position(|&column| column == first.col);
            let first_cell = if let (Some(down), Some(right)) = (at_row, at_column) {
                down * part.columns.len() + right
            } else {
                self.add_cells(&[first.row], &[first.col])?;
                self.view.cells.len() - 1
            };
            self.view.merges.push(ViewedMerge {
                area: merge.area,
                first_cell: u32_from_usize(first_cell),
            });
        }

        Ok(())
    }

    /// `None` for a cell without a format of its own.
    fn own_look(&mut self, id: StyleId) -> Option<u32> {
        let styles = &self.store.styles;
        (id != StyleId::NOT_LISTED).then(|| {
            let style = styles.get(id).unwrap_or_else(|| styles.plain());
            self.place_of(Cow::Borrowed(style))
        })
    }

    fn place_of_locale(&mut self, tag: &'w str) -> u16 {
        let locales = &mut self.view.locales;
        let known = locales.iter().position(|&one| one == tag);
        let place = known.unwrap_or_else(|| {
            locales.push(tag);
            locales.len() - 1
        });
        u16::try_from(place).expect("a sheet has fewer columns than this can count")
    }

    fn place_of(&mut self, look: Cow<'w, Style>) -> u32 {
        let known = self
            .view
            .looks
            .iter()
            .position(|one| std::ptr::eq(&raw const **one, &raw const *look) || **one == *look);
        let place = known.unwrap_or_else(|| {
            self.view.looks.push(look);
            self.view.looks.len() - 1
        });
        u32_from_usize(place)
    }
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

/// A code that shows texts in another way has `@` or a fourth section.
fn may_change_text(code: &str) -> bool {
    code != "@" && (code.contains('@') || code.split(';').count() > 3)
}

fn known_locale<'l>(locales: &'l NumberLocales, tag: &str) -> Result<&'l NumberLocale, Problem> {
    locales.get(tag).ok_or_else(|| {
        Problem::new(
            ProblemCode::EditNotSupported,
            format!("How numbers look in the number locale \"{tag}\" isn't known here."),
        )
    })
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
