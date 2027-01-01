use std::borrow::Cow;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Cut, LineShift, Shift};

use super::lines::{MovedLines, WrittenLines, WrittenRun};
use super::{EditKind, FORMAT};
use crate::cell_block::CellBlock;
use crate::change::row_sort::RowSort;
use crate::change::{CellChange, Change, ChangeRefusal, MoveChange, NotSendable, ScatteredCells};
use crate::edits::received_block::fault_in;
use crate::ids::SheetId;
use crate::record::ObjectWriter;
use crate::style::{Style, StyleId, StyleTable};

/// The changes of an edit, without results, and only with cells that a receiver takes.
#[derive(Clone, Debug)]
pub struct SentChanges(Vec<Change>);

impl SentChanges {
    /// # Errors
    ///
    /// Why the edit can't be sent, or that there is no memory for it.
    pub fn new(mut changes: Vec<Change>) -> Result<Self, ChangeRefusal> {
        for change in &mut changes {
            match change {
                Change::Move(_) => {}
                Change::Cells(cells) => cells.block_mut().map_or(Ok(()), keep_what_was_written)?,
                Change::Document(own) if own.tabs.is_empty() && own.settings.is_empty() => {}
                Change::Document(_) => return Err(NotSendable::TabsOrSettings.into()),
            }
        }
        Ok(Self(changes))
    }
}

fn keep_what_was_written(block: &mut CellBlock) -> Result<(), ChangeRefusal> {
    let is_loaded = block
        .content()
        .is_none_or(|own| own.kinds().all(|kind| kind.is_some()));
    if !is_loaded {
        return Err(NotSendable::NotLoaded.into());
    }

    let written = match block.without_results()? {
        Cow::Owned(written) => Some(written),
        Cow::Borrowed(_) => None,
    };
    if let Some(own) = written {
        *block = own;
    }
    match fault_in(block) {
        Some(fault) => Err(NotSendable::InvalidCell(fault).into()),
        None => Ok(()),
    }
}

struct Writer<'s> {
    styles: &'s StyleTable,
    /// The styles that the edit uses, in the order of their first use.
    used: Vec<StyleId>,
    /// By the number of the style, its place in `used`, counted from 1.
    places: FxHashMap<u32, u32>,
    /// Each behind its length.
    blocks: Vec<u8>,
    block_count: u32,
}

/// Writes an edit that the workbook with these styles has made.
#[must_use]
pub fn write_edit(
    kind: EditKind,
    SentChanges(changes): &SentChanges,
    styles: &StyleTable,
) -> Vec<u8> {
    let mut writer = Writer {
        styles,
        used: Vec::new(),
        places: FxHashMap::default(),
        blocks: Vec::new(),
        block_count: 0,
    };
    let mut list = String::from("[");
    for (position, change) in changes.iter().enumerate() {
        if position > 0 {
            list.push(',');
        }
        writer.write_change(change, &mut list);
    }
    list.push(']');

    let mut json = String::new();
    let mut edit = ObjectWriter::open(&mut json);
    edit.field("format", &FORMAT);
    if let Some(word) = kind.word() {
        edit.string("kind", word);
    }
    edit.list("styles", &writer.used_styles());
    edit.json("changes", &list);
    edit.close();

    let mut out = Vec::with_capacity(4 + json.len() + writer.blocks.len());
    write_part(&mut out, json.as_bytes());
    out.extend_from_slice(&writer.blocks);
    out
}

fn write_part(out: &mut Vec<u8>, part: &[u8]) {
    out.extend_from_slice(&u32_from_usize(part.len()).to_le_bytes());
    out.extend_from_slice(part);
}

impl Writer<'_> {
    fn used_styles(&self) -> Vec<Style> {
        let used = self.used.iter();
        used.filter_map(|&id| self.styles.get(id).cloned())
            .collect()
    }

    /// 0 for no format of its own.
    fn place_of(&mut self, number: u32) -> u32 {
        let id = StyleId::from_number(number);
        if self.styles.get(id).is_none() {
            return 0;
        }

        *self.places.entry(number).or_insert_with(|| {
            self.used.push(id);
            u32_from_usize(self.used.len())
        })
    }

    fn write_change(&mut self, change: &Change, out: &mut String) {
        let mut entry = ObjectWriter::open(out);
        match change {
            Change::Move(moved) => write_move(&mut entry, moved),
            Change::Cells(cells) => self.write_cells(&mut entry, cells),
            Change::Document(changes) => {
                entry.string("type", "document");
                entry.field_always("changes", &changes.objects);
            }
        }
        entry.close();
    }

    fn write_cells(&mut self, entry: &mut ObjectWriter<'_>, change: &CellChange) {
        match change {
            CellChange::Block { sheet, cells } => {
                let size = cells.block().size();
                entry.string("type", "cells");
                entry.field("sheetId", sheet);
                entry.field("first", &cells.area().first());
                entry.field("rowCount", &size.rows.get());
                entry.field("columnCount", &size.columns.get());
                entry.field_always("block", &self.add_block(cells.block()));
            }
            CellChange::ScatteredCells { sheet, cells } => {
                self.write_places(entry, "scatteredCells", sheet, cells);
            }
            CellChange::FollowedFormulas { sheet, cells } => {
                self.write_places(entry, "followedFormulas", sheet, cells);
            }
            CellChange::ClearCells(cells) => {
                entry.string("type", "clearCells");
                entry.field("sheetId", &cells.sheet_id);
                entry.field("area", &cells.area);
            }
            CellChange::Styles { sheet, styles } => {
                let runs = styles.runs().iter().map(|run| WrittenRun {
                    cell_count: run.cell_count,
                    style: run.style.map(|number| self.place_of(number)),
                });
                let places: Vec<_> = runs.collect();

                entry.string("type", "styles");
                entry.field("sheetId", sheet);
                entry.field("area", &styles.area());
                entry.list("styles", &places);
            }
        }
    }

    fn write_places(
        &mut self,
        entry: &mut ObjectWriter<'_>,
        kind: &str,
        sheet: &SheetId,
        cells: &ScatteredCells,
    ) {
        entry.string("type", kind);
        entry.field("sheetId", sheet);
        entry.list("places", cells.places());
        entry.field_always("block", &self.add_block(cells.block()));
    }

    /// Returns its place among the blocks.
    fn add_block(&mut self, block: &CellBlock) -> u32 {
        let bytes = if block.styles().is_some() {
            let mut sent = block.clone();
            sent.change_styles(&mut |number| self.place_of(number));
            sent.to_bytes()
        } else {
            block.to_bytes()
        };
        write_part(&mut self.blocks, &bytes);
        self.block_count += 1;
        self.block_count - 1
    }
}

fn write_move(entry: &mut ObjectWriter<'_>, moved: &MoveChange) {
    match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => write_cut(entry, sheet, None, *cut),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => write_cut(entry, source, Some(target), *cut),
        MoveChange::Shift {
            sheet,
            shift: Shift::Lines(lines),
        } => write_shift(entry, sheet, *lines),
        MoveChange::Shift {
            sheet,
            shift: Shift::Part(part),
        } => {
            write_shift(entry, sheet, part.shift());
            entry.field("across", &WrittenLines(part.across()));
        }
        MoveChange::Permute(sort) => write_sort(entry, sort),
    }
}

fn write_shift(entry: &mut ObjectWriter<'_>, sheet: &SheetId, shift: LineShift) {
    entry.string("type", "shift");
    entry.field("sheetId", sheet);
    match shift {
        LineShift::Insert(lines) => entry.field("insert", &WrittenLines(lines)),
        LineShift::Remove(lines) => entry.field("remove", &WrittenLines(lines)),
        LineShift::Move(moved) => {
            let ends = MovedLines {
                from: WrittenLines(moved.from()),
                to: WrittenLines(moved.landing()),
            };
            entry.field("move", &ends);
        }
    }
}

fn write_cut(entry: &mut ObjectWriter<'_>, source: &SheetId, target: Option<&SheetId>, cut: Cut) {
    entry.string("type", "cut");
    entry.field("sheetId", source);
    entry.field("source", &cut.source());
    if let Some(sheet) = target {
        entry.field("targetSheetId", sheet);
    }
    entry.field("first", &cut.target().first());
}

fn write_sort(entry: &mut ObjectWriter<'_>, sort: &RowSort) {
    let columns: Vec<_> = sort.columns().iter().copied().map(WrittenLines).collect();
    entry.string("type", "sort");
    entry.field("sheetId", sort.sheet_id());
    entry.field("rows", &WrittenLines(sort.rows()));
    entry.list("columns", &columns);
    entry.list("order", sort.order().as_slice());
}
