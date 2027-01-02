//! An edit that waits goes past changes that were accepted before it, and they go past
//! it, so that they fit the edit that waits after it.

use std::borrow::Cow;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{CellPos, Col, LineShift, Row, Shift};

use super::after_earlier_lines::{objects_after, AfterEarlier, EarlierLines};
use super::earlier_move::formula_taken_along;
use super::line_gap::LineGap;
use super::line_order::{InsertedBy, LineOrder};
use super::row_sort::RowSort;
use super::{BlockCells, CellChange, Change, MoveChange, ScatteredCells};
use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockSize, CellOffset};
use crate::formula::FormulaReferences;
use crate::ids::SheetId;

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
        let (left, passing) = Self::pass_all(changes, Passing::new(earlier), formulas)?;
        Ok(Self {
            left,
            earlier: passing.earlier,
            is_shortened: passing.is_shortened,
        })
    }

    /// What is left of the changes, and what they went past.
    fn pass_all(
        changes: &[Change],
        mut passing: Passing,
        formulas: &dyn FormulaReferences,
    ) -> Result<(Vec<Change>, Passing), BlockError> {
        let must_be_whole = changes.iter().any(is_out_of_lines);
        let earlier_without_mine = must_be_whole.then(|| passing.earlier.clone());
        let mut left = Vec::with_capacity(changes.len());
        for change in changes {
            left.extend(passing.pass(change.clone(), formulas)?);
            if let (true, Some(before)) = (passing.is_shortened, &earlier_without_mine) {
                passing.earlier = Self::taking_back(changes);
                passing.earlier.extend(before.iter().cloned());
                return Ok((Vec::new(), passing));
            }
        }
        Ok((left, passing))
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
    /// Lines that one of the changes moves together have others between them now.
    pub is_parted: bool,
    /// Of the lines that the next change inserts.
    pub gap: LineGap,
}

impl Passing {
    pub(crate) fn new(earlier: Vec<Change>) -> Self {
        Self {
            earlier,
            is_shortened: false,
            has_lost_track: false,
            is_parted: false,
            gap: LineGap::default(),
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
                let pair = one_past_all(part, others, &mut self.gap, formulas)?;
                self.is_shortened |= pair.is_shortened;
                self.has_lost_track |= pair.has_lost_track;
                self.is_parted |= pair.is_parted;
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
    is_parted: bool,
}

/// `theirs` are more than one when an earlier part of my change took them apart.
fn one_past_all(
    mine: Change,
    theirs: Vec<Change>,
    gap: &mut LineGap,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    if let [only] = theirs.as_slice() {
        return both_ways(&mine, only, gap, formulas);
    }

    let mut before = Passing::new(theirs);
    before.gap = std::mem::take(gap);
    let (left, passing) = PassedEdit::pass_all(&[mine], before, formulas)?;
    *gap = passing.gap;
    Ok(Pair {
        mine: left,
        theirs: passing.earlier,
        is_shortened: passing.is_shortened,
        has_lost_track: passing.has_lost_track,
        is_parted: passing.is_parted,
    })
}

fn both_ways(
    mine: &Change,
    theirs: &Change,
    gap: &mut LineGap,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    let Some((sheet, their_edit)) = lines_of(theirs) else {
        return beside_no_lines(mine, theirs, formulas);
    };

    let earlier = EarlierLines {
        sheet_id: sheet,
        edit: their_edit,
        formulas,
    };
    let after = match lines_of(mine) {
        Some((my_sheet, LineShift::Insert(lines)))
            if my_sheet == sheet && lines.axis() == their_edit.axis() =>
        {
            let place = gap.place_after(lines.first(), their_edit);
            earlier.insert_at(lines, place.or_else(|| earlier.start_after(lines.first())))
        }
        Some(_) | None => mine.after(earlier)?,
    };
    let is_parted = matches!(after, AfterEarlier::Parted);
    let (left, is_shortened) = match after {
        AfterEarlier::Left {
            changes,
            is_shortened,
        } => (changes, is_shortened),
        AfterEarlier::NoLongerFits | AfterEarlier::Parted => (Vec::new(), true),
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
        is_parted,
    })
}

/// `theirs` leaves the lines as they are. Formulas follow the cells that it moves.
fn beside_no_lines(
    mine: &Change,
    theirs: &Change,
    formulas: &dyn FormulaReferences,
) -> Result<Pair, BlockError> {
    let mut pair = Pair {
        mine: vec![mine.clone()],
        theirs: vec![theirs.clone()],
        is_shortened: false,
        has_lost_track: false,
        is_parted: false,
    };
    let Change::Move(moved) = theirs else {
        return Ok(pair);
    };
    if let Change::Cells(CellChange::FollowedFormulas { sheet, cells }) = mine {
        pair.mine = repairs_after(sheet, cells, moved, formulas)?;
        return Ok(pair);
    }
    let Some(moved_cells) = moved.as_moved_cells() else {
        let Change::Move(own) = mine else {
            return Ok(pair);
        };
        match lines_of(mine) {
            Some(lines) => pass_my_lines(&mut pair, lines, theirs, formulas)?,
            None => pair.has_lost_track = meets(own, moved),
        }
        return Ok(pair);
    };

    match mine {
        Change::Cells(cells) => {
            let left = cells.after_move(&moved_cells, formulas)?;
            pair.mine = left.changes.into_iter().map(Change::from).collect();
            pair.is_shortened = left.is_shortened;
        }
        Change::Document(changes) => {
            let (after, is_shortened) = objects_after(changes, moved_cells, formulas);
            pair.mine = if after.is_empty() {
                Vec::new()
            } else {
                vec![Change::Document(after)]
            };
            pair.is_shortened = is_shortened;
        }
        Change::Move(own) => {
            if let Some(lines) = lines_of(mine) {
                pass_my_lines(&mut pair, lines, theirs, formulas)?;
            } else {
                pair.has_lost_track = meets(own, moved);
            }
        }
    }
    Ok(pair)
}

/// What their cut, push or sort is after my lines have come or gone.
fn pass_my_lines(
    pair: &mut Pair,
    (sheet_id, edit): (&SheetId, LineShift),
    theirs: &Change,
    formulas: &dyn FormulaReferences,
) -> Result<(), BlockError> {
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
        AfterEarlier::Left { .. } | AfterEarlier::NoLongerFits | AfterEarlier::Parted => {
            pair.has_lost_track = true;
        }
    }
    Ok(())
}

fn meets(mine: &MoveChange, theirs: &MoveChange) -> bool {
    let theirs_at = theirs.moved_areas();
    mine.moved_areas().iter().any(|own| {
        let mut same_sheet = theirs_at.iter().filter(|at| at.sheet_id == own.sheet_id);
        same_sheet.any(|at| at.area.intersects(own.area))
    })
}

/// Cells that come back with lines of mine, where somebody has sorted the rows around them
/// meanwhile: each goes to where its row is now. `None` when the sort reaches none of them.
pub(crate) fn brought_back_after(
    change: &CellChange,
    sort: &RowSort,
    formulas: &dyn FormulaReferences,
) -> Result<Option<Vec<CellChange>>, BlockError> {
    let sorted = sort.areas();
    let mut written = change.written_areas().into_iter();
    let is_met = written.any(|own| sorted.iter().any(|area| area.intersects(own)));
    if !is_met || change.sheet_id() != sort.sheet_id() {
        return Ok(None);
    }

    let (sheet, scattered) = match change {
        CellChange::Block { sheet, cells } => (sheet, Cow::Owned(one_by_one(cells)?)),
        CellChange::ScatteredCells { sheet, cells } => (sheet, Cow::Borrowed(cells)),
        // Those follow by themselves, and the others bring nothing back.
        CellChange::FollowedFormulas { .. }
        | CellChange::ClearCells(_)
        | CellChange::Styles { .. } => return Ok(None),
    };
    let moved = MoveChange::Permute(sort.clone());
    let after = scattered_after(sheet, &scattered, &moved, formulas)?.into_iter();
    let changes = after.map(|(sheet, cells)| CellChange::ScatteredCells { sheet, cells });
    Ok(Some(changes.collect()))
}

/// Down one column after the other. A sort can take each row to another place, so an area
/// doesn't stay one.
fn one_by_one(cells: &BlockCells) -> Result<ScatteredCells, BlockError> {
    let size = cells.block().size();
    let columns = 0..size.columns.get();
    let offsets: Vec<_> = columns
        .flat_map(|column| (0..size.rows.get()).map(move |row| CellOffset { row, column }))
        .collect();
    let first = cells.area().first();
    let place_of = |own: &CellOffset| {
        Some(CellPos {
            row: Row::new(first.row.index() + own.row)?,
            col: Col::new(first.col.index() + own.column)?,
        })
    };
    let places = offsets.iter().map(place_of).collect::<Option<Vec<_>>>();
    let count = u32_from_usize(offsets.len());
    let in_one_column = BlockSize::new(count, 1).ok_or(BlockError::TooLarge)?;
    let mut same = |_: usize, text: &str| text.to_owned();
    let block = cells.block().selected(in_one_column, &offsets, &mut same)?;
    places
        .and_then(|own| ScatteredCells::new(own, block))
        .ok_or(BlockError::OutsideBlock)
}

/// Formulas that only followed my move go along with their cells when somebody moves those.
fn repairs_after(
    sheet: &SheetId,
    cells: &ScatteredCells,
    moved: &MoveChange,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<Change>, BlockError> {
    let after = scattered_after(sheet, cells, moved, formulas)?.into_iter();
    let changes = after.map(|(sheet, cells)| CellChange::FollowedFormulas { sheet, cells }.into());
    Ok(changes.collect())
}

/// The cells where the move takes them: on the same sheet, and where a cut goes to another one.
fn scattered_after(
    sheet: &SheetId,
    cells: &ScatteredCells,
    moved: &MoveChange,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<(SheetId, ScatteredCells)>, BlockError> {
    let mut by_sheet: Vec<(SheetId, Vec<MovedCell>)> = Vec::new();
    let after = moved.cells_after(sheet, cells.places());
    for (row, (&from, after)) in (0..).zip(cells.places().iter().zip(after)) {
        let Some((on, to)) = after else {
            continue;
        };
        let own = MovedCell { row, from, to };
        match by_sheet.iter_mut().find(|(other, _)| *other == on) {
            Some((_, others)) => others.push(own),
            None => by_sheet.push((on, vec![own])),
        }
    }

    let moved_cells = moved.as_moved_cells();
    let changes = by_sheet.into_iter().map(|(on, all)| {
        let count = u32_from_usize(all.len());
        let size = BlockSize::new(count, 1).ok_or(BlockError::TooLarge)?;
        let in_column = |own: &MovedCell| CellOffset {
            row: own.row,
            column: 0,
        };
        let offsets: Vec<_> = all.iter().map(in_column).collect();
        let mut text_after = |number: usize, text: &str| {
            let MovedCell { from, to, .. } = all[number];
            match &moved_cells {
                Some(own) => formula_taken_along(own, text, [sheet, &on], formulas),
                None if from == to => text.to_owned(),
                None => formulas.sorted_formula(text, from.row, to.row),
            }
        };
        let block = cells.block().selected(size, &offsets, &mut text_after)?;
        let places = all.iter().map(|own| own.to).collect();
        let left = ScatteredCells::new(places, block).ok_or(BlockError::OutsideBlock)?;
        Ok((on, left))
    });
    changes.collect()
}

/// A cell in row `row` of its block.
struct MovedCell {
    row: u32,
    from: CellPos,
    to: CellPos,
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
