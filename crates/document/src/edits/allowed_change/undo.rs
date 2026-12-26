//! What locks and pivots say about taking an edit back.

use sheetwrite_base::{Area, Cut, LineMove, LineShift, Lines, PartShift, Shift};

use super::moves::{refused_cut, refused_pivots, refused_shift, refused_sort};
use super::AllowedChange;
use crate::block_area::cells_of_lines;
use crate::change::{on_sheet, CellChange, Change, ChangeRefusal, MoveChange, NoRoom};
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{refused_content, refused_formats, Asked};
use crate::edits::problems::RefusedCells;
use crate::edits::target::Target;
use crate::edits::workbook::{EditedSheet, UndoableWorkbook};
use crate::ids::SheetId;
use crate::moved_cells::MadeBy;
use crate::object::change::ObjectKey;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;
use crate::undo_step::already_closed::{AlreadyClosed, Closer};

/// What an undo may change, and what stays as it is.
pub(in crate::edits) struct Undone {
    /// All or nothing when it moves cells.
    pub(in crate::edits) allowed: Vec<AllowedChange>,
    pub(in crate::edits) left_out: Vec<SheetArea>,
    /// Why something is left out. Empty when all of it is allowed.
    pub(in crate::edits) problems: Vec<Problem>,
}

impl AllowedChange {
    /// Without the cells that somebody has closed since the edit.
    pub(in crate::edits) fn undo(
        changes: &[Change],
        workbook: &impl UndoableWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Undone, ChangeRefusal> {
        let stops = UndoQuestions::of(changes).stops(workbook, asked)?;
        let is_stopped = stops.iter().any(|of_change| !of_change.is_empty());
        let left = if is_stopped && changes.iter().any(Change::moves_cells) {
            Vec::new()
        } else {
            without(changes, &stops)?
        };

        let made_by = MadeBy::Undo;
        let allowed = left.into_iter().map(|change| Self { change, made_by });
        let mut undone = Undone {
            allowed: allowed.collect(),
            left_out: Vec::new(),
            problems: Vec::new(),
        };
        for Stop { sheet_id, cells } in stops.into_iter().flatten() {
            let areas = cells.areas.iter();
            let left_out = areas.map(|&area| on_sheet(&sheet_id, area));
            undone.left_out.extend(left_out);
            undone.problems.push(cells.problem);
        }
        Ok(undone)
    }
}

/// What an undo has to ask, of each of its changes. It's made after the changes in front of
/// it, but asks about the cells where they are now.
#[derive(Debug)]
pub struct UndoQuestions(Vec<Vec<Question>>);

#[derive(Debug)]
enum Question {
    Content(SheetArea),
    Format(SheetArea),
    Shift(SheetId, Shift),
    Cut {
        source: SheetArea,
        target: SheetArea,
    },
    Sort(SheetArea),
}

struct Stop {
    sheet_id: SheetId,
    cells: RefusedCells,
}

impl UndoQuestions {
    #[must_use]
    pub fn of<'c>(changes: impl IntoIterator<Item = &'c Change>) -> Self {
        let mut earlier = EarlierLines::default();
        let questions = changes.into_iter().map(|change| {
            let asked = questions_of(change, &earlier);
            if let Change::Move(MoveChange::Shift {
                sheet,
                shift: Shift::Lines(edit),
            }) = change
            {
                earlier.0.push((sheet, *edit));
            }
            asked
        });
        Self(questions.collect())
    }

    /// Asked right after an edit, about the way back.
    #[must_use]
    pub fn already_closed(&self, workbook: &impl UndoableWorkbook) -> AlreadyClosed {
        let mut closed = AlreadyClosed::default();
        // A sheet that is missing refuses the undo by itself.
        let Ok(stops) = self.stops(workbook, &Asked::for_edit(&Permissions::default())) else {
            return closed;
        };
        for Stop { sheet_id, cells } in stops.into_iter().flatten() {
            // Nobody knows yet what a cell says that isn't loaded, and what would leave the
            // sheet is lost whenever it was written.
            let is_known =
                cells.problem.code != ProblemCode::NotLoaded && cells.closer != Closer::EndOfSheet;
            if is_known {
                closed.add(&cells.closer, &sheet_id, &cells.areas);
            }
        }
        closed
    }

    fn stops(
        &self,
        workbook: &impl UndoableWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Vec<Vec<Stop>>, ChangeRefusal> {
        let of_changes = self.0.iter().map(|questions| {
            let mut stops = Vec::new();
            for question in questions {
                question.stops(workbook, asked, &mut stops)?;
            }
            Ok(stops)
        });
        of_changes.collect()
    }
}

impl Question {
    fn stops(
        &self,
        workbook: &impl UndoableWorkbook,
        asked: &Asked<'_>,
        stops: &mut Vec<Stop>,
    ) -> Result<(), ChangeRefusal> {
        let sheet_with_id = |sheet_id: &SheetId| {
            let sheet = workbook.sheet_with_id(sheet_id);
            sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
        };
        let sheet_id = match self {
            Self::Content(cells) | Self::Format(cells) | Self::Sort(cells) => &cells.sheet_id,
            Self::Shift(sheet_id, _) => sheet_id,
            Self::Cut { source, .. } => &source.sheet_id,
        };
        let sheet: EditedSheet = sheet_with_id(sheet_id)?;
        let on_it = |area| Target {
            sheet: &sheet,
            area,
        };

        let refused = match self {
            Self::Content(cells) => {
                let target = on_it(cells.area);
                let mut refused = refused_pivots(&target, workbook, asked);
                refused.extend(refused_content(&target, workbook, asked));
                refused
            }
            Self::Format(cells) => refused_formats(&on_it(cells.area), workbook, asked, false),
            Self::Shift(_, shift) => refused_shift(&sheet, *shift, workbook, asked),
            Self::Sort(cells) => refused_sort(&on_it(cells.area), workbook, asked),
            Self::Cut { source, target } => {
                let other = sheet_with_id(&target.sheet_id)?;
                let to = Target {
                    sheet: &other,
                    area: target.area,
                };
                refused_cut(&on_it(source.area), &to, workbook, asked)
            }
        };
        stops.extend(refused.into_iter().map(|cells| Stop {
            sheet_id: sheet_id.clone(),
            cells,
        }));
        Ok(())
    }
}

/// The changes of an undo that move lines and are made before the one that asks.
#[derive(Default)]
struct EarlierLines<'c>(Vec<(&'c SheetId, LineShift)>);

impl EarlierLines<'_> {
    /// Where the cells are now, with what lies between them. `None` for cells that only come
    /// back with an earlier change: nobody can have closed them.
    ///
    /// Cuts and sorts in front leave them where they are. They ask about all of their cells
    /// themselves.
    fn place_now(&self, sheet_id: &SheetId, area: Area) -> Option<Area> {
        let own = self.0.iter().rev().filter(|(own, _)| *own == sheet_id);
        own.map(|(_, edit)| edit).try_fold(area, |place, edit| {
            let axis = edit.axis();
            let parts = edit.reversed().split(place);
            let lines = parts.map(|(_, before)| before.lines(axis));
            let lines = lines.reduce(|one, next| {
                let first = one.first().min(next.first());
                Lines::between(axis, first, one.last().max(next.last())).unwrap_or(one)
            })?;
            Some(place.with_lines(lines))
        })
    }

    fn lines_now(&self, sheet_id: &SheetId, lines: Lines) -> Option<Lines> {
        let place = self.place_now(sheet_id, cells_of_lines(lines)?)?;
        Some(place.lines(lines.axis()))
    }

    fn shift_now(&self, sheet_id: &SheetId, shift: LineShift) -> Option<LineShift> {
        let axis = shift.axis();
        let line_now = |line| {
            let now = self.lines_now(sheet_id, Lines::new(axis, line, 1)?)?;
            Some(now.first())
        };
        Some(match shift {
            LineShift::Insert(lines) => {
                let first = line_now(lines.first())?;
                LineShift::Insert(Lines::new(axis, first, lines.count())?)
            }
            LineShift::Remove(lines) => LineShift::Remove(self.lines_now(sheet_id, lines)?),
            LineShift::Move(moved) => {
                let from = self.lines_now(sheet_id, moved.from())?;
                let landing = moved.landing();
                let to = if landing.first() < moved.from().first() {
                    line_now(landing.first())?
                } else {
                    (line_now(landing.last())? + 1).checked_sub(from.count())?
                };
                LineShift::Move(LineMove::new(from, to)?)
            }
        })
    }

    fn push_now(&self, sheet_id: &SheetId, part: PartShift) -> Option<PartShift> {
        let shift = part.shift();
        let lines = match shift {
            LineShift::Insert(lines) | LineShift::Remove(lines) => lines,
            LineShift::Move(moved) => moved.from(),
        };
        let cells = cells_of_lines(lines)?.with_lines(part.across());
        let now = self.place_now(sheet_id, cells)?;
        let own = now.lines(shift.axis());
        let shift_now = match shift {
            LineShift::Insert(_) => LineShift::Insert(own),
            LineShift::Remove(_) => LineShift::Remove(own),
            LineShift::Move(_) => shift,
        };
        PartShift::new(shift_now, now.lines(shift.axis().other()))
    }
}

/// Nothing for lines and cells that aren't there yet: what brings them back is asked.
fn questions_of(change: &Change, earlier: &EarlierLines<'_>) -> Vec<Question> {
    let place_now = |cells: &SheetArea| {
        let area = earlier.place_now(&cells.sheet_id, cells.area)?;
        Some(on_sheet(&cells.sheet_id, area))
    };
    let cut_now = |source: &SheetId, target: &SheetId, cut: Cut| {
        Some(Question::Cut {
            source: place_now(&on_sheet(source, cut.source()))?,
            target: place_now(&on_sheet(target, cut.target()))?,
        })
    };

    match change {
        Change::Move(MoveChange::Shift { sheet, shift }) => {
            let question = match *shift {
                Shift::Lines(edit) => {
                    let now = earlier.shift_now(sheet, edit).map(Shift::Lines);
                    now.map(|shift| Question::Shift(sheet.clone(), shift))
                }
                Shift::Part(part) => {
                    let now = earlier.push_now(sheet, part).map(Shift::Part);
                    now.map(|shift| Question::Shift(sheet.clone(), shift))
                }
                Shift::Cut(cut) => cut_now(sheet, sheet, cut),
            };
            question.into_iter().collect()
        }
        Change::Move(MoveChange::CutToSheet {
            source,
            target,
            cut,
        }) => cut_now(source, target, *cut).into_iter().collect(),
        Change::Move(MoveChange::Permute(sort)) => {
            let areas = sort.areas().into_iter();
            let sorted = areas.map(|area| on_sheet(sort.sheet_id(), area));
            let now = sorted.filter_map(|cells| place_now(&cells));
            now.map(Question::Sort).collect()
        }
        Change::Cells(cells) => {
            let is_format = match cells {
                CellChange::FollowedFormulas { .. } => return Vec::new(),
                CellChange::Styles { .. } => true,
                CellChange::Block { .. }
                | CellChange::ScatteredCells { .. }
                | CellChange::ClearCells(_) => false,
            };
            let areas = cells.written_areas().into_iter();
            let written = areas.map(|area| on_sheet(cells.sheet_id(), area));
            let now = written.filter_map(|cells| place_now(&cells));
            now.map(|cells| {
                if is_format {
                    Question::Format(cells)
                } else {
                    Question::Content(cells)
                }
            })
            .collect()
        }
        Change::Document(_) => Vec::new(),
    }
}

/// The table remembers other keys of a sort, also when no row changes its place.
pub(in crate::edits) fn changes_table(change: &Change) -> bool {
    let Change::Document(own) = change else {
        return false;
    };
    let mut objects = own.objects.iter();
    objects.any(|(key, _)| key.object_type == ObjectType::Table)
}

/// Objects that nothing says yet what an undo has to ask for. Beside a move they belong to
/// it. Alone, a step has the marks of spills, which say what the sheet shows already, and
/// the keys that a table remembers of a sort.
pub(in crate::edits) fn has_unknown_objects(changes: &[Change]) -> bool {
    !changes.iter().any(Change::moves_cells)
        && changes.iter().any(|change| {
            let Change::Document(own) = change else {
                return false;
            };
            let is_known = |key: &ObjectKey| {
                matches!(key.object_type, ObjectType::SpillHolder | ObjectType::Table)
            };
            !own.tabs.is_empty()
                || !own.settings.is_empty()
                || !own.objects.iter().all(|(key, _)| is_known(key))
        })
}

/// `stops` has one entry for each change.
fn without(changes: &[Change], stops: &[Vec<Stop>]) -> Result<Vec<Change>, ChangeRefusal> {
    let mut left = Vec::with_capacity(changes.len());
    for (change, of_change) in changes.iter().zip(stops) {
        if of_change.is_empty() {
            left.push(change.clone());
            continue;
        }

        // A step that moves cells is stopped as a whole, before.
        let Change::Cells(cells) = change else {
            continue;
        };
        let areas = of_change.iter().flat_map(|stop| stop.cells.areas.iter());
        let rest = cells.without(&areas.copied().collect::<Vec<_>>());
        let rest = rest.map_err(|_| ChangeRefusal::NoRoom(NoRoom::Memory))?;
        left.extend(rest.changes.into_iter().map(Change::from));
    }

    Ok(left)
}
