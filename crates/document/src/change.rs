pub(crate) mod after_earlier_lines;
mod left_cells;
mod line_order;
mod named_sheet;
pub(crate) mod passed_edits;
pub(crate) mod row_sort;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Cut, Shift};

use self::passed_edits::lines_of;
use self::row_sort::RowSort;
use crate::block_area::{area_of_block, cells_not_left_alone, cells_of_lines};
use crate::cell_block::CellBlock;
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::ids::SheetId;
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::shared::SharedObject;
use crate::record::FieldSet;
use crate::sheet_area::SheetArea;
use crate::sheet_settings::SettingsChange;
use crate::style_runs::StyleRuns;
use crate::workbook_settings::WorkbookChange;

/// Cells anywhere on a sheet: row `i` of a block with one column goes to place
/// `i`. An undo puts back formulas all over a sheet with it.
#[derive(Clone, Debug)]
pub struct ScatteredCells {
    places: Vec<CellPos>,
    block: Box<CellBlock>,
}

impl ScatteredCells {
    #[must_use]
    pub fn new(places: Vec<CellPos>, block: CellBlock) -> Option<Self> {
        let size = block.size();
        let has_a_place_for_each_row =
            size.columns.get() == 1 && usize_from_u32(size.rows.get()) == places.len();

        has_a_place_for_each_row.then(|| Self {
            places,
            block: Box::new(block),
        })
    }

    #[must_use]
    pub fn places(&self) -> &[CellPos] {
        &self.places
    }

    #[must_use]
    pub const fn block(&self) -> &CellBlock {
        &self.block
    }

    #[must_use]
    pub fn into_parts(self) -> (Vec<CellPos>, CellBlock) {
        (self.places, *self.block)
    }
}

/// One step on the document, applied here and sent to peers.
#[derive(Clone, Debug)]
pub enum Change {
    Shift {
        sheet: SheetId,
        shift: Shift,
    },
    CutToSheet {
        source: SheetId,
        target: SheetId,
        cut: Cut,
    },
    Permute(RowSort),
    Cells {
        sheet: SheetId,
        first: CellPos,
        block: Box<CellBlock>,
    },
    ScatteredCells {
        sheet: SheetId,
        cells: ScatteredCells,
    },
    /// Formulas whose text changes only because what they name has moved. It belongs to a
    /// move, so it asks no lock and nobody has written there.
    FollowedFormulas {
        sheet: SheetId,
        cells: ScatteredCells,
    },
    /// Empties the cells and keeps their styles.
    ClearCells(SheetArea),
    /// Gives each cell its own style and keeps the content.
    Styles {
        sheet: SheetId,
        styles: StyleRuns,
    },
    /// Tabs, settings of sheets and objects, which change together.
    Document(DocumentChanges),
    /// Objects that a move changed and that the move back doesn't restore. They belong to
    /// the move, so they ask no lock of their own.
    FollowedObjects(DocumentChanges),
}

/// The cells that a change writes, all on one sheet.
#[derive(Debug)]
pub(crate) struct WrittenCells<'c> {
    pub sheet_id: &'c SheetId,
    pub areas: Vec<Area>,
}

impl Change {
    /// Why its sheets can't take it. What a change may do with tabs and objects is asked
    /// when it's made.
    pub fn check_sheets(&self, document: &Document) -> Result<(), DocumentRefusal> {
        match self {
            Self::CutToSheet { source, target, .. } => {
                document.check_has_cells(source)?;
                document.check_has_cells(target)
            }
            Self::Shift { sheet, .. }
            | Self::Cells { sheet, .. }
            | Self::ScatteredCells { sheet, .. }
            | Self::FollowedFormulas { sheet, .. }
            | Self::Styles { sheet, .. } => document.check_has_cells(sheet),
            Self::Permute(sort) => document.check_has_cells(sort.sheet_id()),
            Self::ClearCells(cells) => document.check_has_cells(&cells.sheet_id),
            Self::Document(changes) | Self::FollowedObjects(changes) => changes
                .settings
                .iter()
                .filter(|(_, change)| change.is_about_cells())
                .try_for_each(|(sheet_id, _)| document.check_has_cells(sheet_id)),
        }
    }

    /// `None` for a change that isn't only to cells.
    pub(crate) fn written_cells(&self) -> Option<WrittenCells<'_>> {
        let (sheet_id, areas) = match self {
            Self::Cells {
                sheet,
                first,
                block,
            } => (sheet, vec![area_of_block(*first, block.size())?]),
            Self::ScatteredCells { sheet, cells } | Self::FollowedFormulas { sheet, cells } => {
                let places = cells.places().iter();
                (sheet, places.map(|&at| Area::new(at, at)).collect())
            }
            Self::ClearCells(cells) => (&cells.sheet_id, vec![cells.area]),
            Self::Styles { sheet, styles } => (sheet, vec![styles.area()]),
            Self::Shift { .. }
            | Self::CutToSheet { .. }
            | Self::Permute(_)
            | Self::Document(_)
            | Self::FollowedObjects(_) => return None,
        };
        Some(WrittenCells { sheet_id, areas })
    }

    /// Where cells have another content or place afterwards. Empty for whole lines, which
    /// take their cells along, and for what isn't cells.
    pub(crate) fn touched_areas(&self) -> Vec<SheetArea> {
        let Some(written) = self.written_cells() else {
            return self.moved_areas();
        };

        let areas = written.areas.into_iter();
        areas.map(|area| on_sheet(written.sheet_id, area)).collect()
    }

    /// Whether other cells are in the places of the sheet after the change.
    #[must_use]
    pub const fn moves_cells(&self) -> bool {
        matches!(
            self,
            Self::Shift { .. } | Self::CutToSheet { .. } | Self::Permute(_)
        )
    }

    /// What a cut, a sort or a shift of cells puts in another place.
    pub(crate) fn moved_areas(&self) -> Vec<SheetArea> {
        match self {
            Self::Shift {
                sheet,
                shift: Shift::Part(part),
            } => {
                let whole_sheet = cells_of_lines(part.across());
                let pushed = whole_sheet.and_then(|cells| cells_not_left_alone(cells, *part));
                pushed
                    .into_iter()
                    .map(|area| on_sheet(sheet, area))
                    .collect()
            }
            Self::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => vec![on_sheet(sheet, cut.source()), on_sheet(sheet, cut.target())],

            Self::CutToSheet {
                source,
                target,
                cut,
            } => vec![
                on_sheet(source, cut.source()),
                on_sheet(target, cut.target()),
            ],
            Self::Permute(sort) => {
                let areas = sort.areas().into_iter();
                areas.map(|area| on_sheet(sort.sheet_id(), area)).collect()
            }

            Self::Shift {
                shift: Shift::Lines(_),
                ..
            }
            | Self::Cells { .. }
            | Self::ScatteredCells { .. }
            | Self::FollowedFormulas { .. }
            | Self::ClearCells(_)
            | Self::Styles { .. }
            | Self::Document(_)
            | Self::FollowedObjects(_) => Vec::new(),
        }
    }

    /// Of the cells and styles. Everything else in a change is small.
    fn byte_length(&self) -> usize {
        let held = match self {
            Self::Cells { block, .. } => block.byte_length(),
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                size_of_val(cells.places()) + cells.block().byte_length()
            }
            Self::Styles { styles, .. } => size_of_val(styles.runs()),
            Self::Shift { .. }
            | Self::CutToSheet { .. }
            | Self::Permute(_)
            | Self::ClearCells(_)
            | Self::Document(_)
            | Self::FollowedObjects(_) => 0,
        };
        size_of::<Self>() + held
    }

    /// Whether cells get other places or the document beside them changes. The changes
    /// after it are written in terms of what it leaves.
    #[must_use]
    pub const fn is_structural(&self) -> bool {
        match self {
            Self::Shift { .. }
            | Self::CutToSheet { .. }
            | Self::Permute(_)
            | Self::Document(_)
            | Self::FollowedObjects(_) => true,
            Self::Cells { .. }
            | Self::ScatteredCells { .. }
            | Self::FollowedFormulas { .. }
            | Self::ClearCells(_)
            | Self::Styles { .. } => false,
        }
    }

    pub(crate) const fn document(&self) -> Option<&DocumentChanges> {
        if let Self::Document(own) | Self::FollowedObjects(own) = self {
            Some(own)
        } else {
            None
        }
    }

    const fn document_mut(&mut self) -> Option<&mut DocumentChanges> {
        if let Self::Document(own) | Self::FollowedObjects(own) = self {
            Some(own)
        } else {
            None
        }
    }

    /// The same kind of change to the document, with other content.
    pub(crate) const fn with_document(&self, changes: DocumentChanges) -> Self {
        if matches!(self, Self::FollowedObjects(_)) {
            Self::FollowedObjects(changes)
        } else {
            Self::Document(changes)
        }
    }

    /// Whether it changes cells of the sheet. Of a cut, see [`Self::cuts_between`].
    pub(crate) fn is_on(&self, sheet_id: &SheetId) -> bool {
        match self {
            Self::Shift { sheet, .. }
            | Self::Cells { sheet, .. }
            | Self::ScatteredCells { sheet, .. }
            | Self::FollowedFormulas { sheet, .. }
            | Self::Styles { sheet, .. } => sheet == sheet_id,
            Self::Permute(sort) => sort.sheet_id() == sheet_id,
            Self::ClearCells(cells) => cells.sheet_id == *sheet_id,
            Self::CutToSheet { .. } | Self::Document(_) | Self::FollowedObjects(_) => false,
        }
    }

    /// Whether it moves cells from this sheet to another one, or the other way.
    pub(crate) fn cuts_between(&self, sheet_id: &SheetId) -> bool {
        matches!(self, Self::CutToSheet { source, target, .. }
            if source == sheet_id || target == sheet_id)
    }

    /// Also for a cut inside of one sheet.
    #[must_use]
    pub fn cut_between(source: &SheetId, target: &SheetId, cut: Cut) -> Self {
        if source == target {
            Self::Shift {
                sheet: source.clone(),
                shift: Shift::Cut(cut),
            }
        } else {
            Self::CutToSheet {
                source: source.clone(),
                target: target.clone(),
                cut,
            }
        }
    }
}

/// What the store can't take in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoom {
    /// A sheet that loads from a data source keeps this many changed cells
    /// until they are saved.
    UnsavedCells {
        count_max: usize,
    },
    /// The workbook holds as many formulas as it can.
    Formulas,
    Memory,
}

/// Why changes can't be made. Then none of them is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRefusal {
    /// It can work later, when changes are saved or memory is free.
    NoRoom(NoRoom),
    /// It can work later, when the sheet is brought back.
    NoSuchSheet(SheetId),
    /// The sheet is too small now.
    OutsideSheet(SheetArea),
    /// Only the style of a cell would change whose content isn't loaded. It can work
    /// later, when the cell is loaded.
    NotLoaded(SheetArea),
    /// The document refuses it, for example a move that would tear a merge apart.
    Document(DocumentRefusal),
    /// The engine can't make this kind of change. It never works.
    NotMadeHere,
}

/// The reverse change, then objects and cells: each is written in terms of the
/// ones before it.
#[derive(Clone, Debug, Default)]
pub struct Undo {
    changes: Vec<Change>,
    /// Every new edit asks it of all steps.
    byte_length: usize,
}

impl Undo {
    #[must_use]
    pub fn new(changes: Vec<Change>) -> Self {
        let byte_length = changes.iter().map(Change::byte_length).sum();
        Self {
            changes,
            byte_length,
        }
    }

    #[must_use]
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// About the memory that it takes.
    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.byte_length
    }

    /// Somebody else has added, replaced or removed this object since.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey) {
        self.keep_objects(
            |own, _| own != key,
            |patch| (patch.key() != *key).then_some(patch),
        );
    }

    /// Somebody else has changed these fields of the object since. An object that this would
    /// remove stays, with what they changed.
    pub(crate) fn leave_out_fields(&mut self, key: &ObjectKey, fields: FieldSet) {
        self.keep_objects(
            |own, object| own != key || object.is_some(),
            |patch| {
                if patch.key() == *key {
                    patch.without_fields(fields)
                } else {
                    Some(patch)
                }
            },
        );
    }

    /// Somebody else has changed these settings of the sheet since. Returns them as they are
    /// for the steps before, on the lines from before this one, and whether something of
    /// this step is left out.
    pub(crate) fn leave_out_settings(
        &mut self,
        sheet_id: &SheetId,
        theirs: SettingsChange,
    ) -> (Option<SettingsChange>, bool) {
        let mut then = Some(theirs);
        let mut has_left_out = false;
        for change in &mut self.changes {
            let Some(others) = then.take() else {
                break;
            };
            let lines = lines_of(change).filter(|(sheet, _)| *sheet == sheet_id);
            if let Some((_, edit)) = lines {
                then = others.after_lines(edit).0;
                continue;
            }

            if let Some(own) = change.document_mut() {
                has_left_out |= own.leave_out_settings(sheet_id, &others);
            }
            then = Some(others);
        }

        self.drop_empty_changes();
        (then, has_left_out)
    }

    /// Returns whether something of this step is left out.
    pub(crate) fn leave_out_of_workbook(&mut self, theirs: &WorkbookChange) -> bool {
        let mut has_left_out = false;
        for own in self.changes.iter_mut().filter_map(Change::document_mut) {
            has_left_out |= own.leave_out_of_workbook(theirs);
        }

        self.drop_empty_changes();
        has_left_out
    }

    fn keep_objects(
        &mut self,
        keeps: impl Fn(&ObjectKey, Option<&SharedObject>) -> bool,
        rest_of: impl Fn(ObjectPatch) -> Option<ObjectPatch>,
    ) {
        for change in &mut self.changes {
            if let Change::Document(own) | Change::FollowedObjects(own) = change {
                own.objects.retain(&keeps);
                let patches = std::mem::take(&mut own.patches).into_iter();
                own.patches = patches.filter_map(&rest_of).collect();
            }
        }

        self.drop_empty_changes();
    }

    fn drop_empty_changes(&mut self) {
        self.changes.retain(|change| {
            let (Change::Document(own) | Change::FollowedObjects(own)) = change else {
                return true;
            };
            *own != DocumentChanges::default()
        });
    }

    #[must_use]
    pub fn into_changes(self) -> Vec<Change> {
        self.changes
    }
}

pub(crate) fn on_sheet(sheet: &SheetId, area: Area) -> SheetArea {
    SheetArea {
        sheet_id: sheet.clone(),
        area,
    }
}

#[cfg(test)]
mod tests;
