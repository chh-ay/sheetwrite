use sheetwrite_base::{Area, Carried, Cut, CutAway, LineShift, Shift};

use crate::areas::Areas;
use crate::change::{SheetArea, SheetId};
use crate::object_id::ObjectScope;

/// What moving cells makes of an object. An object that is on no cells and
/// points to none stays as it is.
pub(crate) trait FollowsCells: Clone {
    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    /// Whole again, if these are two parts of one object on two sheets.
    fn joined_with(&self, _part: &Self) -> Option<Self> {
        None
    }
}

/// An edit that moves cells, with the sheets it touches.
#[derive(Clone, Copy, Debug)]
pub enum MovedCells<'a> {
    OnSheet {
        sheet_id: &'a SheetId,
        shift: Shift,
    },
    ToOtherSheet {
        source_sheet_id: &'a SheetId,
        target_sheet_id: &'a SheetId,
        cut: Cut,
    },
}

/// What becomes of an item, or of its cells, when cells move.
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
    /// The edit would tear apart what can't be torn, such as a merge.
    Refused,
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
            Self::Refused => AfterMove::Refused,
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

enum EffectOnSheet {
    Shift(Shift),
    CutAway(Cut),
    PastedOver(Cut),
}

impl MovedCells<'_> {
    /// The edit that brings the cells back.
    #[must_use]
    pub const fn reversed(&self) -> Self {
        match *self {
            Self::OnSheet { sheet_id, shift } => Self::OnSheet {
                sheet_id,
                shift: shift.reversed(),
            },
            Self::ToOtherSheet {
                source_sheet_id,
                target_sheet_id,
                cut,
            } => Self::ToOtherSheet {
                source_sheet_id: target_sheet_id,
                target_sheet_id: source_sheet_id,
                cut: match Shift::Cut(cut).reversed() {
                    Shift::Cut(back) => back,
                    Shift::Lines(_) | Shift::Part(_) => cut,
                },
            },
        }
    }

    pub(crate) const fn target_sheet_id(&self) -> Option<&SheetId> {
        match self {
            Self::OnSheet { .. } => None,
            Self::ToOtherSheet {
                target_sheet_id, ..
            } => Some(target_sheet_id),
        }
    }

    fn effect_on(&self, sheet_id: &SheetId) -> Option<EffectOnSheet> {
        match *self {
            Self::OnSheet {
                sheet_id: edited,
                shift,
            } => (sheet_id == edited).then_some(EffectOnSheet::Shift(shift)),
            Self::ToOtherSheet {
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

    fn effect_in(&self, scope: &ObjectScope) -> Option<EffectOnSheet> {
        match scope {
            ObjectScope::Workbook => None,
            ObjectScope::Sheet(sheet_id) => self.effect_on(sheet_id),
        }
    }

    /// The areas follow their cells piece by piece.
    pub(crate) fn follow_areas(&self, scope: &ObjectScope, areas: &Areas) -> AfterMove<Areas> {
        let after = match self.effect_in(scope) {
            None => return AfterMove::Same,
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
        };

        after.unless_same(areas)
    }

    /// The cells of `area` stay together, or the edit is refused.
    pub(crate) fn follow_whole(&self, scope: &ObjectScope, area: Area) -> AfterMove<Area> {
        let after = match self.effect_in(scope) {
            None => return AfterMove::Same,
            Some(EffectOnSheet::Shift(Shift::Lines(LineShift::Move(moved)))) => {
                let (from, lines) = (moved.from(), area.lines(moved.from().axis()));
                let holds = |line| from.first() <= line && line <= from.last();
                let is_outside = lines.last() < from.first() || from.last() < lines.first();
                if from == moved.landing() {
                    AfterMove::Same
                } else if is_outside || (holds(lines.first()) && holds(lines.last())) {
                    whole(&Shift::Lines(LineShift::Move(moved)).pieces(area))
                } else {
                    AfterMove::Refused
                }
            }
            Some(EffectOnSheet::Shift(Shift::Cut(cut))) => {
                if cut.source().covers(area) {
                    AfterMove::on_own_sheet(cut.moved_part(area))
                } else if cut.source().intersects(area) {
                    AfterMove::Refused
                } else {
                    pasted_over(cut, area)
                }
            }
            Some(EffectOnSheet::Shift(shift)) => whole(&shift.pieces(area)),
            Some(EffectOnSheet::CutAway(cut)) => {
                if cut.source().covers(area) {
                    AfterMove::Changed {
                        on_own_sheet: None,
                        on_target_sheet: cut.moved_part(area),
                    }
                } else if cut.source().intersects(area) {
                    AfterMove::Refused
                } else {
                    AfterMove::Same
                }
            }
            Some(EffectOnSheet::PastedOver(cut)) => pasted_over(cut, area),
        };

        after.unless_same(&area)
    }

    /// Where a reference points afterwards, as in a formula; `None` when its
    /// cells are gone.
    pub(crate) fn follow_reference(&self, reference: &SheetArea) -> Option<SheetArea> {
        let SheetArea { sheet_id, area } = reference;
        let on = |followed_sheet_id: &SheetId, followed: Area| SheetArea {
            sheet_id: followed_sheet_id.clone(),
            area: followed,
        };

        match self.effect_on(sheet_id) {
            None => Some(reference.clone()),
            Some(EffectOnSheet::Shift(shift)) => match shift.carry(*area) {
                Carried::Same => Some(reference.clone()),
                Carried::At(followed) => Some(on(sheet_id, followed)),
                Carried::Gone => None,
            },
            Some(EffectOnSheet::CutAway(cut)) => match (cut.cut_away(*area), self) {
                (
                    CutAway::Taken(followed),
                    Self::ToOtherSheet {
                        target_sheet_id, ..
                    },
                ) => Some(on(target_sheet_id, followed)),
                (CutAway::Taken(followed) | CutAway::Left(followed), _) => {
                    Some(on(sheet_id, followed))
                }
            },
            Some(EffectOnSheet::PastedOver(cut)) => {
                cut.paste_over(*area).map(|followed| on(sheet_id, followed))
            }
        }
    }
}

const fn whole(pieces: &[Area]) -> AfterMove<Area> {
    match pieces {
        [] => AfterMove::on_own_sheet(None),
        [piece] => AfterMove::on_own_sheet(Some(*piece)),
        _ => AfterMove::Refused,
    }
}

const fn pasted_over(cut: Cut, area: Area) -> AfterMove<Area> {
    if cut.target().covers(area) {
        AfterMove::on_own_sheet(None)
    } else if cut.target().intersects(area) {
        AfterMove::Refused
    } else {
        AfterMove::Same
    }
}

#[cfg(test)]
mod tests;
