//! Cells in columns. Neighbours that hold the same are one entry, `[count, value]`.

use std::ops::Range;

use sheetwrite_base::JsonKind;

use super::write::{NotWritable, UsedStyles};
use crate::cell_block::builder::CellBlockBuilder;
use crate::cell_block::{BlockCell, CellOffset};
use crate::edits::cell_input::CellInput;
use crate::record::{
    write_number, write_string, write_whole_number, Fields, Input, ObjectWriter, Record,
};

impl UsedStyles {
    pub(super) fn write_column<'c>(
        &mut self,
        values: Option<impl Iterator<Item = BlockCell<'c>>>,
        styles: Option<&[u32]>,
        entry: &mut ObjectWriter<'_>,
    ) -> Result<(), NotWritable> {
        if let Some(cells) = values {
            entry.field_with("values", |out| {
                let same = |one: &BlockCell<'_>, other: &BlockCell<'_>| one.same_source(other);
                write_runs(cells, same, out, |count, cell, list| {
                    if count == 1 {
                        return write_value(&cell, list);
                    }
                    open_run(count, list);
                    write_value(&cell, list)?;
                    list.push(']');
                    Ok(())
                })
            })?;
        }

        if let Some(numbers) = styles {
            entry.field_with("styles", |out| {
                write_runs(
                    numbers.iter(),
                    |one, other| one == other,
                    out,
                    |count, number, list| {
                        open_run(count, list);
                        self.place(*number).write(list);
                        list.push(']');
                        Ok(())
                    },
                )
            })?;
        }

        Ok(())
    }
}

fn open_run(count: i64, out: &mut String) {
    out.push('[');
    write_whole_number(out, count);
    out.push(',');
}

fn write_runs<T>(
    entries: impl Iterator<Item = T>,
    are_same: impl Fn(&T, &T) -> bool,
    out: &mut String,
    mut write: impl FnMut(i64, T, &mut String) -> Result<(), NotWritable>,
) -> Result<(), NotWritable> {
    let mut rest = entries.peekable();
    let mut is_first = true;

    out.push('[');
    while let Some(entry) = rest.next() {
        let mut count = 1;
        while rest.next_if(|next| are_same(&entry, next)).is_some() {
            count += 1;
        }

        if !is_first {
            out.push(',');
        }
        is_first = false;
        write(count, entry, out)?;
    }
    out.push(']');

    Ok(())
}

/// In the form that [`CellInput`] reads.
fn write_value(cell: &BlockCell<'_>, out: &mut String) -> Result<(), NotWritable> {
    let named = |name: &str, text: &str, list: &mut String| {
        let mut object = ObjectWriter::open(list);
        object.string(name, text);
        object.close();
    };

    match cell {
        BlockCell::Blank => out.push_str("null"),
        BlockCell::Number(number) => write_number(out, *number),
        BlockCell::Text(text) => write_string(out, text),
        BlockCell::Bool(is_true) => is_true.write(out),
        BlockCell::Error(error) => named("error", error.shown_text(), out),
        BlockCell::Formula(formula) => named("formula", formula.text(), out),
        BlockCell::NotLoaded => return Err(NotWritable::NotLoaded),
    }
    Ok(())
}

/// Reads the `values` and `styles` of one column into the block, each if the block has
/// that part.
pub(super) struct ColumnReader<'b> {
    pub(super) block: &'b mut CellBlockBuilder,
    pub(super) row_count: u32,
    pub(super) style_count: usize,
    pub(super) only_formulas: bool,
}

impl ColumnReader<'_> {
    pub(super) fn read_values(&mut self, column: u32, fields: &Fields<'_, '_>) {
        fields.read("values", |input| {
            read_runs(input, self.row_count, |rows, entry| {
                let cell = CellInput::read(entry);
                if self.only_formulas && !matches!(cell, CellInput::Formula(_)) {
                    entry.explain(|| "needs a formula".to_owned());
                }

                let written = cell.source(self.block).and_then(|source| {
                    let mut offsets = rows.map(|row| CellOffset { row, column });
                    offsets.try_for_each(|at| self.block.set_content(at, source))
                });
                if written.is_err() {
                    entry.refuse();
                }
            });
        });
    }

    pub(super) fn read_styles(&mut self, column: u32, fields: &Fields<'_, '_>) {
        fields.read("styles", |input| {
            read_runs(input, self.row_count, |rows, entry| {
                let place = read_place(entry, self.style_count);
                let mut offsets = rows.map(|row| CellOffset { row, column });
                if offsets.any(|at| self.block.set_style(at, place).is_err()) {
                    entry.refuse();
                }
            });
        });
    }
}

/// A place in the list of the edit's styles.
pub(super) fn read_place(input: &mut Input<'_, '_>, style_count: usize) -> u32 {
    let place = u32::read(input);
    if usize::try_from(place).is_ok_and(|index| index < style_count) {
        return place;
    }

    input.explain(|| format!("is {place}, and the edit has {style_count} styles"));
    0
}

/// `read` gets the rows of each entry. Together they are all rows of the column.
fn read_runs<'t>(
    input: &mut Input<'t, '_>,
    row_count: u32,
    mut read: impl FnMut(Range<u32>, &mut Input<'t, '_>),
) {
    let mut row = 0;
    input.each_entry(usize::MAX, |entry| {
        if entry.kind() != Some(JsonKind::Array) {
            read(rows_from(&mut row, 1, row_count, entry), entry);
            return;
        }

        let mut count = None;
        let mut is_read = false;
        entry.each_entry(2, |part| match count {
            None => count = Some(u32::read(part)),
            Some(rows) => {
                read(rows_from(&mut row, rows, row_count, part), part);
                is_read = true;
            }
        });
        if !is_read {
            entry.explain(|| "needs a count and what so many cells hold".to_owned());
        }
    });

    if row < row_count {
        input.explain(|| format!("ends after {row} of {row_count} cells"));
    }
}

fn rows_from(row: &mut u32, count: u32, row_count: u32, input: &Input<'_, '_>) -> Range<u32> {
    let first = *row;
    if count == 0 || count > row_count - first {
        input.explain(|| format!("goes past the {row_count} cells of the column, or has none"));
        return first..first;
    }

    *row += count;
    first..*row
}
