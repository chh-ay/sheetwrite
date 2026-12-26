//! An edit that waits goes past changes that were accepted before it, and they go past
//! it, so that they fit the edit that waits after it.

use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::after_earlier_lines::{AfterEarlier, EarlierLines};
use super::line_order::{InsertedBy, LineOrder};
use super::{Change, MoveChange};
use crate::cells::cell_block::builder::BlockError;
use crate::cells::formula::FormulaReferences;
use crate::document::ids::SheetId;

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
        let must_be_whole = changes.iter().any(is_out_of_lines);
        let earlier_without_mine = must_be_whole.then(|| earlier.clone());
        let mut passing = Passing::new(earlier);
        let mut left = Vec::with_capacity(changes.len());
        for change in changes {
            left.extend(passing.pass(change.clone(), formulas)?);
            if let (true, Some(before)) = (passing.is_shortened, &earlier_without_mine) {
                let mut earlier = Self::taking_back(changes);
                earlier.extend(before.iter().cloned());
                return Ok(Self {
                    left: Vec::new(),
                    earlier,
                    is_shortened: true,
                });
            }
        }

        Ok(Self {
            left,
            earlier: passing.earlier,
            is_shortened: passing.is_shortened,
        })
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
}

impl Passing {
    pub(crate) const fn new(earlier: Vec<Change>) -> Self {
        Self {
            earlier,
            is_shortened: false,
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
                let pair = one_past_all(part, others, formulas)?;
                self.is_shortened |= pair.is_shortened;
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
}

/// `theirs` are more than one when an earlier part of my change took them apart.
fn one_past_all(
    mine: Change,
    theirs: Vec<Change>,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    if let [only] = theirs.as_slice() {
        return both_ways(&mine, only, formulas);
    }

    let passed = PassedEdit::new(&[mine], theirs, formulas)?;
    Ok(Pair {
        mine: passed.left,
        theirs: passed.earlier,
        is_shortened: passed.is_shortened,
    })
}

fn both_ways(
    mine: &Change,
    theirs: &Change,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    // Only whole lines take a change to another place.
    let Some((sheet, their_edit)) = lines_of(theirs) else {
        return Ok(Pair {
            mine: vec![mine.clone()],
            theirs: vec![theirs.clone()],
            is_shortened: false,
        });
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
    })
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
