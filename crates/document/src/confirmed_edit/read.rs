use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Cut, LineMove, LineShift, Lines, PartShift, Shift};

use super::cells::{read_place, ColumnReader};
use super::lines::WrittenLines;
use super::{ConfirmedEdit, EditReadError, FORMAT};
use crate::block_area::area_of_block;
use crate::cell_block::builder::{BlockParts, CellBlockBuilder};
use crate::cell_block::{BlockSize, CellBlock};
use crate::change::row_sort::RowSort;
use crate::change::{Change, ScatteredCells};
use crate::document::DocumentChanges;
use crate::edits::plan::CELLS_MAX;
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::record::{from_json_with_reader, Fields, Input};
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;
use crate::style::CELL_FORMATS_MAX;
use crate::style_runs::{StyleRun, StyleRuns};

struct Reader {
    style_count: usize,
    /// How many more cells the edit may write.
    cells_left: u64,
}

impl ConfirmedEdit {
    /// # Errors
    ///
    /// Why the text is no edit that this version understands. Nothing of it is skipped.
    pub fn read(text: &str, bytes_max: usize) -> Result<Self, EditReadError> {
        if text.len() > bytes_max {
            return Err(EditReadError::TooLong { bytes_max });
        }

        from_json_with_reader(text, read_edit).map_err(|error| {
            newer_format(text).map_or(EditReadError::Invalid(error), EditReadError::NewerFormat)
        })
    }
}

/// A newer edit can have fields and changes that are unknown here. That it is newer says
/// more than the first of them.
fn newer_format(text: &str) -> Option<u32> {
    let format = from_json_with_reader(text, |input| {
        let mut found = None;
        input.each_member(usize::MAX, |name, member| {
            if name == "format" {
                found = member.whole_number::<u32>();
            }
        });
        found
    });
    format.ok().flatten().filter(|&number| number > FORMAT)
}

fn read_edit(input: &mut Input<'_, '_>) -> ConfirmedEdit {
    let fields = Fields::open(input, &["format", "changes", "styles"]);
    let format: u32 = fields.field("format");
    if format != FORMAT {
        fields.refuse("format");
    }

    // One entry can say that a cell has no format of its own.
    let styles = fields.read("styles", |list| list.list(CELL_FORMATS_MAX + 1));
    let mut reader = Reader {
        style_count: styles.len(),
        cells_left: CELLS_MAX,
    };
    let mut changes = Vec::new();
    fields.read("changes", |list| {
        list.each_entry(usize::MAX, |entry| changes.push(reader.change(entry)));
    });

    ConfirmedEdit { styles, changes }
}

/// In place of a change that can't be read. The edit is refused then.
fn refused(input: &Input<'_, '_>) -> Change {
    input.refuse();
    Change::Document(DocumentChanges::default())
}

impl Reader {
    fn change(&mut self, input: &mut Input<'_, '_>) -> Change {
        let kind = input.text_of_member("type");
        let read = match kind.as_deref() {
            Some("shift") => read_shift(input),
            Some("cut") => read_cut(input),
            Some("sort") => read_sort(input),
            Some("cells") => self.cells(input),
            Some("scatteredCells") => self.scattered(input, false),
            Some("followedFormulas") => self.scattered(input, true),
            Some("clearCells") => Some(read_cleared(input)),
            Some("styles") => self.styles(input),
            Some("document") => {
                let fields = Fields::open(input, &["type", "changes"]);
                let objects: ObjectChanges = fields.field("changes");
                Some(Change::Document(objects.into()))
            }
            _ => {
                input.explain(|| "has a type that names no kind of change".to_owned());
                None
            }
        };

        read.unwrap_or_else(|| refused(input))
    }

    fn cells(&mut self, input: &mut Input<'_, '_>) -> Option<Change> {
        let fields = Fields::open(input, &["type", "sheetId", "first", "rowCount", "columns"]);
        let first: CellPos = fields.field("first");
        let row_count = fields.field("rowCount");

        let block = fields.read("columns", |list| {
            let mut column_count = 0;
            let mut parts = None;
            list.copy()
                .each_entry(usize_from_u32(Axis::Column.length()), |column| {
                    if parts.is_none() {
                        parts = parts_of(&Fields::open(&mut column.copy(), &["values", "styles"]));
                    }
                    column.skip();
                    column_count += 1;
                });

            let size = BlockSize::new(row_count, column_count)?;
            area_of_block(first, size)?;
            let mut block = self.new_block(size, parts?, list)?;
            let mut column = 0;
            list.each_entry(usize::MAX, |entry| {
                let own = Fields::open(entry, &["values", "styles"]);
                self.column(&mut block, size, column, &own, false);
                if parts_of(&own) != parts {
                    entry.explain(|| "has other parts than the first column".to_owned());
                }
                column += 1;
            });
            Some(block.finish())
        })?;

        Some(Change::Cells {
            sheet: fields.field("sheetId"),
            first,
            block: Box::new(block),
        })
    }

    fn scattered(&mut self, input: &mut Input<'_, '_>, only_formulas: bool) -> Option<Change> {
        let fields = Fields::open(input, &["type", "sheetId", "places", "values", "styles"]);
        let sheet: SheetId = fields.field("sheetId");
        let places: Vec<CellPos> = fields.read("places", |list| list.list(usize::MAX));

        let parts = parts_of(&fields)?;
        if only_formulas && parts != BlockParts::Content {
            return None;
        }
        let size = BlockSize::new(u32::try_from(places.len()).ok()?, 1)?;
        let mut block = self.new_block(size, parts, input)?;
        self.column(&mut block, size, 0, &fields, only_formulas);

        let block: CellBlock = block.finish();
        let cells = ScatteredCells::new(places, block)?;
        Some(if only_formulas {
            Change::FollowedFormulas { sheet, cells }
        } else {
            Change::ScatteredCells { sheet, cells }
        })
    }

    /// Room is made only for as many cells as an edit may write.
    fn new_block(
        &mut self,
        size: BlockSize,
        parts: BlockParts,
        input: &Input<'_, '_>,
    ) -> Option<CellBlockBuilder> {
        let count = u64::from(size.cell_count()?);
        let Some(left) = self.cells_left.checked_sub(count) else {
            input.explain(|| format!("writes more cells than the {CELLS_MAX} of one edit"));
            return None;
        };

        self.cells_left = left;
        CellBlockBuilder::new(size, parts).ok()
    }

    fn column(
        &self,
        block: &mut CellBlockBuilder,
        size: BlockSize,
        column: u32,
        fields: &Fields<'_, '_>,
        only_formulas: bool,
    ) {
        let mut reader = ColumnReader {
            block,
            row_count: size.rows.get(),
            style_count: self.style_count,
            only_formulas,
        };
        if fields.has("values") {
            reader.read_values(column, fields);
        }
        if fields.has("styles") {
            reader.read_styles(column, fields);
        }
    }

    fn styles(&self, input: &mut Input<'_, '_>) -> Option<Change> {
        let fields = Fields::open(input, &["type", "sheetId", "area", "styles"]);
        let area: Area = fields.field("area");
        let mut runs = Vec::new();
        fields.read("styles", |list| {
            list.each_entry(usize::MAX, |entry| {
                let mut parts = entry.copy();
                runs.extend(self.style_run(&mut parts));
                entry.skip();
            });
        });

        Some(Change::Styles {
            sheet: fields.field("sheetId"),
            styles: StyleRuns::from_runs(area, runs)?,
        })
    }

    fn style_run(&self, input: &mut Input<'_, '_>) -> Option<StyleRun> {
        let mut cell_count = None;
        let mut style = None;
        input.each_entry(2, |part| {
            if cell_count.is_none() {
                cell_count = Some(part.whole_number());
            } else {
                style = Some((!part.is_null()).then(|| read_place(part, self.style_count)));
            }
        });

        let run = cell_count.flatten().zip(style);
        if run.is_none() {
            input.explain(|| "needs a count of cells and their style".to_owned());
        }
        let (count, place) = run?;
        Some(StyleRun {
            cell_count: count,
            style: place,
        })
    }
}

fn parts_of(fields: &Fields<'_, '_>) -> Option<BlockParts> {
    match (fields.has("values"), fields.has("styles")) {
        (true, true) => Some(BlockParts::ContentAndStyles),
        (true, false) => Some(BlockParts::Content),
        (false, true) => Some(BlockParts::Styles),
        (false, false) => None,
    }
}

fn read_shift(input: &mut Input<'_, '_>) -> Option<Change> {
    let fields = Fields::open(
        input,
        &["type", "sheetId", "insert", "remove", "move", "across"],
    );
    let inserted: Option<WrittenLines> = fields.field("insert");
    let removed: Option<WrittenLines> = fields.field("remove");
    let moved: Option<(WrittenLines, WrittenLines)> = fields.has("move").then(|| {
        fields.read("move", |entry| {
            let ends = Fields::open(entry, &["from", "to"]);
            (ends.field("from"), ends.field("to"))
        })
    });
    let shift = match (inserted, removed, moved) {
        (Some(WrittenLines(lines)), None, None) => LineShift::Insert(lines),
        (None, Some(WrittenLines(lines)), None) => LineShift::Remove(lines),
        (None, None, Some((WrittenLines(from), WrittenLines(to)))) => {
            let landed = LineMove::new(from, to.first())?;
            LineShift::Move((landed.landing() == to).then_some(landed)?)
        }
        _ => return None,
    };

    let across: Option<WrittenLines> = fields.field("across");
    Some(Change::Shift {
        sheet: fields.field("sheetId"),
        shift: match across {
            None => Shift::Lines(shift),
            Some(WrittenLines(lines)) => Shift::Part(PartShift::new(shift, lines)?),
        },
    })
}

fn read_cut(input: &mut Input<'_, '_>) -> Option<Change> {
    let fields = Fields::open(
        input,
        &["type", "sheetId", "source", "targetSheetId", "first"],
    );
    let source: SheetId = fields.field("sheetId");
    let target: Option<SheetId> = fields.field("targetSheetId");
    let cut = Cut::new(fields.field("source"), fields.field("first"))?;

    let target = target.as_ref().unwrap_or(&source);
    Some(Change::cut_between(&source, target, cut))
}

fn read_sort(input: &mut Input<'_, '_>) -> Option<Change> {
    let fields = Fields::open(input, &["type", "sheetId", "rows", "columns", "order"]);
    let WrittenLines(rows) = fields.field("rows");
    let columns: Vec<WrittenLines> = fields.read("columns", |list| {
        list.list(usize_from_u32(Axis::Column.length()))
    });
    let order = fields.read("order", |list| {
        list.list(usize_from_u32(Axis::Row.length()))
    });

    let columns: Vec<Lines> = columns.into_iter().map(|WrittenLines(own)| own).collect();
    let order = RowOrder::from_permutation(order)?;
    RowSort::from_parts(fields.field("sheetId"), rows, columns, order).map(Change::Permute)
}

fn read_cleared(input: &mut Input<'_, '_>) -> Change {
    let fields = Fields::open(input, &["type", "sheetId", "area"]);
    Change::ClearCells(SheetArea {
        sheet_id: fields.field("sheetId"),
        area: fields.field("area"),
    })
}
