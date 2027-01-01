//! How things stood right after a part of an edit was made.

use sheetwrite_base::LineShift;

use super::already_closed::AlreadyClosed;
use super::marks::MarkedAreas;
use super::places_of;
use crate::change::edit_part::{EditPart, InPlaceChange};
use crate::change::on_sheet;
use crate::ids::SheetId;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object_type::ObjectType;
use crate::objects::cells_of_object;
use crate::sheet_area::SheetArea;
use crate::undo_steps::others_cells::OthersCells;

/// The undo only refuses or names what has become so since.
#[derive(Clone, Debug, Default)]
pub struct WhenMade {
    /// The cells are where they are when the turn of the part comes.
    closed: AlreadyClosed,
    /// Under a merge, among the cells that the undo puts back behind its move. Before that move
    /// they have no place, so this is where they come back.
    hidden: OthersCells,
    /// Only for a redo: objects that its move took away when the edit was made, and will again.
    pub(super) taken: Vec<ObjectKey>,
    /// Those that only follow moves, with what others have done to them since. They are where
    /// they are when the turn of the part comes.
    pub(super) objects: ObjectChanges,
}

impl WhenMade {
    /// `covered` are the cells under merges once the way back has made its move.
    pub(crate) fn new(
        closed: AlreadyClosed,
        way_back: &EditPart,
        covered: Vec<SheetArea>,
        objects: ObjectChanges,
    ) -> Self {
        let under_merges = MarkedAreas::of(&[&covered.into_iter().collect()]);
        let [_, after] = way_back.around_move();
        let coming_back = after.iter().filter_map(InPlaceChange::as_cells);
        let hidden = coming_back.flat_map(places_of).flat_map(|own| {
            let met: Vec<_> = under_merges.among(&own).collect();
            met.into_iter()
                .map(move |area| on_sheet(&own.sheet_id, area))
        });
        Self {
            closed,
            hidden: hidden.collect(),
            taken: Vec::new(),
            objects,
        }
    }

    /// Whether the object isn't any more as the undo left it, so that a redo can't know what it
    /// is to be. A table always comes back, or else its columns get new ids.
    pub(crate) fn has_changed(&self, key: &ObjectKey, now: &ObjectChanges) -> bool {
        key.object_type != ObjectType::Table && self.objects.get(key) != now.get(key)
    }

    /// Whether the edit had left the object on these cells.
    pub(crate) fn has_cells(&self, key: &ObjectKey, cells: &[SheetArea]) -> bool {
        let left = self.objects.get(key).and_then(Option::as_ref);
        left.is_some_and(|own| cells_of_object(key, own) == cells)
    }

    pub(crate) fn taken(&self) -> &[ObjectKey] {
        &self.taken
    }

    pub(crate) const fn closed(&self) -> &AlreadyClosed {
        &self.closed
    }

    pub(crate) fn without_hidden(&self, covered: Vec<SheetArea>) -> Vec<SheetArea> {
        if self.hidden.is_empty() {
            return covered;
        }
        let left = covered.into_iter().flat_map(|own| {
            let hidden: Vec<_> = self.hidden.on_sheet(&own.sheet_id).collect();
            let rest = own.area.without_all(&hidden).into_iter();
            rest.map(move |area| on_sheet(&own.sheet_id, area))
        });
        left.collect()
    }

    pub(crate) fn follow_lines(&mut self, sheet: &SheetId, edit: LineShift) {
        self.closed.follow_lines(sheet, edit);
    }

    pub(super) fn follow_lines_behind_move(&mut self, sheet: &SheetId, edit: LineShift) {
        self.hidden.follow_lines(sheet, &[edit]);
    }

    pub(crate) fn byte_length(&self) -> usize {
        let of_keys = size_of_val(self.taken.as_slice());
        let of_objects = self.objects.iter().count() * size_of::<(ObjectKey, usize)>();
        self.closed.byte_length() + self.hidden.byte_length() + of_keys + of_objects
    }
}
