//! Rules and names follow moved cells together with the references in their
//! formulas. Excel moves the formula of each cell on its own, so one rule can
//! become several.

use super::MadeBy;
use sheetwrite_base::{Area, Axis, CellPos, LineShift, Lines, Shift};

use super::{EffectOnSheet, MoveRefusal, MovedCells};
use crate::areas::Areas;
use crate::formula::{EndFromCell, ReferenceFromCell};
use crate::ids::{ObjectScope, SheetId};
use crate::sheet_area::SheetArea;

/// An edit cuts a rule into a few pieces, but one more for each reference that
/// it touches, and writes every reference again in each. A rule with 1,000 of
/// them on 1,000 rows takes seconds.
const REFERENCES_WRITTEN_MAX: usize = 1 << 20;

/// What a piece costs when its formulas have few references.
const REFERENCES_PER_PIECE_MIN: usize = 64;

/// For each formula, its references; `None` for one that is gone.
type ReferencesOfFormulas = Vec<Vec<Option<ReferenceFromCell>>>;

type AfterEdit = Result<Option<Vec<SameFormulas>>, MoveRefusal>;

/// Cells whose formulas say the same after the edit.
pub(crate) struct SameFormulas {
    pub(crate) is_on_target_sheet: bool,
    pub(crate) references: ReferencesOfFormulas,
    /// Empty for a name.
    pub(crate) areas: Vec<Area>,
}

/// What the lock of a protected range reads after an edit, as seen from each of
/// its cells.
pub(crate) struct ReadByLock {
    pub(crate) on_own_sheet: Vec<ReferenceFromCell>,
    pub(crate) on_target_sheet: Vec<ReferenceFromCell>,
}

/// What a lock reads that doesn't go along when rows are sorted, so that a cell would be
/// locked by other values than before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftBehind {
    /// Columns that the sort leaves out.
    Columns(Lines),
    /// Read for all rows, and among the sorted ones.
    SortedCells(Area),
    /// The same row of another sheet.
    OtherSheet,
    /// From a fixed row to that of the cell.
    GrowingRange,
}

impl LeftBehind {
    /// `reference` is one of a lock on the sheet, written for `first_cell`.
    pub(crate) fn by_sort(
        sheet_id: &SheetId,
        sorted: Area,
        first_cell: CellPos,
        reference: &ReferenceFromCell,
    ) -> Option<Self> {
        let read = reference.seen_from(first_cell).area()?;
        let is_elsewhere = reference.sheet_id.as_ref().is_some_and(|id| id != sheet_id);

        match reference.rows.map(|end| end.distance().is_some()) {
            [true, true] if is_elsewhere => Some(Self::OtherSheet),
            [true, true] => {
                let columns = read.lines(Axis::Column);
                (!sorted.lines(Axis::Column).covers(columns)).then_some(Self::Columns(columns))
            }
            [false, false] => {
                (!is_elsewhere && read.intersects(sorted)).then_some(Self::SortedCells(read))
            }
            [true, false] | [false, true] => Some(Self::GrowingRange),
        }
    }
}

impl MovedCells<'_> {
    /// A lock reads the row or the column of each cell. The edit is refused if a
    /// cell would then read another one, because that could open it. An undo isn't
    /// refused: it puts back the range as it was afterwards.
    ///
    /// When single cells move and the range stays, its lock keeps reading the same places.
    /// It only follows a cell that it reads for all of them.
    pub(crate) fn read_by_lock_after_edit(
        &self,
        sheet_id: &SheetId,
        areas: &Areas,
        references: &[Vec<ReferenceFromCell>],
    ) -> Result<ReadByLock, MoveRefusal> {
        let follower = Follower {
            moved: self,
            own_sheet_id: Some(sheet_id),
            effect_on_cells: self
                .effect_on(sheet_id)
                .filter(|_| self.adjusts_range(sheet_id, areas)),
            references,
        };
        if follower.effect_on_cells.is_none() && !self.moves_lines() {
            let before = references.iter().flatten();
            return Ok(ReadByLock {
                on_own_sheet: before.map(|read| follower.read_in_place(read)).collect(),
                on_target_sheet: Vec::new(),
            });
        }

        let followed = if follower.is_touched() {
            follower.read_by_lock(areas)?
        } else {
            None
        };
        if let Some(read) = followed {
            return Ok(read);
        }

        match self.made_by {
            MadeBy::ThisPerson | MadeBy::Peer if follower.is_touched() => {
                Err(MoveRefusal::PartsCellsFromLock)
            }
            MadeBy::ThisPerson | MadeBy::Undo | MadeBy::TakingBack | MadeBy::Peer => {
                let unchanged: Vec<_> = references.iter().flatten().cloned().collect();
                Ok(ReadByLock {
                    on_own_sheet: unchanged.clone(),
                    on_target_sheet: unchanged,
                })
            }
        }
    }

    /// The cells of a rule, by what their formulas say after the edit. A name has
    /// no areas, and its formula is as A1 sees it. `None` when the edit touches
    /// neither the cells nor what they read.
    pub(crate) fn formulas_after_edit(
        &self,
        scope: &ObjectScope,
        areas: Option<&Areas>,
        references: &[Vec<ReferenceFromCell>],
    ) -> AfterEdit {
        let own_sheet_id = match (scope, areas) {
            (ObjectScope::Sheet(sheet_id), Some(_)) => Some(sheet_id),
            _ => None,
        };

        let follower = Follower {
            moved: self,
            own_sheet_id,
            effect_on_cells: own_sheet_id
                .zip(areas)
                .and_then(|(sheet_id, cells)| self.effect_on_rule(sheet_id, cells)),
            references,
        };

        if follower.is_touched() {
            follower.after_edit(areas).map(Some)
        } else {
            Ok(None)
        }
    }

    /// The first of these cells that is among those of `after` then, and its place there.
    pub(crate) fn first_cell_staying(
        &self,
        sheet_id: &SheetId,
        before: Area,
        after: Area,
        is_on_target_sheet: bool,
    ) -> Option<(CellPos, CellPos)> {
        let mut starts = self
            .effect_on(sheet_id)
            .map_or_else(Vec::new, |effect| effect.starts_of_change(Axis::Row));
        starts.sort_unstable();
        let first_cells = cut_at(before.lines(Axis::Row), &starts)
            .into_iter()
            .map(|rows| before.with_lines(rows).first());

        let mut staying = first_cells.filter_map(|cell| {
            let followed = self.follow_reference(&SheetArea {
                sheet_id: sheet_id.clone(),
                area: Area::new(cell, cell),
            })?;
            let place = followed.area.first();
            let is_there = (followed.sheet_id != *sheet_id) == is_on_target_sheet;

            (is_there && after.contains(place)).then_some((cell, place))
        });
        staying.next()
    }

    /// For the formulas of single cells of a sheet, see [`Follower::formula_from_new_place`].
    pub(crate) fn follower_on<'m>(&'m self, sheet_id: &'m SheetId) -> Follower<'m> {
        Follower {
            moved: self,
            own_sheet_id: Some(sheet_id),
            effect_on_cells: self.effect_on(sheet_id),
            references: &[],
        }
    }

    /// In Excel, a rule stays under what is pasted on it. If a rule comes along
    /// from another sheet, it takes its cells afterwards.
    fn effect_on_rule(&self, sheet_id: &SheetId, areas: &Areas) -> Option<EffectOnSheet<'_>> {
        self.effect_on(sheet_id).filter(|effect| match effect {
            EffectOnSheet::Shift(Shift::Cut(cut)) => areas
                .as_slice()
                .iter()
                .any(|area| area.intersects(cut.source())),
            EffectOnSheet::Shift(_) | EffectOnSheet::CutAway(_) => true,
            EffectOnSheet::PastedOver(_) | EffectOnSheet::Sorted(_) => false,
        })
    }
}

pub(crate) struct Follower<'m> {
    moved: &'m MovedCells<'m>,
    /// `None` for a name.
    own_sheet_id: Option<&'m SheetId>,
    effect_on_cells: Option<EffectOnSheet<'m>>,
    references: &'m [Vec<ReferenceFromCell>],
}

impl Follower<'_> {
    /// What a formula of the cell `from` reads from `to`, its place after the edit.
    pub(crate) fn formula_from_new_place(
        &self,
        from: CellPos,
        to: CellPos,
        is_on_target_sheet: bool,
        references: &[ReferenceFromCell],
    ) -> Vec<Option<ReferenceFromCell>> {
        references
            .iter()
            .map(|read| self.reference_from_new_place(read, from, to, is_on_target_sheet))
            .collect()
    }

    fn is_touched(&self) -> bool {
        let mut references = self.references.iter().flatten();

        self.effect_on_cells.is_some()
            || references.any(|reference| self.effect_on(reference).is_some())
    }

    fn sheet_of<'r>(&'r self, reference: &'r ReferenceFromCell) -> Option<&'r SheetId> {
        reference.sheet_id.as_ref().or(self.own_sheet_id)
    }

    /// The effect on the cells that the reference names. A sort leaves
    /// references alone.
    fn effect_on(&self, reference: &ReferenceFromCell) -> Option<EffectOnSheet<'_>> {
        let effect = self.moved.effect_on(self.sheet_of(reference)?)?;

        (!matches!(effect, EffectOnSheet::Sorted(_))).then_some(effect)
    }

    fn after_edit(&self, rule_areas: Option<&Areas>) -> Result<Vec<SameFormulas>, MoveRefusal> {
        let Some(areas) = rule_areas else {
            return Ok(vec![SameFormulas {
                is_on_target_sheet: false,
                references: self.references_after(CellPos::A1, CellPos::A1, false),
                areas: Vec::new(),
            }]);
        };

        let mut groups: Vec<SameFormulas> = Vec::new();
        for piece in self.pieces_moved_alike(areas)? {
            let Some((is_on_target_sheet, area)) = self.place_after(piece) else {
                continue;
            };

            let references = self.references_after(piece.first(), area.first(), is_on_target_sheet);
            let same = groups.iter_mut().find(|group| {
                group.is_on_target_sheet == is_on_target_sheet && group.references == references
            });

            match same {
                Some(group) => group.areas.push(area),
                None => groups.push(SameFormulas {
                    is_on_target_sheet,
                    references,
                    areas: vec![area],
                }),
            }
        }

        Ok(groups)
    }

    /// The areas, cut wherever the edit starts to move the cells, or the cells
    /// that their formulas read, in another way. Like Excel, the caller asks only
    /// the first cell of a piece how its formulas change.
    fn pieces_moved_alike(&self, areas: &Areas) -> Result<Vec<Area>, MoveRefusal> {
        let row_starts = self.starts_of_change(Axis::Row);
        let column_starts = self.starts_of_change(Axis::Column);
        let reference_count = self.references.iter().map(Vec::len).sum::<usize>();
        let cost_per_piece = reference_count.max(REFERENCES_PER_PIECE_MIN);

        let mut pieces = Vec::new();
        for area in areas.as_slice() {
            let rows = cut_at(area.lines(Axis::Row), &row_starts);
            let columns = cut_at(area.lines(Axis::Column), &column_starts);
            let piece_count = pieces.len() + rows.len() * columns.len();
            if piece_count.saturating_mul(cost_per_piece) > REFERENCES_WRITTEN_MAX {
                return Err(MoveRefusal::TooManyAreas);
            }

            for row_piece in rows {
                let across = area.with_lines(row_piece);
                pieces.extend(columns.iter().map(|lines| across.with_lines(*lines)));
            }
        }

        Ok(pieces)
    }

    /// The rows or columns of a rule's cells from which on something moves in
    /// another way than in the line before.
    fn starts_of_change(&self, axis: Axis) -> Vec<u32> {
        let mut starts = Vec::new();
        if let Some(effect) = &self.effect_on_cells {
            starts.extend(effect.starts_of_change(axis));
        }

        for reference in self.references.iter().flatten() {
            let Some(effect) = self.effect_on(reference) else {
                continue;
            };

            let ends = match axis {
                Axis::Row => reference.rows,
                Axis::Column => reference.columns,
            };
            // Past the end of the sheet, a reference starts again at 0.
            let lines_read = [effect.starts_of_change(axis), vec![0]].concat();
            let relative = ends.into_iter().filter_map(EndFromCell::distance);
            starts.extend(relative.flat_map(|distance| {
                let cells = lines_read.iter();
                cells.map(move |line| (line + axis.length() - distance) % axis.length())
            }));
        }

        starts.sort_unstable();
        starts.dedup();
        starts
    }

    /// Where the cells of a piece are, and whether that is on the target sheet.
    fn place_after(&self, piece: Area) -> Option<(bool, Area)> {
        match &self.effect_on_cells {
            Some(EffectOnSheet::Shift(shift)) => {
                let after = shift.pieces(piece).first().copied()?;

                let grown = match self.moved.made_by {
                    MadeBy::ThisPerson | MadeBy::Peer => with_inserted_after(*shift, piece),
                    // The cells only come back, with the rules that they had.
                    MadeBy::Undo | MadeBy::TakingBack => None,
                };
                let area = grown.unwrap_or(after);
                Some((false, self.moved.on_the_sheet(area)?))
            }
            Some(EffectOnSheet::CutAway(cut)) => Some(
                cut.moved_part(piece)
                    .map_or((false, piece), |arrived| (true, arrived)),
            ),
            Some(EffectOnSheet::PastedOver(_) | EffectOnSheet::Sorted(_)) | None => {
                Some((false, piece))
            }
        }
    }

    /// The references of the formulas in the cell `from`, which is `to` after
    /// the edit.
    fn references_after(
        &self,
        from: CellPos,
        to: CellPos,
        is_on_target_sheet: bool,
    ) -> ReferencesOfFormulas {
        let after = |reference: &ReferenceFromCell| {
            if is_on_target_sheet {
                Some(self.taken_along(reference))
            } else {
                self.reference_after(reference, from, to)
            }
        };

        let formulas = self.references.iter();
        formulas
            .map(|references| references.iter().map(after).collect())
            .collect()
    }

    /// On another sheet, a rule reads the cells there that lie as the ones it
    /// read before, as if it were copied.
    fn taken_along(&self, reference: &ReferenceFromCell) -> ReferenceFromCell {
        let named = reference.sheet_id.as_ref();
        let is_on_new_sheet = named == self.own_sheet_id || named == self.moved.target_sheet_id();

        ReferenceFromCell {
            sheet_id: named.filter(|_| !is_on_new_sheet).cloned(),
            ..reference.clone()
        }
    }

    /// `None` when no one formula reads the right cells for all cells.
    fn read_by_lock(&self, areas: &Areas) -> Result<Option<ReadByLock>, MoveRefusal> {
        let mut own: Option<Vec<ReferenceFromCell>> = None;
        let mut target: Option<Vec<ReferenceFromCell>> = None;

        for piece in self.pieces_moved_alike(areas)? {
            let Some((is_on_target_sheet, after)) = self.place_after(piece) else {
                continue;
            };

            let (from, to) = (piece.first(), after.first());
            let references = self.references.iter().flatten();
            let read: Option<Vec<_>> = references
                .map(|reference| self.read_after(reference, from, to, is_on_target_sheet))
                .collect();
            let Some(seen) = read else {
                return Ok(None);
            };

            let known = if is_on_target_sheet {
                &mut target
            } else {
                &mut own
            };
            if *known.get_or_insert_with(|| seen.clone()) != seen {
                return Ok(None);
            }
        }

        Ok(Some(ReadByLock {
            on_own_sheet: own.unwrap_or_default(),
            on_target_sheet: target.unwrap_or_default(),
        }))
    }

    /// What a lock in `from`, which is `to` after the edit, reads then. `None` when
    /// that is gone, or is another row, column or sheet than its own.
    fn read_after(
        &self,
        reference: &ReferenceFromCell,
        from: CellPos,
        to: CellPos,
        is_on_target_sheet: bool,
    ) -> Option<ReferenceFromCell> {
        let after = self.reference_from_new_place(reference, from, to, is_on_target_sheet)?;
        let distances = |ends: [EndFromCell; 2]| ends.map(EndFromCell::distance);
        if distances(after.rows) != distances(reference.rows)
            || distances(after.columns) != distances(reference.columns)
        {
            return None;
        }

        let own_sheet_id = self.own_sheet_after(is_on_target_sheet);
        let is_on_own_sheet = after.sheet_id.is_none() || after.sheet_id.as_ref() == own_sheet_id;

        (is_on_own_sheet || is_fixed(&after)).then_some(after)
    }

    const fn own_sheet_after(&self, is_on_target_sheet: bool) -> Option<&SheetId> {
        if is_on_target_sheet {
            self.moved.target_sheet_id()
        } else {
            self.own_sheet_id
        }
    }

    /// Like [`Self::reference_after`], when the cell of the formula may go to the target
    /// sheet: the reference names the sheet that it reads if that is another one.
    fn reference_from_new_place(
        &self,
        reference: &ReferenceFromCell,
        from: CellPos,
        to: CellPos,
        is_on_target_sheet: bool,
    ) -> Option<ReferenceFromCell> {
        let after = self.reference_after(reference, from, to)?;
        let read_sheet_id = after.sheet_id.as_ref().or(self.own_sheet_id);
        let is_named = reference.sheet_id.is_some()
            || read_sheet_id != self.own_sheet_after(is_on_target_sheet);

        Some(ReferenceFromCell {
            sheet_id: read_sheet_id.filter(|_| is_named).cloned(),
            ..after
        })
    }

    /// What the lock of a range reads that stays where it is.
    fn read_in_place(&self, reference: &ReferenceFromCell) -> ReferenceFromCell {
        let is_taken = |read: Area| {
            let effect = self.effect_on(reference);
            effect.is_some_and(|here| self.moved.takes_whole(&here, read))
        };
        let read = reference.seen_from(CellPos::A1).area();
        let followed = if is_fixed(reference) && read.is_some_and(is_taken) {
            self.reference_after(reference, CellPos::A1, CellPos::A1)
        } else {
            None
        };
        followed.unwrap_or_else(|| reference.clone())
    }

    /// `None` when the cells it names are gone.
    fn reference_after(
        &self,
        reference: &ReferenceFromCell,
        from: CellPos,
        to: CellPos,
    ) -> Option<ReferenceFromCell> {
        // A name without a sheet reads the sheet of the cell that uses it.
        let Some(sheet_id) = self.sheet_of(reference) else {
            return Some(reference.clone());
        };

        let seen = reference.seen_from(from);
        let after = self.moved.follow_reference(&SheetArea {
            sheet_id: sheet_id.clone(),
            area: seen.area()?,
        })?;

        let named = if after.sheet_id == *sheet_id {
            reference.sheet_id.clone()
        } else {
            Some(after.sheet_id)
        };
        Some(seen.moved_to(named, after.area).from_cell(to))
    }
}

/// Whether it names the same cells from everywhere.
fn is_fixed(reference: &ReferenceFromCell) -> bool {
    let mut ends = reference.rows.into_iter().chain(reference.columns);
    ends.all(|end| end.distance().is_none())
}

/// `starts` are in order.
fn cut_at(lines: Lines, starts: &[u32]) -> Vec<Lines> {
    let mut first = lines.first();
    let mut pieces = Vec::with_capacity(1);
    for &start in starts {
        if lines.first() < start && start <= lines.last() {
            pieces.extend(Lines::between(lines.axis(), first, start - 1));
            first = start;
        }
    }

    pieces.extend(Lines::between(lines.axis(), first, lines.last()));
    pieces
}

/// In Excel, inserted cells get the rules of the cells above them, or to the
/// left, also below the last row of a rule.
fn with_inserted_after(shift: Shift, piece: Area) -> Option<Area> {
    let (LineShift::Insert(inserted), across) = (match shift {
        Shift::Lines(lines) => (lines, None),
        Shift::Part(part) => (part.shift(), Some(part.across())),
        Shift::Cut(_) => return None,
    }) else {
        return None;
    };

    let lines = piece.lines(inserted.axis());
    let is_beside = across.is_some_and(|moving| !moving.covers(piece.lines(moving.axis())));
    if is_beside || lines.last() + 1 != inserted.first() {
        return None;
    }

    let grown = Lines::between(lines.axis(), lines.first(), inserted.last())?;
    Some(piece.with_lines(grown))
}

impl EffectOnSheet<'_> {
    /// The rows or columns from which on the edit moves cells in another way
    /// than in the line before.
    fn starts_of_change(&self, axis: Axis) -> Vec<u32> {
        let of_lines = |shift: LineShift| {
            if shift.axis() == axis {
                starts_of_shift(shift)
            } else {
                Vec::new()
            }
        };

        match self {
            Self::Shift(Shift::Lines(shift)) => of_lines(*shift),
            Self::Shift(Shift::Part(part)) if part.across().axis() == axis => {
                ends_of(part.across()).to_vec()
            }
            Self::Shift(Shift::Part(part)) => of_lines(part.shift()),
            Self::Shift(Shift::Cut(cut)) => [cut.source().lines(axis), cut.target().lines(axis)]
                .into_iter()
                .flat_map(ends_of)
                .collect(),
            Self::CutAway(cut) => ends_of(cut.source().lines(axis)).to_vec(),
            Self::PastedOver(cut) => ends_of(cut.target().lines(axis)).to_vec(),
            Self::Sorted(_) => Vec::new(),
        }
    }
}

const fn ends_of(lines: Lines) -> [u32; 2] {
    [lines.first(), lines.last() + 1]
}

fn starts_of_shift(shift: LineShift) -> Vec<u32> {
    let length = shift.axis().length();
    match shift {
        // The last lines are pushed off the sheet.
        LineShift::Insert(lines) => vec![lines.first(), length - lines.count()],
        // A reference that reaches the end of the sheet keeps reaching it.
        LineShift::Remove(lines) => vec![lines.first(), lines.last() + 1, length - 1],
        LineShift::Move(moved) => [moved.from(), moved.landing()]
            .into_iter()
            .flat_map(ends_of)
            .collect(),
    }
}
