//! The header cell of a table shows the name of its column, so writing there renames
//! the column. Recorded in Excel 16.0 (build 20625).
//!
//! The name is worked out whenever a change is applied, never sent along: a taken one
//! gets a number, and which one is taken depends on the edits before.

use std::borrow::Cow;
use std::collections::BTreeSet;

use rustc_hash::FxHashMap;
use sheetwrite_base::{same_name, Area, CellPos, Shift};
use sheetwrite_document::{
    AllowedChange, BlockCell, BlockCells, BlockError, BlockParts, BlockSize, CellBlockBuilder,
    CellChange, CellOffset, CellSource, Change, DocumentObject, HeaderText, MoveChange, NewName,
    NewNames, ObjectChange, ObjectKey, ObjectScope, ObjectType, ScatteredCells, SheetArea, SheetId,
    TypedHeaders,
};

use crate::calc::NameAfter;
use crate::convert::u32_from_usize;
use crate::formula_rewrite::rename_tables;
use crate::store::tables::header_text;
use crate::store::CellStore;

/// What an edit does beside writing its cells.
#[derive(Default)]
pub(super) struct NamedHeaders {
    /// The tables with their new names.
    pub(super) tables: Vec<ObjectChange>,
    /// The names, for header cells that got something else.
    pub(super) cells: Vec<CellChange>,
}

/// What names columns only after the cells of now are written.
#[derive(Clone, Copy, Default)]
pub(super) struct NamedLater<'n> {
    /// As a whole, they bring their names with them: an undo writes the old cells before the
    /// old table.
    pub(super) tables: &'n [ObjectKey],
    /// What a cut takes or writes over is asked behind it. Until then the cells can be blank
    /// under a table that goes.
    pub(super) next: Option<&'n MoveChange>,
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

/// Where a cut takes cells away and where it puts them. `None` for any other move.
const fn areas_of_cut(moved: &MoveChange) -> Option<[(&SheetId, Area); 2]> {
    match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => Some([(sheet, cut.source()), (sheet, cut.target())]),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => Some([(source, cut.source()), (target, cut.target())]),
        MoveChange::Shift { .. } | MoveChange::Permute(_) => None,
    }
}

impl NamedHeaders {
    pub(super) const fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.cells.is_empty()
    }
}

impl CellStore {
    /// Changes nothing yet, so that an edit can still be refused.
    pub(super) fn headers_named_by<'c>(
        &self,
        changes: impl IntoIterator<Item = &'c CellChange>,
        later: NamedLater<'_>,
    ) -> Result<NamedHeaders, BlockError> {
        let of_cut = later.next.and_then(areas_of_cut);
        let is_cut = |sheet_id: &SheetId, at: CellPos| {
            let mut areas = of_cut.iter().flatten();
            areas.any(|(sheet, area)| *sheet == sheet_id && area.contains(at))
        };
        let has_own_names = |sheet_id: &SheetId, at: CellPos| {
            later.tables.iter().any(|key| {
                let object = self.document().objects().object(key);
                let on_sheet = matches!(&key.scope, ObjectScope::Sheet(own) if own == sheet_id);
                on_sheet
                    && matches!(object, Some(DocumentObject::Table(table))
                        if table.area.contains(at))
            })
        };
        let mut named = NamedHeaders::default();
        for HeadersOfSheet {
            sheet_id,
            mut typed,
        } in self.typed_headers(changes)
        {
            typed.retain(|own| !has_own_names(sheet_id, own.at) && !is_cut(sheet_id, own.at));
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

    /// What a move leaves to do for the headers: a cut can empty them or bring other
    /// contents, and an inserted column shows its new name.
    pub(super) fn headers_after_move(
        &self,
        moved: &MoveChange,
    ) -> Result<NamedHeaders, BlockError> {
        if let MoveChange::Shift { sheet, shift } = moved {
            let inserted = self.document().inserted_headers(sheet, *shift);
            if !inserted.is_empty() {
                return Ok(NamedHeaders {
                    tables: Vec::new(),
                    cells: Vec::from_iter(texts_in_cells(sheet, &inserted)?),
                });
            }
        }

        let contents = self.headers_after_cut(moved)?;
        self.headers_named_by(&contents, NamedLater::default())
    }

    /// What is left to do where a table among `changed` has other names than its header cells.
    pub(super) fn headers_of_tables(
        &self,
        changed: &BTreeSet<ObjectKey>,
    ) -> Result<NamedHeaders, BlockError> {
        let mut contents = Vec::new();
        for key in changed {
            let object = self.document().objects().object(key);
            if let (ObjectScope::Sheet(sheet), Some(DocumentObject::Table(table))) =
                (&key.scope, object)
            {
                contents.extend(self.contents_of_headers(sheet, table.area)?);
            }
        }
        self.headers_named_by(&contents, NamedLater::default())
    }

    /// What the header cells hold where a cut has taken cells away or put them, as if it
    /// were written there. Empty for any other move.
    fn headers_after_cut(&self, moved: &MoveChange) -> Result<Vec<CellChange>, BlockError> {
        let mut contents = Vec::new();
        for (sheet_id, area) in areas_of_cut(moved).into_iter().flatten() {
            contents.extend(self.contents_of_headers(sheet_id, area)?);
        }

        Ok(contents)
    }

    /// As if what the header cells in the area hold were written there.
    fn contents_of_headers(
        &self,
        sheet_id: &SheetId,
        area: Area,
    ) -> Result<Vec<CellChange>, BlockError> {
        let Some(sheet) = self.tabs.with_id(sheet_id) else {
            return Ok(Vec::new());
        };

        let headers = self.document().headers_in(sheet_id, area).into_iter();
        headers
            .map(|header| {
                let block = self.block_before(sheet, header, BlockParts::Content)?;
                let cells = BlockCells::new(header, block).ok_or(BlockError::InvalidContent)?;
                Ok(CellChange::Block {
                    sheet: sheet_id.clone(),
                    cells,
                })
            })
            .collect()
    }

    /// The formulas of an author are typed with the names before the edit, and written
    /// with the names after it.
    pub(super) fn with_names_after(
        &self,
        allowed: Vec<AllowedChange>,
    ) -> Result<Vec<AllowedChange>, BlockError> {
        let written = allowed.iter().filter_map(|own| match own.change() {
            Change::Cells(cells) => Some(cells),
            Change::Move(_) | Change::Document(_) => None,
        });
        let named = self.headers_named_by(written, NamedLater::default())?;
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
                let after = with_new_names(formula, Some((sheet_id, at)), &renamed);
                (after != formula).then_some(after)
            })
        })
        .collect()
    }

    fn renamed_table(&self, change: &ObjectChange) -> Option<NewNames> {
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
            .map(|(old, new)| {
                let called = NewName::Called(new.name.as_str().to_owned());
                (old.name.as_str().to_owned(), called)
            });
        Some(NewNames {
            sheet_id: sheet_id.clone(),
            area: after.area,
            name: after.name.as_str().to_owned(),
            new_name: None,
            columns: names.collect(),
        })
    }

    /// What the changes put into header cells.
    fn typed_headers<'c>(
        &self,
        changes: impl IntoIterator<Item = &'c CellChange>,
    ) -> Vec<HeadersOfSheet<'c>> {
        let mut by_sheet: Vec<HeadersOfSheet<'_>> = Vec::new();
        for change in changes {
            let (sheet_id, typed) = match change {
                CellChange::Block { sheet, cells } => (sheet, self.typed_in_block(sheet, cells)),
                CellChange::ScatteredCells { sheet, cells } => {
                    (sheet, self.typed_in_places(sheet, cells))
                }
                CellChange::ClearCells(area) => (&area.sheet_id, self.cleared(area)),
                CellChange::Styles { .. } | CellChange::FollowedFormulas { .. } => continue,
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
        cells: &'c BlockCells,
    ) -> Vec<TypedHeader<'c>> {
        // A block of formats types nothing.
        let Some(content) = cells.block().content() else {
            return Vec::new();
        };

        let first = cells.area().first();
        let headers = self
            .document()
            .headers_in(sheet_id, cells.area())
            .into_iter();
        headers
            .flat_map(Area::cells)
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
        // Without content or without places, nothing is typed.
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
            .flat_map(Area::cells)
            .filter_map(|at| TypedHeader::new(at, BlockCell::Blank))
            .collect()
    }
}

impl<'c> TypedHeader<'c> {
    /// `None` for a cell that isn't loaded: nobody typed that.
    fn new(at: CellPos, cell: BlockCell<'c>) -> Option<Self> {
        let text = match cell {
            BlockCell::NotLoaded => return None,
            BlockCell::Blank => Cow::Borrowed(""),
            // As Excel does, whatever the formula gives.
            BlockCell::Formula(_) => Cow::Borrowed("0"),
            BlockCell::Text(_)
            | BlockCell::Number(_)
            | BlockCell::Bool(_)
            | BlockCell::Error(_) => header_text(cell)?,
        };

        Some(Self {
            at,
            text,
            is_text: matches!(cell, BlockCell::Text(_)),
        })
    }
}

/// A formula in a table can name its columns without the table.
pub(super) fn with_new_names(
    formula: &str,
    cell: Option<(&SheetId, CellPos)>,
    renamed: &[NewNames],
) -> String {
    let around = cell.and_then(|(sheet_id, at)| {
        let mut tables = renamed.iter();
        tables.find(|table| table.sheet_id == *sheet_id && table.area.contains(at))
    });
    let called = |name: &str| renamed.iter().find(|table| same_name(&table.name, name));

    rename_tables(
        formula,
        &|name| called(name)?.new_name.as_ref().map(name_after),
        &|owner, column| {
            let table = if owner.is_empty() {
                around
            } else {
                called(owner)
            };
            let mut columns = table?.columns.iter();
            let (_, now) = columns.find(|(before, _)| same_name(before, column))?;
            Some(name_after(now))
        },
    )
}

fn name_after(now: &NewName) -> NameAfter<'_> {
    match now {
        NewName::Called(name) => NameAfter::Called(name),
        NewName::Gone => NameAfter::Gone,
    }
}

fn texts_in_cells(
    sheet_id: &SheetId,
    names: &[(CellPos, HeaderText)],
) -> Result<Option<CellChange>, BlockError> {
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
    Ok(scattered.map(|cells| CellChange::ScatteredCells {
        sheet: sheet_id.clone(),
        cells,
    }))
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
