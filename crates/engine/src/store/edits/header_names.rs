//! The header cell of a table shows the name of its column, so writing there renames
//! the column. Recorded in Excel 16.0 (build 20625).
//!
//! The name is worked out whenever a change is applied, never sent along: a taken one
//! gets a number, and which one is taken depends on the edits before.

use std::borrow::Cow;

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellPos, Col};
use sheetwrite_document::{
    AllowedChange, BlockCell, BlockError, BlockParts, BlockSize, CellBlock, CellBlockBuilder,
    CellOffset, CellSource, Change, DocumentObject, HeaderText, ObjectChange, ObjectScope,
    ObjectType, ScatteredCells, SheetArea, SheetId, TypedHeaders,
};

use crate::calc::same_name;
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::{boolean_text, text_from_value};
use crate::formula_rewrite::rename_columns;
use crate::store::CellStore;
use crate::types::Value;

/// What an edit does beside writing its cells.
#[derive(Default)]
pub(super) struct NamedHeaders {
    /// The tables with their new names.
    pub(super) tables: Vec<ObjectChange>,
    /// The names, for header cells that got something else.
    pub(super) cells: Vec<Change>,
}

struct TypedHeader<'c> {
    at: CellPos,
    /// The same in every language and number format.
    text: Cow<'c, str>,
    is_text: bool,
}

/// In the order of the edit.
struct HeadersOfSheet<'c> {
    sheet_id: &'c SheetId,
    typed: Vec<TypedHeader<'c>>,
}

/// A table whose columns get other names.
struct RenamedTable {
    sheet_id: SheetId,
    area: Area,
    name: String,
    /// From the old name to the new one.
    columns: Vec<(HeaderText, HeaderText)>,
}

impl CellStore {
    pub(super) fn writes_headers<'c>(&self, changes: impl IntoIterator<Item = &'c Change>) -> bool {
        !self.typed_headers(changes).is_empty()
    }

    /// Changes nothing yet, so that an edit can still be refused.
    pub(super) fn headers_named_by<'c>(
        &self,
        changes: impl IntoIterator<Item = &'c Change>,
    ) -> Result<NamedHeaders, BlockError> {
        let mut named = NamedHeaders::default();
        for HeadersOfSheet { sheet_id, typed } in self.typed_headers(changes) {
            let texts: Vec<_> = typed.iter().map(|own| (own.at, &*own.text)).collect();
            let TypedHeaders { tables, shown } = self.document().type_headers(sheet_id, &texts);

            // Of two contents for one cell, the later one stays in it.
            let written: FxHashMap<_, _> = typed
                .iter()
                .map(|own| (own.at, own.is_text.then_some(&*own.text)))
                .collect();
            let other: Vec<_> = shown
                .into_iter()
                .filter(|(at, name)| written.get(at) != Some(&Some(name.as_str())))
                .collect();

            named.tables.extend(tables);
            named.cells.extend(texts_in_cells(sheet_id, &other)?);
        }

        Ok(named)
    }

    /// The formulas of an author are typed with the names before the edit, and written
    /// with the names after it.
    pub(super) fn with_names_after(
        &self,
        allowed: Vec<AllowedChange>,
    ) -> Result<Vec<AllowedChange>, BlockError> {
        let named = self.headers_named_by(allowed.iter().map(AllowedChange::change))?;
        let tables = named.tables.iter();
        let renamed: Vec<_> = tables
            .filter_map(|change| self.renamed_table(change))
            .collect();
        if renamed.is_empty() {
            return Ok(allowed);
        }

        let list = allowed.into_iter();
        list.map(|change| {
            change.with_formulas(&|sheet_id, at, formula| {
                let after = with_new_names(formula, (sheet_id, at), &renamed);
                (after != formula).then_some(after)
            })
        })
        .collect()
    }

    fn renamed_table(&self, change: &ObjectChange) -> Option<RenamedTable> {
        let ObjectChange::Put {
            scope: scope @ ObjectScope::Sheet(sheet_id),
            object: DocumentObject::Table(after),
        } = change
        else {
            return None;
        };

        let objects = self.document().objects();
        let here = objects.meeting(scope, ObjectType::Table, &[after.area]);
        let before = here.into_iter().find_map(|object| {
            if let DocumentObject::Table(table) = object {
                (table.id == after.id).then_some(table)
            } else {
                None
            }
        })?;

        let columns = before.columns.as_slice().iter();
        let names = columns
            .zip(after.columns.as_slice())
            .filter(|(old, new)| old.name != new.name)
            .map(|(old, new)| (old.name.clone(), new.name.clone()));
        Some(RenamedTable {
            sheet_id: sheet_id.clone(),
            area: after.area,
            name: after.name.as_str().to_owned(),
            columns: names.collect(),
        })
    }

    /// What the changes put into header cells.
    fn typed_headers<'c>(
        &self,
        changes: impl IntoIterator<Item = &'c Change>,
    ) -> Vec<HeadersOfSheet<'c>> {
        let mut by_sheet: Vec<HeadersOfSheet<'_>> = Vec::new();
        for change in changes {
            let (sheet_id, typed) = match change {
                Change::Cells {
                    sheet,
                    first,
                    block,
                } => (sheet, self.typed_in_block(sheet, *first, block)),
                Change::ScatteredCells { sheet, cells } => {
                    (sheet, self.typed_in_places(sheet, cells))
                }
                Change::ClearCells(area) => (&area.sheet_id, self.cleared(area)),
                Change::Shift { .. }
                | Change::CutToSheet { .. }
                | Change::Permute(_)
                | Change::Styles { .. }
                | Change::Document(_) => continue,
            };
            if typed.is_empty() {
                continue;
            }

            match by_sheet.iter_mut().find(|own| own.sheet_id == sheet_id) {
                Some(own) => own.typed.extend(typed),
                None => by_sheet.push(HeadersOfSheet { sheet_id, typed }),
            }
        }

        by_sheet
    }

    fn typed_in_block<'c>(
        &self,
        sheet_id: &SheetId,
        first: CellPos,
        block: &'c CellBlock,
    ) -> Vec<TypedHeader<'c>> {
        let Some((content, area)) = block.content().zip(area_of(first, block.size())) else {
            return Vec::new();
        };

        let headers = self.document().headers_in(sheet_id, area).into_iter();
        headers
            .flat_map(cells_of_row)
            .filter_map(|at| {
                let offset = CellOffset {
                    row: at.row.index() - first.row.index(),
                    column: at.col.index() - first.col.index(),
                };
                TypedHeader::new(at, content.cell(offset)?)
            })
            .collect()
    }

    fn typed_in_places<'c>(
        &self,
        sheet_id: &SheetId,
        cells: &'c ScatteredCells,
    ) -> Vec<TypedHeader<'c>> {
        let places = cells.places();
        let Some((content, around)) = cells.block().content().zip(area_around(places)) else {
            return Vec::new();
        };

        let mut headers_by_row: FxHashMap<_, Vec<Area>> = FxHashMap::default();
        for header in self.document().headers_in(sheet_id, around) {
            let in_row = headers_by_row.entry(header.first().row).or_default();
            in_row.push(header);
        }

        (0..)
            .zip(places)
            .filter(|(_, at)| {
                let headers = headers_by_row.get(&at.row);
                headers.is_some_and(|own| own.iter().any(|header| header.contains(**at)))
            })
            .filter_map(|(row, at)| {
                TypedHeader::new(*at, content.cell(CellOffset { row, column: 0 })?)
            })
            .collect()
    }

    fn cleared(&self, cells: &SheetArea) -> Vec<TypedHeader<'static>> {
        let headers = self.document().headers_in(&cells.sheet_id, cells.area);

        headers
            .into_iter()
            .flat_map(cells_of_row)
            .filter_map(|at| TypedHeader::new(at, BlockCell::Blank))
            .collect()
    }
}

impl RenamedTable {
    fn name_after(&self, column: &str) -> Option<&str> {
        let mut names = self.columns.iter();
        let (_, after) = names.find(|(before, _)| same_name(before.as_str(), column))?;
        Some(after.as_str())
    }
}

impl<'c> TypedHeader<'c> {
    /// `None` for a cell that isn't loaded: nobody typed that.
    fn new(at: CellPos, cell: BlockCell<'c>) -> Option<Self> {
        let text = match cell {
            BlockCell::Blank => Cow::Borrowed(""),
            BlockCell::Text(text) => Cow::Borrowed(text),
            BlockCell::Number(number) => {
                let value = Value::Number(number);
                Cow::Owned(text_from_value(&value).ok()?.into_owned())
            }
            BlockCell::Bool(is_true) => Cow::Borrowed(boolean_text(is_true)),
            BlockCell::Error(error) => Cow::Borrowed(error.shown_text()),
            // As Excel does, whatever the formula gives.
            BlockCell::Formula(_) => Cow::Borrowed("0"),
            BlockCell::NotLoaded => return None,
        };

        Some(Self {
            at,
            text,
            is_text: matches!(cell, BlockCell::Text(_)),
        })
    }
}

/// A formula in a table can name its columns without the table.
fn with_new_names(
    formula: &str,
    (sheet_id, at): (&SheetId, CellPos),
    renamed: &[RenamedTable],
) -> String {
    let around = renamed
        .iter()
        .find(|table| table.sheet_id == *sheet_id && table.area.contains(at));

    rename_columns(formula, &|owner, column| {
        let table = if owner.is_empty() {
            around
        } else {
            renamed.iter().find(|table| same_name(&table.name, owner))
        };
        table?.name_after(column)
    })
}

/// The names of a saved table's columns after what its header cells hold. A cell with a
/// number has it in `numbers`, and the others have NaN there and their text in `texts`.
/// `None` when the lists don't fit together.
#[must_use]
pub fn names_from_headers(
    names: &[String],
    positions: &[u32],
    texts: &[String],
    numbers: &[f64],
) -> Option<Vec<String>> {
    if texts.len() != positions.len() || numbers.len() != positions.len() {
        return None;
    }

    let shown: Vec<_> = texts
        .iter()
        .zip(numbers)
        .map(|(text, &number)| {
            let value = Value::Number(number);
            let of_number = text_from_value(&value).ok();
            of_number.map_or(Cow::Borrowed(text.as_str()), |own| {
                Cow::Owned(own.into_owned())
            })
        })
        .collect();
    let typed: Vec<_> = positions
        .iter()
        .zip(&shown)
        .map(|(&position, text)| (usize_from_u32(position), &**text))
        .collect();

    let after = sheetwrite_document::names_from_headers(names, &typed)?;
    Some(after.iter().map(|name| name.as_str().to_owned()).collect())
}

fn texts_in_cells(
    sheet_id: &SheetId,
    names: &[(CellPos, HeaderText)],
) -> Result<Option<Change>, BlockError> {
    let Some(size) = BlockSize::new(u32_from_usize(names.len()), 1) else {
        return Ok(None);
    };

    let mut block = CellBlockBuilder::new(size, BlockParts::Content)?;
    for (row, (_, name)) in (0..).zip(names) {
        let text = block.add_text(name.as_str())?;
        block.set_content(CellOffset { row, column: 0 }, CellSource::Text(text))?;
    }

    let places = names.iter().map(|(at, _)| *at).collect();
    let scattered = ScatteredCells::new(places, block.finish());
    Ok(scattered.map(|cells| Change::ScatteredCells {
        sheet: sheet_id.clone(),
        cells,
    }))
}

fn area_of(first: CellPos, size: BlockSize) -> Option<Area> {
    let (row, column) = (first.row.index(), first.col.index());
    let last = (
        row.checked_add(size.rows.get() - 1)?,
        column.checked_add(size.columns.get() - 1)?,
    );

    area_between((row, column), last)
}

fn area_around(places: &[CellPos]) -> Option<Area> {
    let rows = places.iter().map(|at| at.row);
    let columns = places.iter().map(|at| at.col);
    let first = CellPos {
        row: rows.clone().min()?,
        col: columns.clone().min()?,
    };
    let last = CellPos {
        row: rows.max()?,
        col: columns.max()?,
    };

    Some(Area::new(first, last))
}

fn cells_of_row(area: Area) -> impl Iterator<Item = CellPos> {
    let first = area.first();
    (first.col.index()..=area.last().col.index())
        .filter_map(Col::new)
        .map(move |column| CellPos {
            col: column,
            ..first
        })
}
