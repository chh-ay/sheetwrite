mod formulas;
mod tables;

pub(crate) use formulas::HoldsFormulas;
pub(crate) use formulas::Pieces;
pub(crate) use tables::ColumnEdit;
pub(crate) use tables::TableAfter;
pub(crate) use tables::TableCells;

use sheetwrite_base::{Area, Carried, Cut, CutAway, LineShift, PartShift, Shift};

use crate::areas::Areas;
use crate::formula::{Formula, FormulaReferences};
use crate::ids::{ObjectScope, SheetId};
use crate::sheet_area::SheetArea;
use crate::sorted_rows::{RowPlaces, SortedRows};

/// What moving cells makes of an object. An object that is on no cells and
/// points to none stays as it is.
pub(crate) trait FollowsCells: Clone {
    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    /// As [`Self::after_move`], for a type with formulas: an edit can cut it into
    /// pieces that need different ones.
    fn pieces_after_move(
        &self,
        scope: &ObjectScope,
        moved: &MovedCells<'_>,
        _formulas: &dyn FormulaReferences,
    ) -> Result<Option<Pieces<Self>>, MoveRefusal> {
        self.after_move(scope, moved).into_pieces()
    }

    /// The same object with `change` called for each formula; `None` for a type
    /// without formulas.
    fn with_formulas(&self, _change: &mut dyn FnMut(&Formula) -> Formula) -> Option<Self> {
        None
    }

    /// The cells of a rule; `None` for every other type.
    fn rule_areas(&self) -> Option<&Areas> {
        None
    }

    /// The same rule on other cells. `None` when it isn't a rule, or a formula
    /// gets too long.
    fn rule_written_for(&self, _areas: Areas, _formulas: &dyn FormulaReferences) -> Option<Self> {
        None
    }

    /// Whole again, if these are two parts of one object on two sheets.
    fn joined_with(&self, _part: &Self) -> Option<Self> {
        None
    }
}

/// An edit that moves cells, with the sheets it touches.
#[derive(Clone, Copy, Debug)]
pub struct MovedCells<'a> {
    movement: Movement<'a>,
    /// An undo. It isn't refused where the user's own edit would be: a row that
    /// was moved into a table may leave it again.
    brings_back: bool,
}

#[derive(Clone, Copy, Debug)]
enum Movement<'a> {
    OnSheet {
        sheet_id: &'a SheetId,
        shift: Shift,
    },
    ToOtherSheet {
        source_sheet_id: &'a SheetId,
        target_sheet_id: &'a SheetId,
        cut: Cut,
    },
    Sort {
        sheet_id: &'a SheetId,
        places: RowPlaces<'a>,
    },
    RemoveSheet(&'a SheetId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveRefusal {
    /// Only a part of a merge would move.
    Torn,
    /// Excel asks for whole rows of a table, or for the whole table.
    TearsTable,
    RemovesTableHeader,
    /// A table keeps at least one row under its header.
    RemovesTableRows,
    TooManyAreas,
    FormulaTooLong,
}

/// What becomes of an object, or of its cells, when cells move.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum AfterMove<T> {
    Same,
    Changed {
        /// `None` when nothing is left there.
        on_own_sheet: Option<T>,
        /// The part that was cut to the other sheet.
        on_target_sheet: Option<T>,
    },
    Refused(MoveRefusal),
}

impl<T> AfterMove<T> {
    pub(crate) fn map<U>(self, change: impl Fn(T) -> U) -> AfterMove<U> {
        match self {
            Self::Same => AfterMove::Same,
            Self::Changed {
                on_own_sheet,
                on_target_sheet,
            } => AfterMove::Changed {
                on_own_sheet: on_own_sheet.map(&change),
                on_target_sheet: on_target_sheet.map(&change),
            },
            Self::Refused(refusal) => AfterMove::Refused(refusal),
        }
    }

    pub(crate) fn into_pieces(self) -> Result<Option<Pieces<T>>, MoveRefusal> {
        match self {
            Self::Same => Ok(None),
            Self::Changed {
                on_own_sheet,
                on_target_sheet,
            } => Ok(Some(Pieces {
                on_own_sheet: on_own_sheet.into_iter().collect(),
                on_target_sheet: on_target_sheet.into_iter().collect(),
            })),
            Self::Refused(refusal) => Err(refusal),
        }
    }

    const fn on_own_sheet(on_own_sheet: Option<T>) -> Self {
        Self::Changed {
            on_own_sheet,
            on_target_sheet: None,
        }
    }
}

impl<T: PartialEq> AfterMove<T> {
    fn unless_same(self, before: &T) -> Self {
        let is_same = matches!(
            &self,
            Self::Changed { on_own_sheet: Some(after), on_target_sheet: None } if after == before
        );

        if is_same {
            Self::Same
        } else {
            self
        }
    }
}

enum EffectOnSheet<'a> {
    Shift(Shift),
    CutAway(Cut),
    PastedOver(Cut),
    Sorted(RowPlaces<'a>),
    Removed,
}

impl<'a> MovedCells<'a> {
    const fn new(movement: Movement<'a>) -> Self {
        Self {
            movement,
            brings_back: false,
        }
    }

    #[must_use]
    pub const fn on_sheet(sheet_id: &'a SheetId, shift: Shift) -> Self {
        Self::new(Movement::OnSheet { sheet_id, shift })
    }

    /// Cells cut from one sheet and pasted on another one, or on the same.
    #[must_use]
    pub fn cut(source_sheet_id: &'a SheetId, target_sheet_id: &'a SheetId, cut: Cut) -> Self {
        if source_sheet_id == target_sheet_id {
            Self::on_sheet(source_sheet_id, Shift::Cut(cut))
        } else {
            Self::new(Movement::ToOtherSheet {
                source_sheet_id,
                target_sheet_id,
                cut,
            })
        }
    }

    #[must_use]
    pub fn sort(sheet_id: &'a SheetId, rows: &'a SortedRows) -> Self {
        Self::new(Movement::Sort {
            sheet_id,
            places: rows.there(),
        })
    }

    /// Nothing brings these cells back, so [`Self::reversed`] is the same again.
    pub(crate) const fn remove_sheet(sheet_id: &'a SheetId) -> Self {
        Self::new(Movement::RemoveSheet(sheet_id))
    }

    pub(crate) const fn is_sort(&self) -> bool {
        matches!(self.movement, Movement::Sort { .. })
    }

    /// The edit that brings the cells back. An undo is made with this one.
    #[must_use]
    pub const fn reversed(&self) -> Self {
        let movement = match self.movement {
            Movement::OnSheet { sheet_id, shift } => Movement::OnSheet {
                sheet_id,
                shift: shift.reversed(),
            },
            Movement::ToOtherSheet {
                source_sheet_id,
                target_sheet_id,
                cut,
            } => Movement::ToOtherSheet {
                source_sheet_id: target_sheet_id,
                target_sheet_id: source_sheet_id,
                cut: match Shift::Cut(cut).reversed() {
                    Shift::Cut(back) => back,
                    Shift::Lines(_) | Shift::Part(_) => cut,
                },
            },
            Movement::Sort { sheet_id, places } => Movement::Sort {
                sheet_id,
                places: places.reversed(),
            },
            Movement::RemoveSheet(sheet_id) => Movement::RemoveSheet(sheet_id),
        };

        Self {
            movement,
            brings_back: !self.brings_back,
        }
    }

    pub(crate) const fn target_sheet_id(&self) -> Option<&SheetId> {
        match self.movement {
            Movement::OnSheet { .. } | Movement::Sort { .. } | Movement::RemoveSheet(_) => None,
            Movement::ToOtherSheet {
                target_sheet_id, ..
            } => Some(target_sheet_id),
        }
    }

    fn effect_on(&self, sheet_id: &SheetId) -> Option<EffectOnSheet<'a>> {
        match self.movement {
            Movement::OnSheet {
                sheet_id: edited,
                shift,
            } => (sheet_id == edited).then_some(EffectOnSheet::Shift(shift)),
            Movement::Sort {
                sheet_id: edited,
                places,
            } => (sheet_id == edited).then_some(EffectOnSheet::Sorted(places)),
            Movement::RemoveSheet(removed) => {
                (sheet_id == removed).then_some(EffectOnSheet::Removed)
            }
            Movement::ToOtherSheet {
                source_sheet_id,
                target_sheet_id,
                cut,
            } => {
                if sheet_id == source_sheet_id {
                    Some(EffectOnSheet::CutAway(cut))
                } else {
                    (sheet_id == target_sheet_id).then_some(EffectOnSheet::PastedOver(cut))
                }
            }
        }
    }

    fn effect_in(&self, scope: &ObjectScope) -> Option<EffectOnSheet<'a>> {
        match scope {
            ObjectScope::Workbook => None,
            ObjectScope::Sheet(sheet_id) => self.effect_on(sheet_id),
        }
    }

    /// The areas follow their cells piece by piece.
    pub(crate) fn follow_areas(&self, scope: &ObjectScope, areas: &Areas) -> AfterMove<Areas> {
        let after = match self.effect_in(scope) {
            None => return AfterMove::Same,
            Some(EffectOnSheet::Removed) => AfterMove::on_own_sheet(None),
            Some(EffectOnSheet::Shift(shift)) => {
                AfterMove::on_own_sheet(areas.replaced(|area| shift.pieces(area)))
            }
            Some(EffectOnSheet::CutAway(cut)) => AfterMove::Changed {
                on_own_sheet: areas.replaced(|area| area.without(cut.source())),
                on_target_sheet: areas.replaced(|area| cut.moved_part(area)),
            },
            Some(EffectOnSheet::PastedOver(cut)) => {
                AfterMove::on_own_sheet(areas.replaced(|area| area.without(cut.target())))
            }
            Some(EffectOnSheet::Sorted(places)) => areas_after_sort(places, areas),
        };

        let has_too_many = matches!(
            &after,
            AfterMove::Changed { on_own_sheet, on_target_sheet }
                if [on_own_sheet, on_target_sheet].into_iter().flatten().any(Areas::are_too_many)
        );

        if has_too_many {
            AfterMove::Refused(MoveRefusal::TooManyAreas)
        } else {
            after.unless_same(areas)
        }
    }

    /// The cells of `area` stay together, or the edit is refused.
    pub(crate) fn follow_whole(&self, scope: &ObjectScope, area: Area) -> AfterMove<Area> {
        let after = match self.effect_in(scope) {
            None => return AfterMove::Same,
            Some(EffectOnSheet::Removed) => AfterMove::on_own_sheet(None),
            Some(EffectOnSheet::Shift(Shift::Lines(shift))) => after_line_shift(shift, area),
            Some(EffectOnSheet::Shift(Shift::Part(part))) => after_part_shift(part, area),
            Some(EffectOnSheet::Shift(Shift::Cut(cut))) => {
                if cut.source() == cut.target() {
                    AfterMove::Same
                } else if cut.source().covers(area) {
                    AfterMove::on_own_sheet(cut.moved_part(area))
                } else if cut.source().intersects(area) {
                    AfterMove::Refused(MoveRefusal::Torn)
                } else {
                    pasted_over(cut, area)
                }
            }
            Some(EffectOnSheet::CutAway(cut)) => {
                if cut.source().covers(area) {
                    AfterMove::Changed {
                        on_own_sheet: None,
                        on_target_sheet: cut.moved_part(area),
                    }
                } else if cut.source().intersects(area) {
                    AfterMove::Refused(MoveRefusal::Torn)
                } else {
                    AfterMove::Same
                }
            }
            Some(EffectOnSheet::PastedOver(cut)) => pasted_over(cut, area),
            Some(EffectOnSheet::Sorted(places)) => area_after_sort(places, area),
        };

        after.unless_same(&area)
    }

    /// Where a reference points afterwards, as in a formula; `None` when its
    /// cells are gone. A sort leaves references alone.
    pub(crate) fn follow_reference(&self, reference: &SheetArea) -> Option<SheetArea> {
        let SheetArea { sheet_id, area } = reference;
        let on = |followed_sheet_id: &SheetId, followed: Area| SheetArea {
            sheet_id: followed_sheet_id.clone(),
            area: followed,
        };

        match self.effect_on(sheet_id) {
            None | Some(EffectOnSheet::Sorted(_)) => Some(reference.clone()),
            Some(EffectOnSheet::Shift(shift)) => match shift.carry(*area) {
                Carried::Same => Some(reference.clone()),
                Carried::At(followed) => Some(on(sheet_id, followed)),
                Carried::Gone => None,
            },
            Some(EffectOnSheet::Removed) => None,
            Some(EffectOnSheet::CutAway(cut)) => match cut.cut_away(*area) {
                CutAway::Taken(followed) => {
                    let target_sheet_id = self.target_sheet_id().unwrap_or(sheet_id);
                    Some(on(target_sheet_id, followed))
                }
                CutAway::Left(followed) => Some(on(sheet_id, followed)),
            },
            Some(EffectOnSheet::PastedOver(cut)) => {
                cut.paste_over(*area).map(|followed| on(sheet_id, followed))
            }
        }
    }
}

fn after_line_shift(shift: LineShift, area: Area) -> AfterMove<Area> {
    if let LineShift::Move(moved) = shift {
        let (from, lines) = (moved.from(), area.lines(moved.from().axis()));
        if from == moved.landing() {
            return AfterMove::Same;
        }

        if from.meets(lines) && !from.covers(lines) {
            return AfterMove::Refused(MoveRefusal::Torn);
        }
    }

    match Shift::Lines(shift).pieces(area).as_slice() {
        [] => AfterMove::on_own_sheet(None),
        [piece] => AfterMove::on_own_sheet(Some(*piece)),
        _ => AfterMove::Refused(MoveRefusal::Torn),
    }
}

/// Where the shift reaches only a part of the area's width, the area must be
/// one that nothing moves in.
fn after_part_shift(part: PartShift, area: Area) -> AfterMove<Area> {
    let (across, beside) = (part.across(), area.lines(part.across().axis()));
    if !across.meets(beside) {
        return AfterMove::Same;
    }

    let after = after_line_shift(part.shift(), area).unless_same(&area);
    if across.covers(beside) || after == AfterMove::Same {
        after
    } else {
        AfterMove::Refused(MoveRefusal::Torn)
    }
}

/// The areas follow their rows only if each one that the sort touches lies in one
/// sorted row. If some moved and others stayed, they could overlap.
fn areas_after_sort(places: RowPlaces<'_>, areas: &Areas) -> AfterMove<Areas> {
    let sorted = places.area();
    let stays = areas.as_slice().iter().any(|area| {
        let is_in_one_sorted_row = sorted.covers(*area) && area.first().row == area.last().row;
        area.intersects(sorted) && !is_in_one_sorted_row
    });

    if stays {
        return AfterMove::Same;
    }

    let after = areas.replaced(|area| {
        let moved = sorted.covers(area).then(|| places.place_of(area));
        moved.unwrap_or(Some(area))
    });

    AfterMove::on_own_sheet(after)
}

fn area_after_sort(places: RowPlaces<'_>, area: Area) -> AfterMove<Area> {
    if !places.area().intersects(area) {
        return AfterMove::Same;
    }

    let together = places.area().covers(area).then(|| places.place_of(area));
    together
        .flatten()
        .map_or(AfterMove::Refused(MoveRefusal::Torn), |followed| {
            AfterMove::on_own_sheet(Some(followed))
        })
}

const fn pasted_over(cut: Cut, area: Area) -> AfterMove<Area> {
    if cut.target().covers(area) {
        AfterMove::on_own_sheet(None)
    } else if cut.target().intersects(area) {
        AfterMove::Refused(MoveRefusal::Torn)
    } else {
        AfterMove::Same
    }
}

#[cfg(test)]
mod tests;
