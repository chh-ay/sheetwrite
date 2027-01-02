//! Where others wrote, as the steps keep it. Steps with the same marks share them: a large
//! change by somebody else would otherwise be held once for each step.

use std::rc::Rc;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, Cut, LineShift, Lines, Shift};

use crate::area_index::AreaIndex;
use crate::cell_block::builder::BlockParts;
use crate::change::row_sort::RowSort;
use crate::change::{on_sheet, MoveChange};
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::undo_steps::others_cells::OthersCells;

/// Marks with fewer areas than this are joined with the ones that come next, so that a step
/// doesn't keep one list for each letter that somebody types.
const AREAS_JOINED_MAX: usize = 1_000;

/// A sort can scatter one large mark over as many rows as it has. Above this it covers all the
/// sorted rows in its columns: an undo then leaves out more than it has to, and loses nothing.
pub(super) const SORTED_PIECES_MAX: usize = 1_000;

#[derive(Clone, Debug, Default)]
pub(super) struct Marks(Vec<Mark>);

#[derive(Clone, Debug)]
struct Mark {
    cells: Rc<OthersCells>,
    written: BlockParts,
}

/// What steps have made of the marks that they share. The next step with the same marks takes
/// it, too.
#[derive(Debug, Default)]
pub(super) struct SharedMarks {
    joined: Vec<[Rc<OthersCells>; 3]>,
    moved: Vec<MovedMarks>,
}

#[derive(Debug)]
struct MovedMarks {
    before: Rc<OthersCells>,
    sheet: SheetId,
    edit: LineShift,
    after: Rc<OthersCells>,
}

impl Marks {
    pub(super) fn add(
        &mut self,
        new: &Rc<OthersCells>,
        written: BlockParts,
        shared: &mut SharedMarks,
    ) {
        if let Some(last) = self.0.last_mut().filter(|last| last.written == written) {
            if last.cells.area_count() + new.area_count() <= AREAS_JOINED_MAX {
                last.cells = shared.join(&last.cells, new);
                return;
            }
        }
        self.0.push(Mark {
            cells: Rc::clone(new),
            written,
        });
    }

    pub(super) fn follow_lines(
        &mut self,
        sheet: &SheetId,
        edit: LineShift,
        shared: &mut SharedMarks,
    ) {
        for Mark { cells, .. } in &mut self.0 {
            if cells.sheets().any(|on| on == sheet) {
                *cells = shared.follow_lines(cells, sheet, edit);
            }
        }
        self.0.retain(|own| !own.cells.is_empty());
    }

    pub(super) fn all(&self) -> MarkedCells {
        let with = |has: fn(BlockParts) -> bool| {
            let marks = self.0.iter().filter(|own| has(own.written));
            let cells: Vec<_> = marks.map(|own| own.cells.as_ref()).collect();
            MarkedAreas::of(&cells)
        };
        MarkedCells {
            content: with(BlockParts::has_content),
            styles: with(BlockParts::has_styles),
        }
    }
}

impl SharedMarks {
    fn join(&mut self, own: &Rc<OthersCells>, new: &Rc<OthersCells>) -> Rc<OthersCells> {
        let known = self
            .joined
            .iter()
            .find(|[before, added, _]| Rc::ptr_eq(before, own) && Rc::ptr_eq(added, new));
        if let Some([.., after]) = known {
            return Rc::clone(after);
        }

        let mut both = OthersCells::clone(own);
        for SheetArea { sheet_id, area } in new.areas() {
            both.add(sheet_id, area);
        }
        let after = Rc::new(both);
        self.joined
            .push([Rc::clone(own), Rc::clone(new), Rc::clone(&after)]);
        after
    }

    fn follow_lines(
        &mut self,
        own: &Rc<OthersCells>,
        sheet: &SheetId,
        edit: LineShift,
    ) -> Rc<OthersCells> {
        let known = self.moved.iter().find(|moved| {
            Rc::ptr_eq(&moved.before, own) && moved.sheet == *sheet && moved.edit == edit
        });
        if let Some(same) = known {
            return Rc::clone(&same.after);
        }

        let mut moved = OthersCells::clone(own);
        moved.follow_lines(sheet, &[edit]);
        let after = Rc::new(moved);
        self.moved.push(MovedMarks {
            before: Rc::clone(own),
            sheet: sheet.clone(),
            edit,
            after: Rc::clone(&after),
        });
        after
    }
}

/// The marks of one state of the workbook, to look cells up in.
#[derive(Debug, Default)]
pub(super) struct MarkedCells {
    pub(super) content: MarkedAreas,
    pub(super) styles: MarkedAreas,
}

impl MarkedCells {
    /// The marks after a move.
    pub(super) fn after(&self, moved: &MoveChange) -> Self {
        Self {
            content: self.content.after(moved),
            styles: self.styles.after(moved),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct MarkedAreas(Vec<(SheetId, AreaIndex)>);

impl MarkedAreas {
    pub(super) fn of(marks: &[&OthersCells]) -> Self {
        let mut sheets: Vec<&SheetId> = Vec::new();
        for sheet in marks.iter().flat_map(|own| own.sheets()) {
            if !sheets.contains(&sheet) {
                sheets.push(sheet);
            }
        }
        let on_sheets = sheets.into_iter().map(|sheet| {
            let areas = marks.iter().flat_map(|own| own.on_sheet(sheet));
            (sheet.clone(), areas.collect())
        });
        Self(on_sheets.collect())
    }

    /// The marked cells among these.
    pub(super) fn among<'m>(&'m self, cells: &'m SheetArea) -> impl Iterator<Item = Area> + 'm {
        let on_it = self.0.iter().find(|(sheet, _)| *sheet == cells.sheet_id);
        let met = on_it
            .into_iter()
            .flat_map(|(_, own)| own.meeting(cells.area));
        met.filter_map(|area| area.intersection(cells.area))
    }

    pub(super) fn has_any_in(&self, sheet: &SheetId, area: Area) -> bool {
        let on_it = self.0.iter().find(|(own, _)| own == sheet);
        on_it.is_some_and(|(_, own)| own.meeting(area).next().is_some())
    }

    pub(super) fn after(&self, moved: &MoveChange) -> Self {
        Self::of(&[&cells_after(moved, self.areas())])
    }

    pub(super) fn areas(&self) -> impl Iterator<Item = SheetArea> + '_ {
        self.0
            .iter()
            .flat_map(|(sheet, areas)| areas.all().map(move |area| on_sheet(sheet, area)))
    }
}

/// Where marked cells are after the move. Exact, except where no cell can be named: each such
/// case says so.
pub(super) fn cells_after(
    moved: &MoveChange,
    marks: impl IntoIterator<Item = SheetArea>,
) -> OthersCells {
    follow(moved, marks, SORTED_PIECES_MAX)
}

/// [`cells_after`], exact also for a sort of many rows.
pub(super) fn each_cell_after(
    moved: &MoveChange,
    cells: impl IntoIterator<Item = SheetArea>,
) -> OthersCells {
    follow(moved, cells, usize::MAX)
}

fn follow(
    moved: &MoveChange,
    marks: impl IntoIterator<Item = SheetArea>,
    sorted_pieces_max: usize,
) -> OthersCells {
    let mut after = OthersCells::default();
    match moved {
        MoveChange::Shift {
            sheet,
            shift: shift @ (Shift::Lines(_) | Shift::Part(_)),
        } => {
            for SheetArea { sheet_id, area } in marks {
                if sheet_id != *sheet {
                    after.add(sheet_id, area);
                    continue;
                }
                for place in shift.cells_after(area) {
                    after.add(sheet_id.clone(), place);
                }
            }
        }
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => follow_cut(*cut, sheet, sheet, marks, &mut after),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => follow_cut(*cut, source, target, marks, &mut after),
        MoveChange::Permute(sort) => follow_sort(sort, marks, sorted_pieces_max, &mut after),
    }
    after
}

fn follow_cut(
    cut: Cut,
    source: &SheetId,
    target: &SheetId,
    marks: impl IntoIterator<Item = SheetArea>,
    after: &mut OthersCells,
) {
    for SheetArea { sheet_id, area } in marks {
        let stays = if sheet_id == *source {
            if let Some(moved) = cut.moved_part(area) {
                after.add(target.clone(), moved);
            }
            area.without(cut.source())
        } else {
            vec![area]
        };

        // The cut needs these cells, which somebody wrote after they had become blank. It
        // isn't made then, so all of its cells stay as they are.
        if sheet_id == *target && stays.iter().any(|rest| rest.intersects(cut.target())) {
            after.add(source.clone(), cut.source());
            after.add(target.clone(), cut.target());
        }

        for rest in stays {
            after.add(sheet_id.clone(), rest);
        }
    }
}

fn follow_sort(
    sort: &RowSort,
    marks: impl IntoIterator<Item = SheetArea>,
    pieces_max: usize,
    after: &mut OthersCells,
) {
    let back = sort.order().reversed();
    let sorted = sort.areas();

    for SheetArea { sheet_id, area } in marks {
        if sheet_id != *sort.sheet_id() {
            after.add(sheet_id, area);
            continue;
        }

        let moved = sorted.iter().filter_map(|part| part.intersection(area));
        let new_places =
            moved.flat_map(|own| places_in_order(own, sort, back.as_slice(), pieces_max));
        for place in area.without_all(&sorted).into_iter().chain(new_places) {
            after.add(sheet_id.clone(), place);
        }
    }
}

/// Where the rows of `own` are after the sort, whose rows go to `new_places`.
fn places_in_order(own: Area, sort: &RowSort, new_places: &[u32], pieces_max: usize) -> Vec<Area> {
    let first_row = sort.rows().first();
    let rows = own.lines(Axis::Row);
    let start = usize_from_u32(rows.first() - first_row);
    let mut places = new_places[start..start + usize_from_u32(rows.count())].to_vec();
    places.sort_unstable();

    let runs = places.chunk_by(|&row, &next| row + 1 == next);
    if runs.clone().count() > pieces_max {
        return vec![own.with_lines(sort.rows())];
    }
    let pieces = runs.filter_map(|run| {
        let (first, last) = (run.first()?, run.last()?);
        let lines = Lines::between(Axis::Row, first_row + first, first_row + last)?;
        Some(own.with_lines(lines))
    });
    pieces.collect()
}
