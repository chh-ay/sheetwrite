//! What is left of a change when rows or columns were inserted, removed or moved
//! before it, by someone who didn't know of it.
//!
//! A change aims at rows and columns, not at what is in them. So only whole lines take
//! it to another place: a sort, a cut or a write that came before leaves it as it is.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Cut, LineMove, LineShift, Lines, PartShift, Shift};

use super::left_cells::LeftCells;
use super::row_sort::RowSort;
use super::Change;
use crate::cell_block::builder::BlockError;
use crate::document::moved_formulas::pieces_after_move;
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::ObjectChanges;
use crate::object::patch::ObjectPatch;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::objects::references_of;
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;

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
        /// Some of the cells, objects or settings are left out, because their lines
        /// are gone.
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
            Self::Cells { .. }
            | Self::ScatteredCells { .. }
            | Self::FollowedFormulas { .. }
            | Self::ClearCells(_)
            | Self::Styles { .. } => earlier.left_of(self),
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
            Self::Permute(sort) => Ok(earlier.sort(sort)),
            Self::Shift {
                sheet,
                shift: Shift::Part(part),
            } => Ok(earlier.push(sheet, *part)),
            Self::Document(changes) => Ok(earlier.document(changes, Self::Document)),
            Self::FollowedObjects(changes) => Ok(earlier.document(changes, Self::FollowedObjects)),
        }
    }
}

impl AfterEarlier {
    pub(super) fn of(changes: Vec<Change>, is_shortened: bool) -> Self {
        if changes.is_empty() {
            Self::NoLongerFits
        } else {
            Self::Left {
                changes,
                is_shortened,
            }
        }
    }

    pub(super) fn whole(change: Option<Change>) -> Self {
        Self::of(change.into_iter().collect(), false)
    }
}

impl LeftCells for EarlierLines<'_> {
    fn parts(&self, sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        if self.is_on(sheet) {
            self.edit.split(area).collect()
        } else {
            vec![(area, area)]
        }
    }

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
}

impl EarlierLines<'_> {
    fn is_on(&self, sheet: &SheetId) -> bool {
        self.sheet_id == sheet
    }

    fn lines(&self, sheet: &SheetId, shift: LineShift) -> AfterEarlier {
        let on_sheet = |edit| on_sheet(sheet, Shift::Lines(edit));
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

    /// Lines that come or go among the pushed cells would tear them from the cells beside
    /// them, so nothing says any more where what comes back belongs.
    fn push(&self, sheet: &SheetId, part: PartShift) -> AfterEarlier {
        if !self.is_on(sheet) {
            return AfterEarlier::whole(Some(on_sheet(sheet, Shift::Part(part))));
        }

        let (shift, across) = (part.shift(), part.across());
        let left = if self.edit.axis() == across.axis() {
            match joined(self.runs(across)).as_slice() {
                [together] if together.count() == across.count() => {
                    PartShift::new(shift, *together)
                }
                _ => None,
            }
        } else {
            let pushed_from = match shift {
                LineShift::Insert(lines) | LineShift::Remove(lines) => lines.first(),
                LineShift::Move(moved) => moved.from().first().min(moved.landing().first()),
            };
            let is_before = match self.edit {
                LineShift::Insert(lines) => lines.first() <= pushed_from,
                LineShift::Remove(lines) => lines.last() < pushed_from,
                LineShift::Move(moved) => {
                    moved.from().last() < pushed_from && moved.landing().last() < pushed_from
                }
            };
            let after = is_before.then(|| self.lines(sheet, shift));
            match after {
                Some(AfterEarlier::Left { changes, .. }) => match changes.as_slice() {
                    [Change::Shift {
                        shift: Shift::Lines(left),
                        ..
                    }] => PartShift::new(*left, across),
                    _ => None,
                },
                Some(AfterEarlier::NoLongerFits) | None => None,
            }
        };

        AfterEarlier::whole(left.map(|part| on_sheet(sheet, Shift::Part(part))))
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
        let parts = self.edit.split(any.with_lines(lines));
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
    fn sort(&self, sort: &RowSort) -> AfterEarlier {
        if !self.is_on(sort.sheet_id()) {
            return AfterEarlier::whole(Some(Change::Permute(sort.clone())));
        }

        let after = if self.edit.axis() == Axis::Column {
            let any = Area::new(CellPos::A1, CellPos::A1);
            let columns = sort.columns().iter();
            let places = columns
                .flat_map(|&part| Shift::Lines(self.edit).pieces(any.with_lines(part)))
                .map(|place| place.lines(Axis::Column));
            let landed = match self.edit {
                LineShift::Move(moved) if moved.from() != moved.landing() => Some(moved.landing()),
                LineShift::Insert(_) | LineShift::Remove(_) | LineShift::Move(_) => None,
            };
            sort.with_columns(places.collect(), landed)
        } else {
            let rows = sort.rows();
            let places: Vec<_> = (rows.first()..=rows.last())
                .map(|row| self.edit.carry_line(row))
                .collect();
            order_of_places(&places, sort.order())
                .map(|(rows_after, order)| sort.with_rows(rows_after, order))
        };
        AfterEarlier::whole(after.map(Change::Permute))
    }

    /// Tabs have no place among lines.
    /// `kind` says which kind of change it stays.
    fn document(
        &self,
        changes: &DocumentChanges,
        kind: fn(DocumentChanges) -> Change,
    ) -> AfterEarlier {
        let (objects, mut is_shortened) = self.objects(&changes.objects);
        let mut settings = Vec::with_capacity(changes.settings.len());
        for (sheet, change) in &changes.settings {
            let (left, has_lost) = if self.is_on(sheet) {
                change.after_lines(self.edit)
            } else {
                (Some(change.clone()), false)
            };
            is_shortened |= has_lost;
            settings.extend(left.map(|after| (sheet.clone(), after)));
        }

        let (patches, has_lost_patches) = self.patches(&changes.patches);
        is_shortened |= has_lost_patches;
        let after = DocumentChanges {
            workbook: changes.workbook.clone(),
            tabs: changes.tabs.clone(),
            settings,
            objects,
            patches,
        };
        let is_empty = after == DocumentChanges::default();

        AfterEarlier::of(
            (!is_empty).then(|| kind(after)).into_iter().collect(),
            is_shortened,
        )
    }

    /// Whether some are left out: their cells are gone, or the lines tear them apart. Of
    /// a rule that its formulas split, the first part stays.
    fn objects(&self, changes: &ObjectChanges) -> (ObjectChanges, bool) {
        let mut left = ObjectChanges::default();
        let mut is_shortened = false;

        for (key, change) in changes.iter() {
            let Some(object) = change else {
                left.push(key.clone(), None);
                continue;
            };

            let pieces = self.pieces(&key.scope, object);
            is_shortened |= pieces.len() != 1;
            if let Some(piece) = pieces.into_iter().next() {
                left.push(key.clone(), Some(SharedObject::from(piece)));
            }
        }

        (left, is_shortened)
    }

    /// As [`Self::objects`]. The new values follow with the object that each patch keeps.
    fn patches(&self, patches: &[ObjectPatch]) -> (Vec<ObjectPatch>, bool) {
        let mut left = Vec::with_capacity(patches.len());
        let mut is_shortened = false;

        for patch in patches {
            let pieces = self.pieces(patch.scope(), patch.whole());
            let is_one = pieces.len() == 1;
            match pieces.into_iter().next() {
                Some(whole) => left.push(patch.moved_to(whole)),
                // Somebody can have moved the object away before its old cells went.
                None if !patch.has_its_place() => left.push(patch.clone()),
                None => {}
            }
            is_shortened |= !is_one && patch.has_its_place();
        }

        (left, is_shortened)
    }

    fn pieces(&self, scope: &ObjectScope, object: &DocumentObject) -> Vec<DocumentObject> {
        let moved =
            MovedCells::on_sheet(self.sheet_id, Shift::Lines(self.edit)).made_by(MadeBy::Peer);
        let references = references_of(object, self.formulas);

        match pieces_after_move(object, scope, &moved, references, self.formulas) {
            Ok(None) => vec![object.clone()],
            Ok(Some(pieces)) => pieces.on_own_sheet,
            Err(_) => Vec::new(),
        }
    }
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

fn on_sheet(sheet: &SheetId, shift: Shift) -> Change {
    Change::Shift {
        sheet: sheet.clone(),
        shift,
    }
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
