//! What is left of a change when rows or columns were inserted, removed or moved
//! before it, by someone who didn't know of it.
//!
//! A change aims at rows and columns, not at what is in them. So only whole lines take
//! it to another place: a sort, a cut or a write that came before leaves it as it is.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Cut, LineMove, LineShift, Lines, Shift};

use super::{Change, ScatteredCells};
use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::document::moved_formulas::pieces_after_move;
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::ObjectChanges;
use crate::object::shared::SharedObject;
use crate::objects::references_of;
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;
use crate::style_runs::StyleRuns;

/// The lines of a sheet that were edited first.
#[derive(Clone, Copy)]
pub struct EarlierLines<'a> {
    pub sheet_id: &'a SheetId,
    pub edit: LineShift,
    pub formulas: &'a dyn FormulaReferences,
}

impl std::fmt::Debug for EarlierLines<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EarlierLines")
            .field("sheet_id", self.sheet_id)
            .field("edit", &self.edit)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub enum AfterEarlier {
    Left {
        /// In their order; mostly one.
        changes: Vec<Change>,
        /// Some of the cells or objects are left out, because their lines are gone.
        is_shortened: bool,
    },
    /// Nothing is left, a cut lost a line, or a sort lost a row that it moves.
    NoLongerFits,
}

/// Lines that stay together: how far the first one is from the start, and where they
/// are afterwards.
#[derive(Clone, Copy)]
struct Run {
    offset: u32,
    after: Lines,
}

impl Change {
    /// # Errors
    ///
    /// When there is no room for the cells that are left.
    pub fn after(&self, earlier: EarlierLines<'_>) -> Result<AfterEarlier, BlockError> {
        match self {
            Self::Cells {
                sheet,
                first,
                block,
            } => earlier.cells(sheet, *first, block),
            Self::ScatteredCells { sheet, cells } => earlier.scattered_cells(sheet, cells),
            Self::ClearCells(area) => Ok(earlier.cleared_cells(area)),
            Self::Styles { sheet, styles } => earlier.styles(sheet, styles),
            Self::Shift {
                sheet,
                shift: Shift::Lines(shift),
            } => Ok(earlier.lines(sheet, *shift)),
            Self::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => Ok(earlier.cut(sheet, sheet, *cut)),
            Self::CutToSheet {
                source,
                target,
                cut,
            } => Ok(earlier.cut(source, target, *cut)),
            Self::Permute { area, order } => Ok(earlier.sort(area, order)),
            Self::Document(changes) => Ok(earlier.document(changes)),
            // The engine doesn't make one yet.
            Self::Shift {
                shift: Shift::Part(_),
                ..
            } => Ok(AfterEarlier::NoLongerFits),
        }
    }
}

impl AfterEarlier {
    fn of(changes: Vec<Change>, is_shortened: bool) -> Self {
        if changes.is_empty() {
            Self::NoLongerFits
        } else {
            Self::Left {
                changes,
                is_shortened,
            }
        }
    }

    fn whole(change: Option<Change>) -> Self {
        Self::of(change.into_iter().collect(), false)
    }
}

impl EarlierLines<'_> {
    fn is_on(&self, sheet: &SheetId) -> bool {
        self.sheet_id == sheet
    }

    /// The parts of the area that are left, each before and after the edit.
    fn parts(&self, sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        if self.is_on(sheet) {
            self.edit.split(area)
        } else {
            vec![(area, area)]
        }
    }

    /// The formula of a cell on `sheet`, with its references where their cells are now.
    fn formula(&self, sheet: &SheetId, text: &str) -> String {
        let moved = MovedCells::on_sheet(self.sheet_id, Shift::Lines(self.edit));

        self.formulas.with_references(text, &mut |reference| {
            let Some(area) = reference.area() else {
                return Some(reference);
            };
            let named_sheet = reference.sheet_id.clone();
            let followed = moved.follow_reference(&SheetArea {
                sheet_id: named_sheet.clone().unwrap_or_else(|| sheet.clone()),
                area,
            })?;
            Some(reference.moved_to(named_sheet, followed.area))
        })
    }

    fn cells(
        &self,
        sheet: &SheetId,
        first: CellPos,
        block: &CellBlock,
    ) -> Result<AfterEarlier, BlockError> {
        let size = block.size();
        let whole = area_of(first, size).ok_or(BlockError::TooLarge)?;
        let parts = self.parts(sheet, whole);

        let mut changes = Vec::with_capacity(parts.len());
        for &(before, after) in &parts {
            let places: Vec<_> = offsets_in(whole, before).collect();
            let part = block.selected(size_of(before)?, &places, &mut |text| {
                self.formula(sheet, text)
            })?;
            changes.push(Change::Cells {
                sheet: sheet.clone(),
                first: after.first(),
                block: Box::new(part),
            });
        }

        Ok(AfterEarlier::of(changes, is_shortened(whole, &parts)))
    }

    fn scattered_cells(
        &self,
        sheet: &SheetId,
        cells: &ScatteredCells,
    ) -> Result<AfterEarlier, BlockError> {
        let count = cells.places().len();
        let mut rows = Vec::with_capacity(count);
        let mut places = Vec::with_capacity(count);
        for (row, &place) in (0..).zip(cells.places()) {
            if let [(_, after)] = self.parts(sheet, Area::new(place, place)).as_slice() {
                rows.push(CellOffset { row, column: 0 });
                places.push(after.first());
            }
        }
        if places.is_empty() {
            return Ok(AfterEarlier::NoLongerFits);
        }

        let is_shortened = places.len() < count;
        let row_count = u32::try_from(places.len())
            .ok()
            .ok_or(BlockError::TooLarge)?;
        let size = BlockSize::new(row_count, 1).ok_or(BlockError::TooLarge)?;
        let block = cells
            .block()
            .selected(size, &rows, &mut |text| self.formula(sheet, text))?;
        let change = ScatteredCells::new(places, block).map(|left| Change::ScatteredCells {
            sheet: sheet.clone(),
            cells: left,
        });

        Ok(AfterEarlier::of(change.into_iter().collect(), is_shortened))
    }

    fn cleared_cells(&self, area: &SheetArea) -> AfterEarlier {
        let parts = self.parts(&area.sheet_id, area.area);
        let is_shortened = is_shortened(area.area, &parts);
        let changes = parts.into_iter().map(|(_, after)| {
            Change::ClearCells(SheetArea {
                sheet_id: area.sheet_id.clone(),
                area: after,
            })
        });

        AfterEarlier::of(changes.collect(), is_shortened)
    }

    fn styles(&self, sheet: &SheetId, styles: &StyleRuns) -> Result<AfterEarlier, BlockError> {
        let whole = styles.area();
        let parts = self.parts(sheet, whole);

        let mut changes = Vec::with_capacity(parts.len());
        for &(before, after) in &parts {
            let of_each_cell = cells_of(whole).zip(styles.styles());
            let inside = of_each_cell.filter(|(cell, _)| before.contains(*cell));
            let part = StyleRuns::new(after, inside.map(|(_, style)| style));
            changes.push(Change::Styles {
                sheet: sheet.clone(),
                styles: part.ok_or(BlockError::TooLarge)?,
            });
        }

        Ok(AfterEarlier::of(changes, is_shortened(whole, &parts)))
    }

    fn lines(&self, sheet: &SheetId, shift: LineShift) -> AfterEarlier {
        let on_sheet = |edit| Change::Shift {
            sheet: sheet.clone(),
            shift: Shift::Lines(edit),
        };
        if !self.is_on(sheet) || self.edit.axis() != shift.axis() {
            return AfterEarlier::whole(Some(on_sheet(shift)));
        }

        match shift {
            LineShift::Insert(lines) => {
                let place = self.start_after(lines.first());
                let inserted =
                    place.and_then(|first| Lines::new(lines.axis(), first, lines.count()));
                AfterEarlier::whole(inserted.map(|left| on_sheet(LineShift::Insert(left))))
            }
            LineShift::Remove(lines) => {
                let left = joined(self.runs(lines));
                let count: u32 = left.iter().map(|part| part.count()).sum();
                // From the last one, so that none of them moves another one.
                let removes = left
                    .into_iter()
                    .rev()
                    .map(|part| on_sheet(LineShift::Remove(part)));
                AfterEarlier::of(removes.collect(), count < lines.count())
            }
            LineShift::Move(moved) => {
                let from = moved.from();
                let left = joined(self.runs(from));
                // Lines that aren't together any more have no one place to go to.
                let [together] = left.as_slice() else {
                    return AfterEarlier::NoLongerFits;
                };
                let after = self.start_after(start_before_move(moved));
                let edit = after.and_then(|start| move_before(*together, start));
                let is_shortened = together.count() < from.count();
                AfterEarlier::of(
                    edit.map(|left| on_sheet(LineShift::Move(left)))
                        .into_iter()
                        .collect(),
                    is_shortened,
                )
            }
        }
    }

    /// Where new lines go that were put before `line`. The next line that is left takes
    /// the place of a removed one.
    const fn start_after(&self, line: u32) -> Option<u32> {
        match self.edit {
            LineShift::Remove(removed) if removed.contains(line) => Some(removed.first()),
            LineShift::Insert(_) | LineShift::Remove(_) | LineShift::Move(_) => {
                self.edit.carry_line(line)
            }
        }
    }

    fn runs(&self, lines: Lines) -> Vec<Run> {
        let any = Area::new(CellPos::A1, CellPos::A1);
        let parts = self.edit.split(any.with_lines(lines)).into_iter();
        parts
            .map(|(before, after)| Run {
                offset: before.lines(lines.axis()).first() - lines.first(),
                after: after.lines(lines.axis()),
            })
            .collect()
    }

    fn cut(&self, source: &SheetId, target: &SheetId, cut: Cut) -> AfterEarlier {
        let axis = self.edit.axis();
        let [from, to] = [(source, cut.source()), (target, cut.target())].map(|(sheet, area)| {
            let lines = area.lines(axis);
            if self.is_on(sheet) {
                self.runs(lines)
            } else {
                vec![Run {
                    offset: 0,
                    after: lines,
                }]
            }
        });
        let count = cut.source().lines(axis).count();
        let Some(pairs) = side_by_side(&from, &to, count) else {
            return AfterEarlier::NoLongerFits;
        };

        // One part would take what another one has just pasted.
        let overlaps = source == target && cut.source().intersects(cut.target());
        if pairs.len() > 1 && overlaps {
            return AfterEarlier::NoLongerFits;
        }

        let cuts = pairs.into_iter().map(|[source_lines, target_lines]| {
            let first = cut.target().with_lines(target_lines).first();
            let part = Cut::new(cut.source().with_lines(source_lines), first)?;
            Some(Change::cut_between(source, target, part))
        });
        cuts.collect::<Option<Vec<_>>>()
            .map_or(AfterEarlier::NoLongerFits, |changes| {
                AfterEarlier::of(changes, false)
            })
    }

    /// Whole rows are sorted: a column that someone put between the sorted ones belongs to
    /// the same rows. One that was moved out still goes with its rows, but not what lies
    /// between, and a removed one isn't missed.
    fn sort(&self, area: &SheetArea, order: &RowOrder) -> AfterEarlier {
        let sorted = |after: Area, rows: RowOrder| Change::Permute {
            area: SheetArea {
                sheet_id: area.sheet_id.clone(),
                area: after,
            },
            order: rows,
        };
        if !self.is_on(&area.sheet_id) {
            return AfterEarlier::whole(Some(sorted(area.area, order.clone())));
        }

        if self.edit.axis() == Axis::Column {
            let changes = self
                .columns_with_landed(area.area)
                .into_iter()
                .map(|columns| sorted(area.area.with_lines(columns), order.clone()))
                .collect();
            return AfterEarlier::of(changes, false);
        }

        let rows = area.area.lines(Axis::Row);
        let places: Vec<_> = (rows.first()..=rows.last())
            .map(|row| self.edit.carry_line(row))
            .collect();
        let change = order_of_places(&places, order)
            .map(|(lines, rows_after)| sorted(area.area.with_lines(lines), rows_after));
        AfterEarlier::whole(change)
    }

    /// The columns of the area after the edit, with those that landed between them.
    fn columns_with_landed(&self, area: Area) -> Vec<Lines> {
        let own = Shift::Lines(self.edit).pieces(area).into_iter();
        let mut parts: Vec<Lines> = Vec::new();

        for columns in own.map(|piece| piece.lines(Axis::Column)) {
            let joined = parts.last().and_then(|before| {
                let gap = Lines::between(Axis::Column, before.last() + 1, columns.first() - 1)?;
                let has_landed =
                    matches!(self.edit, LineShift::Move(moved) if moved.landing().covers(gap));
                has_landed
                    .then(|| Lines::between(Axis::Column, before.first(), columns.last()))
                    .flatten()
            });
            if let (Some(whole), Some(last)) = (joined, parts.last_mut()) {
                *last = whole;
            } else {
                parts.push(columns);
            }
        }

        parts
    }

    /// Tabs have no place among lines.
    fn document(&self, changes: &DocumentChanges) -> AfterEarlier {
        // Heights and hidden rows would go to other lines. The engine doesn't take
        // settings in an edit yet.
        if changes.settings.iter().any(|(sheet, _)| self.is_on(sheet)) {
            return AfterEarlier::NoLongerFits;
        }

        let (objects, is_shortened) = self.objects(&changes.objects);
        let after = DocumentChanges {
            tabs: changes.tabs.clone(),
            settings: changes.settings.clone(),
            objects,
        };
        let is_empty =
            after.tabs.is_empty() && after.settings.is_empty() && after.objects.is_empty();

        AfterEarlier::of(
            (!is_empty)
                .then_some(Change::Document(after))
                .into_iter()
                .collect(),
            is_shortened,
        )
    }

    /// Whether some are left out: their cells are gone, or the lines tear them apart. Of
    /// a rule that its formulas split, the first part stays.
    fn objects(&self, changes: &ObjectChanges) -> (ObjectChanges, bool) {
        let moved =
            MovedCells::on_sheet(self.sheet_id, Shift::Lines(self.edit)).made_by(MadeBy::Peer);
        let mut left = ObjectChanges::default();
        let mut is_shortened = false;

        for (key, change) in changes.iter() {
            let Some(object) = change else {
                left.push(key.clone(), None);
                continue;
            };

            let references = references_of(object, self.formulas);
            let after = pieces_after_move(object, &key.scope, &moved, references, self.formulas);
            let pieces = match after {
                Ok(None) => vec![object.clone()],
                Ok(Some(pieces)) => pieces.on_own_sheet,
                Err(_) => Vec::new(),
            };
            is_shortened |= pieces.len() != 1;
            if let Some(piece) = pieces.into_iter().next() {
                left.push(key.clone(), Some(SharedObject::from(piece)));
            }
        }

        (left, is_shortened)
    }
}

fn is_shortened(whole: Area, parts: &[(Area, Area)]) -> bool {
    let cell_count = |area: Area| {
        let count = |axis| u64::from(area.lines(axis).count());
        count(Axis::Row) * count(Axis::Column)
    };
    let left: u64 = parts.iter().map(|&(before, _)| cell_count(before)).sum();
    left < cell_count(whole)
}

fn area_of(first: CellPos, size: BlockSize) -> Option<Area> {
    let rows = Lines::new(Axis::Row, first.row.index(), size.rows.get())?;
    let columns = Lines::new(Axis::Column, first.col.index(), size.columns.get())?;
    Some(Area::new(first, first).with_lines(rows).with_lines(columns))
}

fn size_of(area: Area) -> Result<BlockSize, BlockError> {
    let count = |axis| area.lines(axis).count();
    BlockSize::new(count(Axis::Row), count(Axis::Column)).ok_or(BlockError::TooLarge)
}

/// Down one column after the other.
fn cells_of(area: Area) -> impl Iterator<Item = CellPos> {
    let (rows, columns) = (area.lines(Axis::Row), area.lines(Axis::Column));
    let places = (columns.first()..=columns.last())
        .flat_map(move |column| (rows.first()..=rows.last()).map(move |row| (row, column)));
    places.filter_map(|(row, column)| {
        Some(CellPos {
            row: sheetwrite_base::Row::new(row)?,
            col: sheetwrite_base::Col::new(column)?,
        })
    })
}

fn offsets_in(whole: Area, part: Area) -> impl Iterator<Item = CellOffset> {
    let start = whole.first();
    cells_of(part).map(move |cell| CellOffset {
        row: cell.row.index() - start.row.index(),
        column: cell.col.index() - start.col.index(),
    })
}

/// From the first to the last, with neighbours as one.
fn joined(runs: Vec<Run>) -> Vec<Lines> {
    let mut parts: Vec<Lines> = runs.into_iter().map(|run| run.after).collect();
    parts.sort_unstable_by_key(|part| part.first());

    let mut all: Vec<Lines> = Vec::with_capacity(parts.len());
    for part in parts {
        let last = all.last_mut();
        let grown = last.as_ref().and_then(|before| {
            let is_next = before.last() + 1 == part.first();
            is_next.then(|| Lines::between(part.axis(), before.first(), part.last()))?
        });
        match (last, grown) {
            (Some(before), Some(both)) => *before = both,
            _ => all.push(part),
        }
    }
    all
}

/// The line, as numbered before the move, that the moved lines are put before.
const fn start_before_move(moved: LineMove) -> u32 {
    let (from, to) = (moved.from(), moved.landing().first());
    if to <= from.first() {
        to
    } else {
        to + from.count()
    }
}

/// A move of `lines` that puts them before the line `start`.
fn move_before(lines: Lines, start: u32) -> Option<LineMove> {
    let to = if start <= lines.first() {
        start
    } else {
        lines.first().max(start.saturating_sub(lines.count()))
    };
    LineMove::new(lines, to)
}

/// The lines of source and target that stay together on both sides. `None` when one of
/// the `count` lines is gone on one side.
fn side_by_side(from: &[Run], to: &[Run], count: u32) -> Option<Vec<[Lines; 2]>> {
    let run_at = |runs: &[Run], offset: u32| {
        let found = runs
            .iter()
            .find(|run| run.offset <= offset && offset - run.offset < run.after.count())?;
        let skipped = offset - found.offset;
        Some((
            found.after.first() + skipped,
            found.after.count() - skipped,
            found.after.axis(),
        ))
    };

    let mut pairs = Vec::new();
    let mut offset = 0;
    while offset < count {
        let (source, source_count, axis) = run_at(from, offset)?;
        let (target, target_count, _) = run_at(to, offset)?;
        let together = source_count.min(target_count);
        pairs.push([
            Lines::new(axis, source, together)?,
            Lines::new(axis, target, together)?,
        ]);
        offset += together;
    }

    Some(pairs)
}

/// The sorted rows at their places after the edit. Rows that landed between them stay
/// where they are. `None` when a row is gone that the sort moves; one that it leaves in
/// its place isn't missed.
fn order_of_places(places: &[Option<u32>], order: &RowOrder) -> Option<(Lines, RowOrder)> {
    let first = places.iter().flatten().copied().min()?;
    let last = places.iter().flatten().copied().max()?;
    let lines = Lines::between(Axis::Row, first, last)?;

    let mut after: Vec<u32> = (0..lines.count()).collect();
    let sources = order.as_slice().iter().map(|&row| usize_from_u32(row));
    for (row, (place, from)) in places.iter().zip(sources).enumerate() {
        if from != row {
            let source = (*places.get(from)?)?;
            *after.get_mut(usize_from_u32((*place)? - first))? = source - first;
        }
    }

    Some((lines, RowOrder::from_permutation(after)?))
}
