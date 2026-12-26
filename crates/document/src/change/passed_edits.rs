//! An edit that waits goes past changes that were accepted before it, and they go past
//! it, so that they fit the edit that waits after it.

use sheetwrite_base::{LineShift, Shift};

use super::after_earlier_lines::{objects_after, AfterEarlier, EarlierLines};
use super::earlier_move::Asker;
use super::line_order::{InsertedBy, LineOrder};
use super::{Change, MoveChange};
use crate::cell_block::builder::BlockError;
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;

#[derive(Clone, Debug)]
pub struct PassedEdit {
    /// What is left of the edit, to be made after the earlier changes. Empty when it no
    /// longer fits.
    pub left: Vec<Change>,
    /// The earlier changes, for the edits that were made after this one.
    pub earlier: Vec<Change>,
    /// Some of its cells, lines or objects are gone.
    pub is_shortened: bool,
}

impl PassedEdit {
    /// `changes` were made without knowing of `earlier`. An edit that moves cells out of
    /// their lines is made whole or not at all: half of it is nothing that anybody asked for.
    ///
    /// # Errors
    ///
    /// When there is no room for the cells that are left.
    pub fn new(
        changes: &[Change],
        earlier: Vec<Change>,
        formulas: &dyn FormulaReferences,
    ) -> Result<Self, BlockError> {
        let (passed, _) = Self::of(changes, earlier, Asker::WaitingEdit, formulas)?;
        Ok(passed)
    }

    /// Also whether the track of an earlier change is lost, as [`Passing`] says.
    fn of(
        changes: &[Change],
        earlier: Vec<Change>,
        asker: Asker,
        formulas: &dyn FormulaReferences,
    ) -> Result<(Self, bool), BlockError> {
        let must_be_whole = changes.iter().any(is_out_of_lines);
        let earlier_without_mine = must_be_whole.then(|| earlier.clone());
        let mut passing = Passing::new(earlier, asker);
        let mut left = Vec::with_capacity(changes.len());
        for change in changes {
            left.extend(passing.pass(change.clone(), formulas)?);
            if let (true, Some(before)) = (passing.is_shortened, &earlier_without_mine) {
                let mut earlier = Self::taking_back(changes);
                earlier.extend(before.iter().cloned());
                let nothing = Self {
                    left: Vec::new(),
                    earlier,
                    is_shortened: true,
                };
                return Ok((nothing, passing.has_lost_track));
            }
        }

        let passed = Self {
            left,
            earlier: passing.earlier,
            is_shortened: passing.is_shortened,
        };
        Ok((passed, passing.has_lost_track))
    }

    /// The earlier changes for the edits after one that isn't made at all.
    #[must_use]
    pub fn taking_back(changes: &[Change]) -> Vec<Change> {
        let lines = changes.iter().rev().filter_map(|change| {
            let (sheet, edit) = lines_of(change)?;
            Some(on_sheet(sheet, edit.reversed()))
        });
        lines.collect()
    }
}

/// The changes of an edit go past the earlier ones, one after the other.
pub(crate) struct Passing {
    /// For the change that goes past them next.
    pub earlier: Vec<Change>,
    /// Some cells, lines or objects of the changes so far are gone.
    pub is_shortened: bool,
    /// Where an earlier cut or push goes without the changes so far can't be told. It's in
    /// [`Self::earlier`] as it was.
    pub has_lost_track: bool,
    asker: Asker,
}

impl Passing {
    pub(crate) const fn new(earlier: Vec<Change>, asker: Asker) -> Self {
        Self {
            earlier,
            is_shortened: false,
            has_lost_track: false,
            asker,
        }
    }

    /// What is left of the change.
    pub(crate) fn pass(
        &mut self,
        change: Change,
        formulas: &dyn FormulaReferences,
    ) -> Result<Vec<Change>, BlockError> {
        let mut mine = vec![change];
        let mut earlier = Vec::with_capacity(self.earlier.len());

        for other in std::mem::take(&mut self.earlier) {
            let mut others = vec![other];
            let mut left = Vec::with_capacity(mine.len());
            for part in mine {
                let pair = one_past_all(part, others, self.asker, formulas)?;
                self.is_shortened |= pair.is_shortened;
                self.has_lost_track |= pair.has_lost_track;
                left.extend(pair.mine);
                others = pair.theirs;
            }
            mine = left;
            earlier.extend(others);
        }

        self.earlier = earlier;
        Ok(mine)
    }
}

/// Two changes that were made to the same document, each for after the other one.
struct Pair {
    mine: Vec<Change>,
    theirs: Vec<Change>,
    is_shortened: bool,
    has_lost_track: bool,
}

/// `theirs` are more than one when an earlier part of my change took them apart.
fn one_past_all(
    mine: Change,
    theirs: Vec<Change>,
    asker: Asker,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    if let [only] = theirs.as_slice() {
        return both_ways(&mine, only, asker, formulas);
    }

    let (passed, has_lost_track) = PassedEdit::of(&[mine], theirs, asker, formulas)?;
    Ok(Pair {
        mine: passed.left,
        theirs: passed.earlier,
        is_shortened: passed.is_shortened,
        has_lost_track,
    })
}

fn both_ways(
    mine: &Change,
    theirs: &Change,
    asker: Asker,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    let Some((sheet, their_edit)) = lines_of(theirs) else {
        return beside_no_lines(mine, theirs, asker, formulas);
    };

    let earlier = EarlierLines {
        sheet_id: sheet,
        edit: their_edit,
        formulas,
    };
    let (left, is_shortened) = match mine.after(earlier)? {
        AfterEarlier::Left {
            changes,
            is_shortened,
        } => (changes, is_shortened),
        AfterEarlier::NoLongerFits => (Vec::new(), true),
    };

    let theirs_after = match lines_of(mine) {
        Some((my_sheet, my_edit)) if my_sheet == sheet && my_edit.axis() == their_edit.axis() => {
            let edits = lines_after_mine(my_edit, their_edit, &left);
            edits
                .ok_or(BlockError::TooLarge)?
                .into_iter()
                .map(|edit| on_sheet(sheet, edit))
                .collect()
        }
        Some(_) | None => vec![theirs.clone()],
    };

    Ok(Pair {
        mine: left,
        theirs: theirs_after,
        is_shortened,
        has_lost_track: false,
    })
}

/// `theirs` leaves the lines as they are. Formulas follow the cells that it moves.
fn beside_no_lines(
    mine: &Change,
    theirs: &Change,
    asker: Asker,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    let mut pair = Pair {
        mine: vec![mine.clone()],
        theirs: vec![theirs.clone()],
        is_shortened: false,
        has_lost_track: false,
    };
    let Change::Move(moved) = theirs else {
        return Ok(pair);
    };
    let Some(moved_cells) = moved.as_moved_cells() else {
        return Ok(pair);
    };

    match mine {
        Change::Cells(cells) => {
            let left = cells.after_move(moved, asker, formulas)?;
            pair.mine = left.changes.into_iter().map(Change::from).collect();
            pair.is_shortened = left.is_shortened;
        }
        Change::Document(changes) => {
            let (objects, is_shortened) = objects_after(&changes.objects, moved_cells, formulas);
            let after = DocumentChanges {
                tabs: changes.tabs.clone(),
                settings: changes.settings.clone(),
                objects,
            };
            pair.mine = if after.is_empty() {
                Vec::new()
            } else {
                vec![Change::Document(after)]
            };
            pair.is_shortened = is_shortened;
        }
        Change::Move(own) => {
            if let Some((sheet_id, edit)) = lines_of(mine) {
                let earlier = EarlierLines {
                    sheet_id,
                    edit,
                    formulas,
                };
                match theirs.after(earlier)? {
                    AfterEarlier::Left {
                        changes,
                        is_shortened: false,
                    } => pair.theirs = changes,
                    AfterEarlier::Left { .. } | AfterEarlier::NoLongerFits => {
                        pair.has_lost_track = true;
                    }
                }
            } else {
                let theirs_at = moved.moved_areas();
                let meets = |own: &SheetArea| {
                    let same_sheet = theirs_at.iter().filter(|at| at.sheet_id == own.sheet_id);
                    same_sheet
                        .into_iter()
                        .any(|at| at.area.intersects(own.area))
                };
                pair.has_lost_track = own.moved_areas().iter().any(meets);
            }
        }
    }
    Ok(pair)
}

/// What makes the document with only my edit into the one with theirs and then `left`,
/// also when nothing is left of mine.
fn lines_after_mine(mine: LineShift, theirs: LineShift, left: &[Change]) -> Option<Vec<LineShift>> {
    let start = LineOrder::new(mine.axis());

    let mut with_mine = start.clone();
    with_mine.edit(mine, InsertedBy::Me);

    let mut with_both = start;
    with_both.edit(theirs, InsertedBy::Other);
    for (_, edit) in left.iter().filter_map(lines_of) {
        with_both.edit(edit, InsertedBy::Me);
    }

    with_mine.edits_to(&with_both)
}

const fn is_out_of_lines(change: &Change) -> bool {
    matches!(change, Change::Move(moved) if moves_cells_out_of_lines(moved))
}

/// A sort, a cut, or cells that are pushed aside.
pub(crate) const fn moves_cells_out_of_lines(moved: &MoveChange) -> bool {
    match moved {
        MoveChange::Permute(_)
        | MoveChange::CutToSheet { .. }
        | MoveChange::Shift {
            shift: Shift::Cut(_) | Shift::Part(_),
            ..
        } => true,
        MoveChange::Shift {
            shift: Shift::Lines(_),
            ..
        } => false,
    }
}

pub(crate) const fn lines_of(change: &Change) -> Option<(&SheetId, LineShift)> {
    if let Change::Move(MoveChange::Shift {
        sheet,
        shift: Shift::Lines(edit),
    }) = change
    {
        Some((sheet, *edit))
    } else {
        None
    }
}

fn on_sheet(sheet: &SheetId, edit: LineShift) -> Change {
    Change::Move(MoveChange::Shift {
        sheet: sheet.clone(),
        shift: Shift::Lines(edit),
    })
}
