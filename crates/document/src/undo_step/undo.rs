//! What takes an edit back.

use rustc_hash::FxHashMap;
use sheetwrite_base::Area;

use super::places_after;
use super::when_made::WhenMade;
use crate::area_index::AreaIndex;
use crate::cell_block::builder::BlockParts;
use crate::change::edit_part::{is_joined_when_equal, objects_after, EditPart, InPlaceChange};
use crate::change::CellChange;
use crate::document::DocumentChanges;
use crate::ids::SheetId;
use crate::object::change::ObjectKey;
use crate::object_type::ObjectType;
use crate::objects::cells_of_object;
use crate::record::ChangedFields;
use crate::sheet_area::SheetArea;

/// What takes one part of an edit back.
#[derive(Clone, Debug)]
pub struct UndoPart {
    pub part: EditPart,
    /// What stopped it or hid its cells already.
    pub when_made: WhenMade,
}

impl From<EditPart> for UndoPart {
    fn from(part: EditPart) -> Self {
        Self {
            part,
            when_made: WhenMade::default(),
        }
    }
}

impl UndoPart {
    /// New cells extend the rules above them. Where two are equal by then, one takes the cells
    /// of the other, which goes with it.
    fn take_joined_rules(&mut self) {
        let EditPart::Move(own) = &mut self.part else {
            return;
        };
        let moved = own.moved.clone();
        let Some(behind) = own.objects_behind().filter(|_| moved.inserts_cells()) else {
            return;
        };
        for key in self
            .when_made
            .taken
            .iter()
            .filter(|key| is_joined_when_equal(key))
        {
            let Some(Some(rule)) = self.when_made.objects.get(key) else {
                continue;
            };
            let alike =
                objects_after(behind).filter(|(own, _)| own.is_in(&key.scope, key.object_type));
            let taken: Vec<Area> = alike
                .filter_map(|(own, rule)| Some(cells_of_object(&own, rule?)))
                .flatten()
                .map(|cells| cells.area)
                .collect();
            let cells = places_after(&[&moved], cells_of_object(key, rule));
            if cells
                .iter()
                .all(|own| own.area.without_all(&taken).is_empty())
            {
                behind.objects.insert(key.clone(), None);
            }
        }
    }
}

/// What an edit changed, for a host that takes over only the content of cells.
#[derive(Clone, Debug, Default)]
pub struct ChangedCells {
    /// Where the edit wrote or cleared content. Some of the cells can hold the same as before.
    pub areas: Vec<SheetArea>,
    /// Whether formats, the places of cells, settings or objects changed as well.
    pub has_more: bool,
}

impl ChangedCells {
    fn take_in(&mut self, change: &InPlaceChange) {
        match change {
            InPlaceChange::Cells(CellChange::Styles { .. }) => self.has_more = true,
            InPlaceChange::Cells(cells) => {
                self.has_more |= cells.has_styles();
                let areas = cells.written_areas().into_iter();
                self.areas.extend(areas.map(|area| SheetArea {
                    sheet_id: cells.sheet_id().clone(),
                    area,
                }));
            }
            InPlaceChange::Objects(changes) | InPlaceChange::FollowedObjects(changes) => {
                self.has_more |= !is_marks_of_spills(changes);
            }
        }
    }
}

/// Where the areas of one sheet were written last, as places in the list of writes.
struct LastWrites {
    places: FxHashMap<Area, usize>,
    index: AreaIndex,
}

impl From<FxHashMap<Area, usize>> for LastWrites {
    fn from(places: FxHashMap<Area, usize>) -> Self {
        let index = places.keys().copied().collect();
        Self { places, index }
    }
}

impl LastWrites {
    /// The areas near these cells that were written after `place`. One question for all of the
    /// cells: a clear has many places, and the same area can meet each of them.
    fn after(&self, place: usize, cells: &CellChange) -> Vec<Area> {
        let around = cells.written_areas().into_iter().reduce(Area::around);
        let met = around.into_iter().flat_map(|area| self.index.meeting(area));
        met.filter(|area| self.places[area] < place).collect()
    }
}

/// Of the content or of the styles, which are written apart from each other.
fn are_last_writes_there(
    last_first: &[&CellChange],
    has: fn(BlockParts) -> bool,
    is_there: &impl Fn(&CellChange) -> bool,
) -> bool {
    let writes: Vec<_> = last_first.iter().filter(|own| has(own.parts())).collect();
    let mut places: FxHashMap<&SheetId, FxHashMap<Area, usize>> = FxHashMap::default();
    for (place, cells) in writes.iter().enumerate() {
        let on_sheet = places.entry(cells.sheet_id()).or_default();
        for area in cells.written_areas() {
            on_sheet.entry(area).or_insert(place);
        }
    }
    let sheets = places.into_iter();
    let last_writes: FxHashMap<_, LastWrites> =
        sheets.map(|(sheet, own)| (sheet, own.into())).collect();

    writes.iter().enumerate().all(|(place, cells)| {
        if is_there(cells) {
            return true;
        }
        let later = last_writes[cells.sheet_id()].after(place, cells);
        let own = cells.split().into_iter().filter(|part| has(part.parts()));
        let mut rest = own.map(|part| part.without(&later));
        rest.all(|made| made.is_ok_and(|left| left.changes.iter().all(is_there)))
    })
}

/// The engine sets them by itself for a formula that waits for room.
fn is_marks_of_spills(changes: &DocumentChanges) -> bool {
    let DocumentChanges {
        tabs,
        settings,
        objects,
        patches,
    } = changes;
    let is_mark = |key: &ObjectKey| key.object_type == ObjectType::SpillHolder;
    tabs.is_empty()
        && settings.is_empty()
        && patches.is_empty()
        && objects.iter().all(|(key, _)| is_mark(key))
}

/// What takes an edit back, the last part first.
#[derive(Clone, Debug, Default)]
pub struct Undo {
    parts: Vec<UndoPart>,
    /// Every new edit asks it of all steps.
    byte_length: usize,
    /// Formulas that only followed a move. Every write by others asks it of all steps.
    has_repairs: bool,
}

impl Undo {
    #[must_use]
    pub fn new(parts: Vec<UndoPart>) -> Self {
        let mut undo = Self {
            parts,
            byte_length: 0,
            has_repairs: false,
        };
        undo.count_bytes();
        undo
    }

    #[must_use]
    pub fn parts(&self) -> &[UndoPart] {
        &self.parts
    }

    pub(crate) fn into_parts(self) -> Vec<UndoPart> {
        self.parts
    }

    /// For a redo.
    pub(super) fn leave_out_what_its_moves_do(&mut self) {
        for own in &mut self.parts {
            own.when_made.taken = own.part.leave_out_what_its_move_does();
            own.take_joined_rules();
        }
        self.count_bytes();
    }

    /// Whether every cell ends as it is now: only its last write counts. `is_there` says it of
    /// one write. A move or an object counts as a change.
    #[must_use]
    pub fn changes_nothing(&self, is_there: impl Fn(&CellChange) -> bool) -> bool {
        if self.parts.iter().any(|own| own.part.moves_cells()) {
            return false;
        }

        let parts = self.parts.iter().rev();
        let changes = parts.flat_map(|own| own.part.in_place().rev());
        let last_first: Option<Vec<_>> = changes.map(InPlaceChange::as_cells).collect();
        last_first.is_some_and(|changes| {
            let mut kinds = [BlockParts::has_content, BlockParts::has_styles].into_iter();
            kinds.all(|has| are_last_writes_there(&changes, has, &is_there))
        })
    }

    /// Those of the edit that this takes back.
    #[must_use]
    pub fn changed_cells(&self) -> ChangedCells {
        let mut edited = ChangedCells::default();
        for own in &self.parts {
            edited.has_more |= own.part.moves_cells();
            for change in own.part.in_place() {
                edited.take_in(change);
            }
        }

        edited
    }

    pub(crate) const fn has_repairs(&self) -> bool {
        self.has_repairs
    }

    /// About the memory that it takes.
    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.byte_length
    }

    /// Somebody else has changed this object since, or only the `fields`. Returns whether the
    /// undo changes them, too.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey, fields: Option<&ChangedFields>) -> bool {
        let mut is_in_it = false;
        for own in &mut self.parts {
            is_in_it |= own.part.leave_out(key, fields);
        }
        self.parts.retain(|own| !own.part.is_empty());
        self.count_bytes();
        is_in_it
    }

    fn count_bytes(&mut self) {
        let parts = self.parts.iter();
        self.byte_length = parts
            .map(|own| own.part.byte_length() + own.when_made.byte_length())
            .sum();
        let mut moves = self.parts.iter().filter(|own| own.part.moves_cells());
        self.has_repairs = moves.any(|own| own.part.in_place().any(InPlaceChange::is_repair));
    }
}

#[cfg(test)]
mod tests;
