use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Cut, LineShift, Shift};

use super::lines::WrittenLines;
use super::FORMAT;
use crate::cell_block::CellBlock;
use crate::change::row_sort::RowSort;
use crate::change::{Change, ScatteredCells};
use crate::document::DocumentChanges;
use crate::ids::SheetId;
use crate::record::{write_list, ObjectWriter, Record};
use crate::style::{StyleId, StyleTable};
use crate::style_runs::StyleRuns;

/// Why an edit can't be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotWritable {
    /// Nobody knows what is in some of its cells: they were never loaded.
    NotLoaded,
    /// It changes tabs or settings.
    TabsOrSettings,
}

/// The styles that an edit uses, in the order of their first use.
pub(super) struct UsedStyles {
    places: FxHashMap<u32, u32>,
    ids: Vec<StyleId>,
}

/// Writes an edit that this workbook has made.
///
/// # Errors
///
/// Why it can't be written.
pub fn write_edit(changes: &[Change], styles: &StyleTable) -> Result<String, NotWritable> {
    let mut used = UsedStyles {
        places: FxHashMap::default(),
        ids: Vec::new(),
    };

    let mut out = String::new();
    let mut edit = ObjectWriter::open(&mut out);
    edit.field("format", &FORMAT);
    edit.field_with("changes", |list| {
        list.push('[');
        for (position, change) in changes.iter().enumerate() {
            if position > 0 {
                list.push(',');
            }
            write_change(change, &mut used, list)?;
        }
        list.push(']');
        Ok(())
    })?;
    edit.field_with("styles", |list| {
        let formats: Vec<_> = used.ids.iter().map(|&id| styles.get(id).cloned()).collect();
        write_list(list, &formats);
    });
    edit.close();

    Ok(out)
}

impl UsedStyles {
    pub(super) fn place(&mut self, number: u32) -> u32 {
        *self.places.entry(number).or_insert_with(|| {
            self.ids.push(StyleId::from_number(number));
            u32_from_usize(self.ids.len() - 1)
        })
    }
}

fn write_change(
    change: &Change,
    used: &mut UsedStyles,
    out: &mut String,
) -> Result<(), NotWritable> {
    let mut entry = ObjectWriter::open(out);
    match change {
        Change::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => write_cut(&mut entry, sheet, None, *cut),
        Change::CutToSheet {
            source,
            target,
            cut,
        } => write_cut(&mut entry, source, Some(target), *cut),
        Change::Shift {
            sheet,
            shift: Shift::Lines(lines),
        } => write_shift(&mut entry, sheet, *lines),
        Change::Shift {
            sheet,
            shift: Shift::Part(part),
        } => {
            write_shift(&mut entry, sheet, part.shift());
            entry.field("across", &WrittenLines(part.across()));
        }
        Change::Permute(sort) => write_sort(&mut entry, sort),

        Change::Cells {
            sheet,
            first,
            block,
        } => {
            entry.string("type", "cells");
            entry.field("sheetId", sheet);
            entry.field("first", first);
            entry.field("rowCount", &block.size().rows.get());
            entry.field_with("columns", |list| used.write_columns(block, list))?;
        }
        Change::ScatteredCells { sheet, cells } => {
            write_places(&mut entry, "scatteredCells", sheet, cells);
            used.write_only_column(cells.block(), &mut entry)?;
        }
        Change::FollowedFormulas { sheet, cells } => {
            write_places(&mut entry, "followedFormulas", sheet, cells);
            used.write_only_column(cells.block(), &mut entry)?;
        }
        Change::ClearCells(cells) => {
            entry.string("type", "clearCells");
            entry.field("sheetId", &cells.sheet_id);
            entry.field("area", &cells.area);
        }
        Change::Styles { sheet, styles } => write_styles(&mut entry, sheet, styles, used),
        Change::Document(changes) => write_document(&mut entry, changes)?,
    }
    entry.close();

    Ok(())
}

fn write_shift(entry: &mut ObjectWriter<'_>, sheet: &SheetId, shift: LineShift) {
    entry.string("type", "shift");
    entry.field("sheetId", sheet);
    match shift {
        LineShift::Insert(lines) => entry.field("insert", &WrittenLines(lines)),
        LineShift::Remove(lines) => entry.field("remove", &WrittenLines(lines)),
        LineShift::Move(moved) => entry.field_with("move", |out| {
            let mut ends = ObjectWriter::open(out);
            ends.field("from", &WrittenLines(moved.from()));
            ends.field("to", &WrittenLines(moved.landing()));
            ends.close();
        }),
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
    entry.string("type", "sort");
    entry.field("sheetId", sort.sheet_id());
    entry.field("rows", &WrittenLines(sort.rows()));
    entry.field_with("columns", |out| {
        let columns: Vec<_> = sort.columns().iter().copied().map(WrittenLines).collect();
        write_list(out, &columns);
    });
    entry.field_with("order", |out| write_list(out, sort.order().as_slice()));
}

fn write_places(entry: &mut ObjectWriter<'_>, kind: &str, sheet: &SheetId, cells: &ScatteredCells) {
    entry.string("type", kind);
    entry.field("sheetId", sheet);
    entry.field_with("places", |out| write_list(out, cells.places()));
}

fn write_styles(
    entry: &mut ObjectWriter<'_>,
    sheet: &SheetId,
    styles: &StyleRuns,
    used: &mut UsedStyles,
) {
    entry.string("type", "styles");
    entry.field("sheetId", sheet);
    entry.field("area", &styles.area());
    entry.field_with("styles", |out| {
        out.push('[');
        for (position, run) in styles.runs().iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            let place = run.style.map(|number| used.place(number));
            out.push_str(&format!("[{},", run.cell_count));
            place.write(out);
            out.push(']');
        }
        out.push(']');
    });
}

fn write_document(
    entry: &mut ObjectWriter<'_>,
    changes: &DocumentChanges,
) -> Result<(), NotWritable> {
    let DocumentChanges {
        tabs,
        settings,
        objects,
    } = changes;
    if !tabs.is_empty() || !settings.is_empty() {
        return Err(NotWritable::TabsOrSettings);
    }

    entry.string("type", "document");
    entry.field("changes", objects);
    Ok(())
}

impl UsedStyles {
    fn write_columns(&mut self, block: &CellBlock, out: &mut String) -> Result<(), NotWritable> {
        let mut contents = block.content().map(|content| content.columns());
        let mut styles = block.styles().map(|own| own.columns());

        out.push('[');
        for column in 0..block.size().columns.get() {
            if column > 0 {
                out.push(',');
            }
            let mut entry = ObjectWriter::open(out);
            let values = contents.as_mut().and_then(Iterator::next);
            let numbers = styles.as_mut().and_then(Iterator::next);
            self.write_column(values, numbers, &mut entry)?;
            entry.close();
        }
        out.push(']');

        Ok(())
    }

    fn write_only_column(
        &mut self,
        block: &CellBlock,
        entry: &mut ObjectWriter<'_>,
    ) -> Result<(), NotWritable> {
        let values = block.content().and_then(|content| content.columns().next());
        let numbers = block.styles().and_then(|own| own.columns().next());
        self.write_column(values, numbers, entry)
    }
}
