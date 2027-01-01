use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis, CellPos, Cut, LineMove, LineShift, Lines, PartShift, Shift};

use super::lines::{MovedLines, WrittenLines, WrittenRun};
use super::{ConfirmedEdit, EditKind, EditReadError, FORMAT};
use crate::cell_block::builder::BlockParts;
use crate::cell_block::{BlockSize, CellBlock};
use crate::change::row_sort::RowSort;
use crate::change::{BlockCells, CellChange, Change, MoveChange, ScatteredCells};
use crate::document::DocumentChanges;
use crate::edits::plan::CELLS_MAX;
use crate::edits::received_block::{fault_in, unreadable, NamedBlocks};
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::record::{from_json_with_reader, Fields, Input, OnDemandCode, RecordError};
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;
use crate::style::{Style, CELL_FORMATS_MAX};
use crate::style_runs::StyleRuns;

struct Reader<'b> {
    style_count: u32,
    blocks: NamedBlocks<&'b [u8]>,
    /// How many more cells the edit may write in blocks.
    cells_left: u32,
}

impl ConfirmedEdit {
    /// # Errors
    ///
    /// Why the bytes are no edit that this version understands. Nothing of it is skipped.
    pub fn from_bytes(bytes: &[u8], code: OnDemandCode) -> Result<Self, EditReadError> {
        let mut rest = bytes;
        let json = take_part(&mut rest).ok_or(EditReadError::Damaged)?;
        let mut blocks = Vec::new();
        while !rest.is_empty() {
            blocks.push(take_part(&mut rest).ok_or(EditReadError::Damaged)?);
        }

        let text =
            std::str::from_utf8(json).map_err(|_| EditReadError::Invalid(RecordError::NotJson))?;
        let read = from_json_with_reader(text, code, |input| {
            read_edit(input, NamedBlocks::new(blocks))
        });
        read.map_err(|error| match (newer_format(text), error) {
            (Some(format), _) => EditReadError::NewerFormat(format),
            (None, RecordError::NotLoaded) => EditReadError::CodeNotLoaded,
            (None, other) => EditReadError::Invalid(other),
        })
    }
}

/// What stands behind its length.
fn take_part<'b>(rest: &mut &'b [u8]) -> Option<&'b [u8]> {
    let (length, behind) = rest.split_first_chunk::<4>()?;
    let (part, left) = behind.split_at_checked(usize_from_u32(u32::from_le_bytes(*length)))?;
    *rest = left;
    Some(part)
}

/// A newer edit can have fields and changes that are unknown here. That it is newer says
/// more than the first of them.
fn newer_format(text: &str) -> Option<u32> {
    let format = from_json_with_reader(text, OnDemandCode::Loaded, |input| {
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

fn read_edit(input: &mut Input<'_, '_>, blocks: NamedBlocks<&[u8]>) -> ConfirmedEdit {
    let fields = Fields::open(input, &["format", "kind", "styles", "changes"]);
    let format: u32 = fields.field("format");
    if format != FORMAT {
        fields.refuse("format");
    }

    let styles: Vec<Style> = fields.read("styles", |list| list.list(CELL_FORMATS_MAX));
    let mut reader = Reader {
        style_count: u32_from_usize(styles.len()),
        blocks,
        cells_left: CELLS_MAX,
    };
    let mut changes = Vec::new();
    fields.read("changes", |list| {
        list.each_entry(usize::MAX, |entry| changes.push(reader.change(entry)));
        if let Some(place) = reader.blocks.first_unnamed() {
            list.explain(|| format!("don't name the block {place}"));
        }
    });

    ConfirmedEdit {
        kind: read_kind(&fields),
        styles,
        changes,
    }
}

fn read_kind(fields: &Fields<'_, '_>) -> EditKind {
    let word: Option<String> = fields.field("kind");
    let kinds = [EditKind::Edit, EditKind::Undo, EditKind::Redo];
    let named = kinds
        .into_iter()
        .find(|kind| kind.word() == word.as_deref());
    named.unwrap_or_else(|| {
        fields.refuse("kind");
        EditKind::Edit
    })
}

/// In place of a change that can't be read. The edit is refused then.
fn refused(input: &Input<'_, '_>) -> Change {
    input.refuse();
    Change::Document(DocumentChanges::default())
}

impl Reader<'_> {
    fn change(&mut self, input: &mut Input<'_, '_>) -> Change {
        let kind = input.text_of_member("type");
        let read = match kind.as_deref() {
            Some("shift") => read_shift(input).map(Change::from),
            Some("cut") => read_cut(input).map(Change::from),
            Some("sort") => read_sort(input).map(Change::from),
            Some("cells") => self.cells(input).map(Change::from),
            Some("scatteredCells") => self.scattered(input, false).map(Change::from),
            Some("followedFormulas") => self.scattered(input, true).map(Change::from),
            Some("clearCells") => Some(read_cleared(input).into()),
            Some("styles") => self.styles(input).map(Change::from),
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

    /// The JSON says how large the block is, so that a server sees all that an edit writes.
    fn cells(&mut self, input: &mut Input<'_, '_>) -> Option<CellChange> {
        let names = [
            "type",
            "sheetId",
            "first",
            "rowCount",
            "columnCount",
            "block",
        ];
        let fields = Fields::open(input, &names);
        let size = BlockSize::new(fields.field("rowCount"), fields.field("columnCount"));
        let block = fields.read("block", |place| {
            let block = self.block(place)?;
            if Some(block.size()) != size {
                place.explain(|| "has another size than rowCount and columnCount".to_owned());
            }
            Some(block)
        })?;

        Some(CellChange::Block {
            sheet: fields.field("sheetId"),
            cells: BlockCells::at(fields.field("first"), block)?,
        })
    }

    fn scattered(&mut self, input: &mut Input<'_, '_>, only_formulas: bool) -> Option<CellChange> {
        let fields = Fields::open(input, &["type", "sheetId", "places", "block"]);
        let sheet: SheetId = fields.field("sheetId");
        let places: Vec<CellPos> = fields.read("places", |list| list.list(usize::MAX));
        let block = fields.read("block", |place| {
            let block = self.block(place)?;
            if only_formulas && !holds_only_formulas(&block) {
                place.explain(|| "needs a formula in each cell and no styles".to_owned());
            }
            Some(block)
        })?;

        let cells = ScatteredCells::new(places, block)?;
        Some(if only_formulas {
            CellChange::FollowedFormulas { sheet, cells }
        } else {
            CellChange::ScatteredCells { sheet, cells }
        })
    }

    fn block(&mut self, input: &mut Input<'_, '_>) -> Option<CellBlock> {
        let place = input.whole_number()?;
        let read = self.blocks.take(place).and_then(|bytes| {
            let block = CellBlock::from_bytes(bytes, self.cells_left)
                .map_err(|error| unreadable(error).1)?;
            self.cells_left -= block.size().cell_count().unwrap_or(0);
            match self.fault_of(&block) {
                Some(fault) => Err(fault),
                None => Ok(block),
            }
        });

        match read {
            Ok(block) => Some(block),
            Err(reason) => {
                input.explain(|| reason);
                None
            }
        }
    }

    fn fault_of(&self, block: &CellBlock) -> Option<String> {
        let mut styles = block
            .styles()
            .into_iter()
            .flat_map(|own| own.columns().flatten());
        if let Some(place) = styles.find(|&&place| place > self.style_count) {
            return Some(format!(
                "has the style {place}, and styles has {}",
                self.style_count
            ));
        }
        fault_in(block)
    }

    fn styles(&self, input: &mut Input<'_, '_>) -> Option<CellChange> {
        let fields = Fields::open(input, &["type", "sheetId", "area", "styles"]);
        let area: Area = fields.field("area");
        let runs: Vec<WrittenRun> = fields.read("styles", |list| list.list(usize::MAX));
        if runs.iter().any(|run| run.style > Some(self.style_count)) {
            fields.refuse("styles");
        }

        let counts = runs.into_iter().map(|run| (run.cell_count, run.style));
        Some(CellChange::Styles {
            sheet: fields.field("sheetId"),
            styles: StyleRuns::from_counts(area, counts)?,
        })
    }
}

fn holds_only_formulas(block: &CellBlock) -> bool {
    let formula_count = block.content().map(|content| content.formula_count());
    block.parts() == BlockParts::Content
        && formula_count == block.size().cell_count().map(usize_from_u32)
}

fn read_shift(input: &mut Input<'_, '_>) -> Option<MoveChange> {
    let names = ["type", "sheetId", "insert", "remove", "move", "across"];
    let fields = Fields::open(input, &names);
    let inserted: Option<WrittenLines> = fields.field("insert");
    let removed: Option<WrittenLines> = fields.field("remove");
    let moved: Option<MovedLines> = fields.field("move");
    let shift = match (inserted, removed, moved) {
        (Some(WrittenLines(lines)), None, None) => LineShift::Insert(lines),
        (None, Some(WrittenLines(lines)), None) => LineShift::Remove(lines),
        (None, None, Some(MovedLines { from, to })) => {
            let landed = LineMove::new(from.0, to.0.first())?;
            LineShift::Move((landed.landing() == to.0).then_some(landed)?)
        }
        _ => return None,
    };

    let across: Option<WrittenLines> = fields.field("across");
    Some(MoveChange::Shift {
        sheet: fields.field("sheetId"),
        shift: match across {
            None => Shift::Lines(shift),
            Some(WrittenLines(lines)) => Shift::Part(PartShift::new(shift, lines)?),
        },
    })
}

fn read_cut(input: &mut Input<'_, '_>) -> Option<MoveChange> {
    let names = ["type", "sheetId", "source", "targetSheetId", "first"];
    let fields = Fields::open(input, &names);
    let source: SheetId = fields.field("sheetId");
    let other_sheet: Option<SheetId> = fields.field("targetSheetId");
    let cut = Cut::new(fields.field("source"), fields.field("first"))?;

    let target = other_sheet.as_ref().unwrap_or(&source);
    Some(MoveChange::cut_between(&source, target, cut))
}

fn read_sort(input: &mut Input<'_, '_>) -> Option<MoveChange> {
    let fields = Fields::open(input, &["type", "sheetId", "rows", "columns", "order"]);
    let WrittenLines(rows) = fields.field("rows");
    let parts: Vec<WrittenLines> = fields.read("columns", |list| {
        list.list(usize_from_u32(Axis::Column.length()))
    });
    let places = fields.read("order", |list| {
        list.list(usize_from_u32(Axis::Row.length()))
    });

    let columns: Vec<Lines> = parts.into_iter().map(|WrittenLines(own)| own).collect();
    let order = RowOrder::from_permutation(places)?;
    RowSort::from_parts(fields.field("sheetId"), rows, columns, order).map(MoveChange::Permute)
}

fn read_cleared(input: &mut Input<'_, '_>) -> CellChange {
    let fields = Fields::open(input, &["type", "sheetId", "area"]);
    CellChange::ClearCells(SheetArea {
        sheet_id: fields.field("sheetId"),
        area: fields.field("area"),
    })
}
