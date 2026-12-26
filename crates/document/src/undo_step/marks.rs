//! Where others wrote, as the steps keep it. Steps with the same marks share them: a large
//! change by somebody else would otherwise be held once for each step.

use std::rc::Rc;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, Cut, LineShift, Lines, Shift};

use crate::area_index::AreaIndex;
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
pub(super) struct Marks(Vec<Rc<OthersCells>>);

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
    pub(super) fn add(&mut self, new: &Rc<OthersCells>, shared: &mut SharedMarks) {
        if let Some(last) = self.0.last_mut() {
            if last.area_count() + new.area_count() <= AREAS_JOINED_MAX {
                *last = shared.join(last, new);
                return;
            }
        }
        self.0.push(Rc::clone(new));
    }

    pub(super) fn follow_lines(
        &mut self,
        sheet: &SheetId,
        edit: LineShift,
        shared: &mut SharedMarks,
    ) {
        for own in &mut self.0 {
            if own.sheets().any(|on| on == sheet) {
                *own = shared.follow_lines(own, sheet, edit);
            }
        }
        self.0.retain(|own| !own.is_empty());
    }

    pub(super) fn all(&self) -> MarkedCells {
        MarkedCells::of(self.0.iter().map(Rc::as_ref))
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
        let known = self.moved.iter().find(|known| {
            Rc::ptr_eq(&known.before, own) && known.sheet == *sheet && known.edit == edit
        });
        if let Some(known) = known {
            return Rc::clone(&known.after);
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
pub(super) struct MarkedCells(Vec<(SheetId, AreaIndex)>);

impl MarkedCells {
    fn of<'m>(marks: impl IntoIterator<Item = &'m OthersCells>) -> Self {
        let mut on_sheets: Vec<(SheetId, Vec<Area>)> = Vec::new();
        for own in marks {
            for sheet in own.sheets() {
                let areas = own.on_sheet(sheet);
                match on_sheets.iter_mut().find(|(known, _)| known == sheet) {
                    Some((_, known)) => known.extend(areas),
                    None => on_sheets.push((sheet.clone(), areas.collect())),
                }
            }
        }
        let on_sheets = on_sheets.into_iter();
        Self(
            on_sheets
                .map(|(sheet, areas)| (sheet, areas.into_iter().collect()))
                .collect(),
        )
    }

    /// The marked cells among these.
    pub(super) fn among<'m>(&'m self, cells: &'m SheetArea) -> impl Iterator<Item = Area> + 'm {
        let on_it = self.0.iter().find(|(sheet, _)| *sheet == cells.sheet_id);
        let met = on_it
            .into_iter()
            .flat_map(|(_, own)| own.meeting(cells.area));
        met.filter_map(|area| area.intersection(cells.area))
    }

    /// The marks after a move.
    pub(super) fn after(&self, moved: &MoveChange) -> Self {
        Self::of([&places_after(moved, self.areas())])
    }

    fn areas(&self) -> impl Iterator<Item = SheetArea> + '_ {
        self.0.iter().flat_map(|(sheet, areas)| {
            let areas = areas.all();
            areas.map(move |area| on_sheet(sheet, area))
        })
    }
}

/// Where marked cells are after the move. Exact, except where no cell can be named: each such
/// case says so.
pub(super) fn places_after(
    moved: &MoveChange,
    marks: impl IntoIterator<Item = SheetArea>,
) -> OthersCells {
    let mut after = OthersCells::default();
    match moved {
        MoveChange::Shift {
            sheet,
            shift: shift @ (Shift::Lines(_) | Shift::Part(_)),
        } => {
            for SheetArea { sheet_id, area } in marks {
                if sheet_id == *sheet {
                    for piece in shift.pieces(area) {
                        after.add(sheet_id.clone(), piece);
                    }
                } else {
                    after.add(sheet_id, area);
                }
            }
        }
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => follow_cut([sheet; 2], *cut, marks, &mut after),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => follow_cut([source, target], *cut, marks, &mut after),
        MoveChange::Permute(sort) => follow_sort(sort, marks, &mut after),
    }
    after
}

fn follow_cut(
    [source, target]: [&SheetId; 2],
    cut: Cut,
    marks: impl IntoIterator<Item = SheetArea>,
    after: &mut OthersCells,
) {
    for SheetArea { sheet_id, area } in marks {
        let mut stays = vec![area];
        if sheet_id == *source {
            after_part(after, target, cut.moved_part(area));
            stays = area.without(cut.source());
        }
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

fn after_part(after: &mut OthersCells, sheet: &SheetId, part: Option<Area>) {
    if let Some(area) = part {
        after.add(sheet.clone(), area);
    }
}

fn follow_sort(
    sort: &RowSort,
    marks: impl IntoIterator<Item = SheetArea>,
    after: &mut OthersCells,
) {
    let back = sort.order().reversed();
    let new_places = back.as_slice();
    let first_row = sort.rows().first();
    let sorted = sort.areas();

    for SheetArea { sheet_id, area } in marks {
        if sheet_id != *sort.sheet_id() {
            after.add(sheet_id, area);
            continue;
        }

        for rest in area.without_all(&sorted) {
            after.add(sheet_id.clone(), rest);
        }
        for own in sorted.iter().filter_map(|part| part.intersection(area)) {
            let rows = own.lines(Axis::Row);
            let start = usize_from_u32(rows.first() - first_row);
            let mut places = new_places[start..start + usize_from_u32(rows.count())].to_vec();
            places.sort_unstable();
            let runs = places.chunk_by(|&row, &next| row + 1 == next);
            if runs.clone().count() > SORTED_PIECES_MAX {
                after.add(sheet_id.clone(), own.with_lines(sort.rows()));
                continue;
            }
            for run in runs {
                let first = first_row + run[0];
                let last = first_row + run[run.len() - 1];
                if let Some(lines) = Lines::between(Axis::Row, first, last) {
                    after.add(sheet_id.clone(), own.with_lines(lines));
                }
            }
        }
    }
}
