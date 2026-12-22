//! Rules and names follow moved cells together with the references in their
//! formulas. Excel moves the formula of each cell on its own, so one rule can
//! become several.

use sheetwrite_base::{Area, Axis, CellPos, LineShift, Lines, Shift};

use super::{EffectOnSheet, MoveRefusal, MovedCells};
use crate::areas::Areas;
use crate::formula::{EndFromCell, Formula, FormulaReferences, ReferenceFromCell};
use crate::ids::{ObjectScope, SheetId};
use crate::sheet_area::SheetArea;

/// An edit cuts each area into a few pieces. More of them take a formula with
/// thousands of references.
const PIECE_COUNT_MAX: usize = 16_384;

/// A rule or a name.
pub(crate) trait HoldsFormulas: Clone + PartialEq {
    /// Where a rule applies. Its formulas are written for the first cell of the
    /// first area. `None` for a name: its formula is written for A1.
    fn areas(&self) -> Option<&Areas>;

    /// The same object elsewhere, with `change` called for each formula in a
    /// fixed order.
    fn with(&self, areas: Option<Areas>, change: &mut dyn FnMut(&Formula) -> Formula) -> Self;

    fn first_cell(&self) -> CellPos {
        self.areas().map_or(CellPos::A1, Areas::first_cell)
    }

    /// The same rule on other cells; `None` when a formula gets too long.
    fn written_for(&self, areas: Areas, formulas: &dyn FormulaReferences) -> Option<Self> {
        let (from, to) = (self.first_cell(), areas.first_cell());
        let mut is_too_long = false;

        let written = self.with(Some(areas), &mut |formula| {
            formulas.formula_in(formula, from, to).unwrap_or_else(|| {
                is_too_long = true;
                formula.clone()
            })
        });

        (!is_too_long).then_some(written)
    }
}

/// What an edit makes of one object: usually one piece, none if it goes.
#[derive(Debug)]
pub(crate) struct Pieces<T> {
    pub(crate) on_own_sheet: Vec<T>,
    pub(crate) on_target_sheet: Vec<T>,
}

impl<T> Pieces<T> {
    pub(crate) fn map<U>(self, change: impl Fn(T) -> U) -> Pieces<U> {
        Pieces {
            on_own_sheet: self.on_own_sheet.into_iter().map(&change).collect(),
            on_target_sheet: self.on_target_sheet.into_iter().map(&change).collect(),
        }
    }
}

type ReferencesOfFormulas = Vec<Vec<Option<ReferenceFromCell>>>;

/// Cells whose formulas say the same after the edit.
struct SameFormulas {
    is_on_target_sheet: bool,
    references: ReferencesOfFormulas,
    areas: Vec<Area>,
}

impl MovedCells<'_> {
    /// `None` when the edit leaves the object as it is.
    pub(crate) fn follow_formulas<T: HoldsFormulas>(
        &self,
        scope: &ObjectScope,
        object: &T,
        formulas: &dyn FormulaReferences,
    ) -> Result<Option<Pieces<T>>, MoveRefusal> {
        let first_cell = object.first_cell();
        let mut references = Vec::new();
        object.with(object.areas().cloned(), &mut |formula| {
            references.push(formulas.references_from(formula, first_cell));
            formula.clone()
        });

        let Some(groups) = self.groups_after_edit(scope, object.areas(), references)? else {
            return Ok(None);
        };

        let mut pieces = Pieces {
            on_own_sheet: Vec::new(),
            on_target_sheet: Vec::new(),
        };
        for same in groups {
            let sheet_pieces = if same.is_on_target_sheet {
                &mut pieces.on_target_sheet
            } else {
                &mut pieces.on_own_sheet
            };

            sheet_pieces.push(piece_of(object, same, formulas)?);
        }

        let is_same = pieces.on_target_sheet.is_empty()
            && matches!(pieces.on_own_sheet.as_slice(), [only] if only == object);
        Ok((!is_same).then_some(pieces))
    }

    /// `None` when the edit touches neither the cells nor what they read.
    fn groups_after_edit(
        &self,
        scope: &ObjectScope,
        areas: Option<&Areas>,
        references: Vec<Vec<ReferenceFromCell>>,
    ) -> Result<Option<Vec<SameFormulas>>, MoveRefusal> {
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

    /// In Excel, a rule stays under what is pasted on it. If a rule comes along
    /// from another sheet, it takes its cells afterwards.
    fn effect_on_rule(&self, sheet_id: &SheetId, areas: &Areas) -> Option<EffectOnSheet<'_>> {
        self.effect_on(sheet_id).filter(|effect| match effect {
            EffectOnSheet::Shift(Shift::Cut(cut)) => areas
                .as_slice()
                .iter()
                .any(|area| area.intersects(cut.source())),
            EffectOnSheet::Shift(_) | EffectOnSheet::CutAway(_) | EffectOnSheet::Removed => true,
            EffectOnSheet::PastedOver(_) | EffectOnSheet::Sorted(_) => false,
        })
    }
}

struct Follower<'m> {
    moved: &'m MovedCells<'m>,
    /// `None` for a name.
    own_sheet_id: Option<&'m SheetId>,
    effect_on_cells: Option<EffectOnSheet<'m>>,
    references: Vec<Vec<ReferenceFromCell>>,
}

impl Follower<'_> {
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

    fn after_edit(&self, areas: Option<&Areas>) -> Result<Vec<SameFormulas>, MoveRefusal> {
        let Some(areas) = areas else {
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

        let mut pieces = Vec::new();
        for area in areas.as_slice() {
            let rows = cut_at(area.lines(Axis::Row), &row_starts);
            let columns = cut_at(area.lines(Axis::Column), &column_starts);
            if pieces.len() + rows.len() * columns.len() > PIECE_COUNT_MAX {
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
            let changes = effect.starts_of_change(axis);
            for end in ends {
                let EndFromCell::Ahead(distance) = end else {
                    continue;
                };

                // Past the end of the sheet, a reference starts again at 0.
                let lines_read = changes.iter().copied().chain([0]);
                starts.extend(
                    lines_read.map(|line| (line + axis.length() - distance) % axis.length()),
                );
            }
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

                Some((false, with_inserted_after(*shift, piece).unwrap_or(after)))
            }
            Some(EffectOnSheet::Removed) => None,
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

fn piece_of<T: HoldsFormulas>(
    object: &T,
    same: SameFormulas,
    formulas: &dyn FormulaReferences,
) -> Result<T, MoveRefusal> {
    let areas = Areas::of_pieces(same.areas);
    if areas.as_ref().is_some_and(Areas::are_too_many) {
        return Err(MoveRefusal::TooManyAreas);
    }

    let first_cell = areas.as_ref().map_or(CellPos::A1, Areas::first_cell);
    let mut references_of_next = same.references.into_iter();
    let mut is_too_long = false;
    let piece = object.with(areas, &mut |formula| {
        let mut references = references_of_next.next().into_iter().flatten();
        let text = formulas.with_references(formula.as_str(), &mut |_| {
            let after = references.next().flatten()?;
            Some(after.seen_from(first_cell))
        });

        Formula::new(&text).unwrap_or_else(|| {
            is_too_long = true;
            formula.clone()
        })
    });

    if is_too_long {
        Err(MoveRefusal::FormulaTooLong)
    } else {
        Ok(piece)
    }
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
            Self::Sorted(_) | Self::Removed => Vec::new(),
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
