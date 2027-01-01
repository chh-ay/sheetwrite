mod formulas;
mod tables;

pub(crate) use formulas::LeftBehind;
pub(crate) use formulas::ReadByLock;
pub(crate) use formulas::SameFormulas;
pub(crate) use tables::ColumnEdit;
pub(crate) use tables::TableAfter;
pub(crate) use tables::TableCells;

use sheetwrite_base::{
    Area, Axis, Carried, CellPos, Col, Cut, CutAway, LineShift, Lines, PartShift, Row, Shift,
};

use crate::anchor::Anchor;
use crate::areas::Areas;
use crate::formula::FormulaChange;
use crate::ids::{ObjectScope, SheetId};
use crate::record::{ChangedByField, ChangedFields};
use crate::sheet_area::SheetArea;
use crate::sheet_cell::SheetCell;
use crate::sorted_rows::{RowPlaces, SortedRows};
use crate::tabs::Tabs;

/// What moving cells makes of an object.
pub(crate) trait FollowsCells: Clone {
    /// The fields that say on which cells it is, or none for an object that isn't on any.
    const PLACE_FIELDS: &'static [&'static str];

    /// Not asked for an object with formulas, see [`OwnFormulas`].
    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self>;

    /// What is left of an object when a sheet that it points to isn't among
    /// `tabs`. Its own sheet is.
    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self>;

    /// Where a drawing is; `None` for every other type.
    fn anchor(&self) -> Option<&Anchor> {
        None
    }

    /// Whole again, if these are two parts of one object on two sheets.
    fn joined_with(&self, _part: &Self) -> Option<Self> {
        None
    }

    /// The same object with `change` called for each defined name that it reads cells by, as a
    /// formula with nothing else. `None` when it has none.
    fn with_names(&self, _change: &mut FormulaChange<'_>) -> Option<Self> {
        None
    }
}

/// The formulas that an object has of its own. Types that are `moved by NamedSheets` in
/// `object_type.rs` implement it; the list there gives the others none.
pub(crate) trait OwnFormulas: FollowsCells + ChangedByField {
    /// The fields that a patch always changes together, because the formulas are written
    /// for the first cell of the areas.
    const CHANGED_TOGETHER: &'static [&'static str];

    fn with_dependent_fields(&self, fields: ChangedFields) -> ChangedFields {
        fields.with_dependent(Self::CHANGED_TOGETHER, Self::FIELDS)
    }

    /// Whether one of these fields says on which cells the object is.
    fn have_its_place(&self, fields: &ChangedFields) -> bool {
        fields.change_one_of(Self::PLACE_FIELDS, Self::FIELDS)
    }

    /// The cells of a rule, which is cut up when only some of them move. The formulas of
    /// a rule are written for the first cell of its first area, a name's for A1, and those
    /// of a table for the first data cell of their column.
    fn rule_areas(&self) -> Option<&Areas>;

    /// The same object with `change` called for each formula in a fixed order, and
    /// a rule on `areas` if there are any. `None` when it has no formula: then
    /// [`FollowsCells::after_move`] says where it goes.
    fn with_formulas(&self, areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self>;
}

impl<T: OwnFormulas> OwnFormulas for Box<T> {
    const CHANGED_TOGETHER: &'static [&'static str] = T::CHANGED_TOGETHER;

    fn rule_areas(&self) -> Option<&Areas> {
        T::rule_areas(self)
    }

    fn with_formulas(&self, areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self> {
        T::with_formulas(self, areas, change).map(Self::new)
    }
}

impl<T: FollowsCells> FollowsCells for Box<T> {
    const PLACE_FIELDS: &'static [&'static str] = T::PLACE_FIELDS;

    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        T::without_missing_sheets(self, tabs).map(Self::new)
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        T::after_move(self, scope, moved).map(Self::new)
    }

    fn joined_with(&self, part: &Self) -> Option<Self> {
        T::joined_with(self, part).map(Self::new)
    }

    fn with_names(&self, change: &mut FormulaChange<'_>) -> Option<Self> {
        T::with_names(self, change).map(Self::new)
    }

    fn anchor(&self) -> Option<&Anchor> {
        T::anchor(self)
    }
}

/// Whose edit it is. Excel doesn't let a person take a merge apart, or merge cells of a
/// table. A peer's edit is in the peer's document already, so here the merge gives way.
/// A file that is opened counts as a peer's: it is so already, and we didn't decide it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MadeBy {
    ThisPerson,
    /// An undo or a redo. What it leads to was there before, so it may do what the
    /// person's own edit may not.
    Undo,
    /// Takes back what was only tried, or what is refused after all. Nobody has heard of it,
    /// so everything is exactly as it was, also what an undo leaves changed.
    TakingBack,
    Peer,
}

/// An edit that moves cells, with the sheets it touches.
#[derive(Clone, Copy, Debug)]
pub struct MovedCells<'a> {
    movement: Movement<'a>,
    made_by: MadeBy,
    /// Where a shift of a part of the lines ends; `None` for an edit that moves
    /// nothing past the sheet's end.
    last_cell: Option<CellPos>,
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
}

/// Whole rows or columns that are inserted or removed on one sheet, with the edit
/// back. An area has at most one place afterwards, and no object refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineEdit {
    sheet_id: SheetId,
    there: LineShift,
    back: LineShift,
}

impl LineEdit {
    pub(crate) fn reversed(self) -> Self {
        Self {
            sheet_id: self.sheet_id,
            there: self.back,
            back: self.there,
        }
    }

    pub(crate) const fn sheet_id(&self) -> &SheetId {
        &self.sheet_id
    }

    pub(crate) fn is_on(&self, sheet_id: &SheetId) -> bool {
        self.sheet_id == *sheet_id
    }

    /// Where the area is afterwards; `None` when the edit back doesn't restore it.
    pub(crate) fn carry(&self, area: Area) -> Option<Area> {
        let carried = |shift: LineShift, before: Area| match Shift::Lines(shift).carry(before) {
            Carried::Same => Some(before),
            Carried::At(after) => Some(after),
            Carried::Gone => None,
        };

        let after = carried(self.there, area)?;
        (carried(self.back, after)? == area).then_some(after)
    }
}

pub(crate) struct CutBetweenSheets<'a> {
    pub(crate) source_id: &'a SheetId,
    pub(crate) target_id: &'a SheetId,
    pub(crate) cut: Cut,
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
    /// Cells would part from the ones that say whether they are locked.
    PartsCellsFromLock,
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

/// What becomes of an object that points to other sheets.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum WithoutMissingSheets<T> {
    Same,
    Changed(T),
    /// The object belongs to the workbook, but its own place is on a missing
    /// sheet, so it can't be put there.
    OnMissingSheet {
        sheet_id: SheetId,
        /// What stays when that sheet is removed.
        left: Option<T>,
    },
}

impl<T> WithoutMissingSheets<T> {
    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> WithoutMissingSheets<U> {
        match self {
            Self::Same => WithoutMissingSheets::Same,
            Self::Changed(object) => WithoutMissingSheets::Changed(change(object)),
            Self::OnMissingSheet { sheet_id, left } => WithoutMissingSheets::OnMissingSheet {
                sheet_id,
                left: left.map(change),
            },
        }
    }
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
}

impl<'a> MovedCells<'a> {
    const fn new(movement: Movement<'a>) -> Self {
        Self {
            movement,
            made_by: MadeBy::ThisPerson,
            last_cell: None,
        }
    }

    #[must_use]
    pub const fn on_sheet(sheet_id: &'a SheetId, shift: Shift) -> Self {
        Self::new(Movement::OnSheet { sheet_id, shift })
    }

    #[must_use]
    pub const fn made_by(self, made_by: MadeBy) -> Self {
        Self { made_by, ..self }
    }

    pub(crate) const fn maker(&self) -> MadeBy {
        self.made_by
    }

    /// Nothing is left past `last_cell`, the last one of the sheet.
    #[must_use]
    pub const fn ending_at(self, last_cell: CellPos) -> Self {
        Self {
            last_cell: Some(last_cell),
            ..self
        }
    }

    fn on_the_sheet(&self, area: Area) -> Option<Area> {
        let Some(end) = self.last_cell else {
            return Some(area);
        };

        let (first, last) = (area.first(), area.last());
        let is_past_the_end = first.row > end.row || first.col > end.col;
        let left = CellPos {
            row: last.row.min(end.row),
            col: last.col.min(end.col),
        };

        (!is_past_the_end).then(|| Area::new(first, left))
    }

    /// Whether a merge on `area` comes apart where it can't stay whole. A line that
    /// lands inside one always does that, as in Excel.
    pub(crate) const fn takes_apart(&self, area: Area) -> bool {
        let Some((_, Shift::Lines(LineShift::Move(moved)))) = self.shift_on_sheet() else {
            return false;
        };

        let from = moved.from();
        match self.made_by {
            MadeBy::ThisPerson => !from.meets(area.lines(from.axis())),
            MadeBy::Undo | MadeBy::TakingBack | MadeBy::Peer => true,
        }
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

    pub(crate) const fn is_sort(&self) -> bool {
        matches!(self.movement, Movement::Sort { .. })
    }

    /// The edit that brings the cells back.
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
        };

        Self {
            movement,
            made_by: MadeBy::Undo,
            ..*self
        }
    }

    /// Whether it is a cut of some of these cells, and not of all.
    pub(crate) fn cuts_a_part_of(&self, cells: &SheetArea) -> bool {
        let (from, source) = match self.movement {
            Movement::OnSheet {
                sheet_id,
                shift: Shift::Cut(cut),
            } => (sheet_id, cut.source()),
            Movement::ToOtherSheet {
                source_sheet_id,
                cut,
                ..
            } => (source_sheet_id, cut.source()),
            Movement::OnSheet { .. } | Movement::Sort { .. } => return false,
        };
        *from == cells.sheet_id && source.intersects(cells.area) && !source.covers(cells.area)
    }

    pub(crate) const fn is_cut(&self) -> bool {
        matches!(
            self.movement,
            Movement::ToOtherSheet { .. }
                | Movement::OnSheet {
                    shift: Shift::Cut(_),
                    ..
                }
        )
    }

    pub(crate) fn line_edit(&self) -> Option<LineEdit> {
        let (sheet_id, Shift::Lines(there)) = self.shift_on_sheet()? else {
            return None;
        };

        let is_line_edit = matches!(there, LineShift::Insert(_) | LineShift::Remove(_));
        is_line_edit.then(|| LineEdit {
            sheet_id: sheet_id.clone(),
            there,
            back: there.reversed(),
        })
    }

    pub(crate) const fn shift_on_sheet(&self) -> Option<(&SheetId, Shift)> {
        match self.movement {
            Movement::OnSheet { sheet_id, shift } => Some((sheet_id, shift)),
            Movement::ToOtherSheet { .. } | Movement::Sort { .. } => None,
        }
    }

    pub(crate) const fn cut_between_sheets(&self) -> Option<CutBetweenSheets<'_>> {
        match self.movement {
            Movement::ToOtherSheet {
                source_sheet_id,
                target_sheet_id,
                cut,
            } => Some(CutBetweenSheets {
                source_id: source_sheet_id,
                target_id: target_sheet_id,
                cut,
            }),
            Movement::OnSheet { .. } | Movement::Sort { .. } => None,
        }
    }

    /// The sheets whose cells move or are pasted over.
    #[must_use]
    pub fn sheet_ids(&self) -> Vec<&SheetId> {
        match self.movement {
            Movement::OnSheet { sheet_id, .. } | Movement::Sort { sheet_id, .. } => vec![sheet_id],
            Movement::ToOtherSheet {
                source_sheet_id,
                target_sheet_id,
                ..
            } => vec![source_sheet_id, target_sheet_id],
        }
    }

    pub(crate) const fn target_sheet_id(&self) -> Option<&SheetId> {
        match self.movement {
            Movement::OnSheet { .. } | Movement::Sort { .. } => None,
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
            Some(EffectOnSheet::Shift(shift)) => AfterMove::on_own_sheet(areas.replaced(|area| {
                let pieces = shift.pieces(area).into_iter();
                pieces.filter_map(|piece| self.on_the_sheet(piece))
            })),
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

    /// A protected range moves with single cells only when all of it does. Else cells come and
    /// go, and it stays where it is. Whole lines adjust it. A sort never does.
    pub(crate) fn follow_protected(&self, scope: &ObjectScope, areas: &Areas) -> AfterMove<Areas> {
        match scope {
            ObjectScope::Sheet(sheet_id) if self.adjusts_range(sheet_id, areas) => {
                self.follow_areas(scope, areas)
            }
            ObjectScope::Sheet(_) | ObjectScope::Workbook => AfterMove::Same,
        }
    }

    /// See [`Self::follow_protected`].
    pub(crate) fn adjusts_range(&self, sheet_id: &SheetId, areas: &Areas) -> bool {
        self.effect_on(sheet_id).is_some_and(|effect| {
            let mut own = areas.as_slice().iter();
            self.moves_lines() || own.all(|&area| self.takes_whole(&effect, area))
        })
    }

    const fn moves_lines(&self) -> bool {
        matches!(self.shift_on_sheet(), Some((_, Shift::Lines(_))))
    }

    /// Whether single cells move, and `area` with them, all of it and to one place.
    fn takes_whole(&self, effect: &EffectOnSheet<'_>, area: Area) -> bool {
        match effect {
            EffectOnSheet::Shift(shift @ Shift::Part(_)) => {
                let counts =
                    |cells: Area| [Axis::Row, Axis::Column].map(|axis| cells.lines(axis).count());
                matches!(shift.pieces(area).as_slice(), &[after] if after != area
                    && counts(after) == counts(area)
                    && self.on_the_sheet(after) == Some(after))
            }
            EffectOnSheet::Shift(Shift::Cut(cut)) | EffectOnSheet::CutAway(cut) => {
                cut.source().covers(area)
            }
            EffectOnSheet::Shift(Shift::Lines(_))
            | EffectOnSheet::PastedOver(_)
            | EffectOnSheet::Sorted(_) => false,
        }
    }

    /// The cells of `area` stay together, or the edit is refused.
    pub(crate) fn follow_whole(&self, scope: &ObjectScope, area: Area) -> AfterMove<Area> {
        let after = match self.effect_in(scope) {
            None => return AfterMove::Same,
            Some(EffectOnSheet::Shift(Shift::Lines(shift))) => after_line_shift(shift, area),
            Some(EffectOnSheet::Shift(Shift::Part(part))) => {
                self.whole_on_the_sheet(after_part_shift(part, area))
            }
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

    /// An area that is pushed off the sheet goes, and one that would lose a part
    /// refuses.
    fn whole_on_the_sheet(&self, after: AfterMove<Area>) -> AfterMove<Area> {
        let AfterMove::Changed {
            on_own_sheet: Some(area),
            ..
        } = after
        else {
            return after;
        };

        match self.on_the_sheet(area) {
            Some(left) if left != area => AfterMove::Refused(MoveRefusal::Torn),
            left => AfterMove::on_own_sheet(left),
        }
    }

    /// The whole rows or columns that the edit inserts.
    pub(crate) fn inserted_lines(&self, scope: &ObjectScope) -> Option<Lines> {
        if let Some(EffectOnSheet::Shift(Shift::Lines(LineShift::Insert(inserted)))) =
            self.effect_in(scope)
        {
            Some(inserted)
        } else {
            None
        }
    }

    /// Cells pasted under an object leave it where it is.
    pub(crate) fn follow_anchor(&self, scope: &ObjectScope, anchor: &Anchor) -> AfterMove<Anchor> {
        let follows_cut = |cut: Cut| {
            let source = [Axis::Row, Axis::Column].map(|axis| cut.source().lines(axis));
            anchor.follows_cut(&source)
        };

        let after = match self.effect_in(scope) {
            Some(EffectOnSheet::Shift(Shift::Lines(shift))) => {
                AfterMove::on_own_sheet(anchor.after_shift(shift))
            }
            Some(EffectOnSheet::Shift(Shift::Part(part)))
                if anchor.follows_across(part.across()) =>
            {
                AfterMove::on_own_sheet(anchor.after_shift(part.shift()))
            }
            Some(EffectOnSheet::Shift(Shift::Cut(cut))) if follows_cut(cut) => {
                AfterMove::on_own_sheet(Some(anchor.after_cut(cut)))
            }
            Some(EffectOnSheet::CutAway(cut)) if follows_cut(cut) => AfterMove::Changed {
                on_own_sheet: None,
                on_target_sheet: Some(anchor.after_cut(cut)),
            },
            Some(
                EffectOnSheet::Shift(Shift::Part(_) | Shift::Cut(_))
                | EffectOnSheet::CutAway(_)
                | EffectOnSheet::PastedOver(_)
                | EffectOnSheet::Sorted(_),
            )
            | None => AfterMove::Same,
        };

        after.unless_same(anchor)
    }

    /// Where a cell is afterwards. The next cell takes the place of one that was
    /// deleted, and a cell that was pasted over keeps its own.
    pub(crate) fn follow_cell(&self, start: &SheetCell) -> SheetCell {
        let SheetCell { sheet_id, cell } = start;
        let reference = SheetArea {
            sheet_id: sheet_id.clone(),
            area: Area::new(*cell, *cell),
        };

        if let Some(followed) = self.follow_reference(&reference) {
            return SheetCell {
                sheet_id: followed.sheet_id,
                cell: followed.area.first(),
            };
        }

        let shift = match self.effect_on(sheet_id) {
            Some(EffectOnSheet::Shift(Shift::Lines(shift))) => Some(shift),
            Some(EffectOnSheet::Shift(Shift::Part(part))) => Some(part.shift()),
            Some(
                EffectOnSheet::Shift(Shift::Cut(_))
                | EffectOnSheet::CutAway(_)
                | EffectOnSheet::PastedOver(_)
                | EffectOnSheet::Sorted(_),
            )
            | None => None,
        };

        let mut next = *cell;
        if let Some(LineShift::Remove(removed)) = shift {
            match removed.axis() {
                Axis::Row => next.row = Row::new(removed.first()).unwrap_or(next.row),
                Axis::Column => next.col = Col::new(removed.first()).unwrap_or(next.col),
            }
        }

        SheetCell {
            sheet_id: sheet_id.clone(),
            cell: next,
        }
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
                Carried::At(followed) => {
                    let left = self.on_the_sheet(followed)?;
                    Some(on(sheet_id, left))
                }
                Carried::Gone => None,
            },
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
    let LineShift::Move(moved) = shift else {
        return match Shift::Lines(shift).carry(area) {
            Carried::Same => AfterMove::Same,
            Carried::At(after) => AfterMove::on_own_sheet(Some(after)),
            Carried::Gone => AfterMove::on_own_sheet(None),
        };
    };

    let (from, lines) = (moved.from(), area.lines(moved.from().axis()));
    if from == moved.landing() {
        return AfterMove::Same;
    }

    if from.meets(lines) && !from.covers(lines) {
        return AfterMove::Refused(MoveRefusal::Torn);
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
