//! What proves that the locks were asked about a change.

mod moves;
mod undo;
mod undone_objects;

pub(super) use moves::Judged;
pub use undo::AllowedUndo;

use sheetwrite_base::{Area, CellPos, Col, Cut, Row, Shift};

use crate::cell_block::builder::BlockError;
use crate::cell_block::CellBlock;
use crate::change::{BlockCells, CellChange, Change, MoveChange};
use crate::document::without_cells::{without_cells, WithoutCells};
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{
    refused_content, refused_formats, refused_on_sheet, refused_range, Asked,
};
use crate::edits::open_cells::open_cells;
use crate::edits::problems::RefusedCells;
use crate::edits::target::Target;
use crate::edits::workbook::{CalculatedCells, EditedSheet, EditedWorkbook, ProtectedWorkbook};
use crate::formula::FormulaReferences;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::MadeBy;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;
use crate::sheet_protection::SheetAction;
use crate::style_runs::StyleRuns;

/// The new text of the formula in a cell, `None` when it stays.
pub type RespellFormula<'r> = dyn Fn(&SheetId, CellPos, &str) -> Option<String> + 'r;

/// Whoever makes changes takes nothing else, so no edit can forget to ask the locks.
#[derive(Debug)]
pub struct AllowedChange {
    change: Change,
    made_by: MadeBy,
}

impl AllowedChange {
    /// For what the server has confirmed. No lock stops it any more.
    #[must_use]
    pub const fn confirmed(change: Change) -> Self {
        Self {
            change,
            made_by: MadeBy::Peer,
        }
    }

    const fn of_this_person(change: Change) -> Self {
        Self {
            change,
            made_by: MadeBy::ThisPerson,
        }
    }

    #[must_use]
    pub const fn made_by(&self) -> MadeBy {
        self.made_by
    }

    #[must_use]
    pub const fn change(&self) -> &Change {
        &self.change
    }

    #[must_use]
    pub fn into_change(self) -> Change {
        self.change
    }

    /// With its formulas as `respell` writes them, for names that the edit changes. The
    /// cells stay the ones whose locks were asked.
    ///
    /// # Errors
    ///
    /// When there is no room for the texts.
    pub fn with_formulas(mut self, respell: &RespellFormula<'_>) -> Result<Self, BlockError> {
        if let Change::Cells(CellChange::Block { sheet, cells }) = &mut self.change {
            let first = cells.area().first();
            cells.respell_formulas(&|at, text| {
                let cell = CellPos {
                    row: Row::new(first.row.index() + at.row)?,
                    col: Col::new(first.col.index() + at.column)?,
                };
                respell(sheet, cell, text)
            })?;
        }

        Ok(self)
    }
}

/// What an edit makes of one object.
pub(super) enum EditedObject {
    New(DocumentObject),
    Changed {
        before: DocumentObject,
        patch: ObjectPatch,
    },
    Removed(DocumentObject),
}

impl EditedObject {
    pub(super) fn object_type(&self) -> ObjectType {
        match self {
            Self::New(object) | Self::Removed(object) => object.object_type(),
            Self::Changed { patch, .. } => patch.whole().object_type(),
        }
    }

    const fn before(&self) -> Option<&DocumentObject> {
        match self {
            Self::New(_) => None,
            Self::Changed { before, .. } | Self::Removed(before) => Some(before),
        }
    }

    fn after(&self) -> Option<&DocumentObject> {
        match self {
            Self::New(object) => Some(object),
            Self::Changed { patch, .. } => Some(patch.whole()),
            Self::Removed(_) => None,
        }
    }

    /// The cells that it is on before or after the edit.
    fn areas(&self) -> Vec<Area> {
        let mut areas = Vec::new();
        if let Some(object) = self.before() {
            for_each_area(object, &mut |area| areas.push(area));
        }

        let mut after = self.areas_after();
        after.retain(|area| !areas.contains(area));
        areas.append(&mut after);
        areas
    }

    fn areas_after(&self) -> Vec<Area> {
        let mut areas = Vec::new();
        if let Some(object) = self.after() {
            for_each_area(object, &mut |area| areas.push(area));
        }
        areas
    }

    /// What speaks against the edit.
    fn problems(
        &self,
        sheet: Option<&EditedSheet>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Vec<Problem> {
        let Some(locks) = locks_of(self.object_type()) else {
            return vec![Problem::new(
                ProblemCode::EditNotSupported,
                "Objects of this type can't be edited here yet.",
            )];
        };
        let refused = self.refused(locks, sheet, self.areas(), workbook, asked);
        refused.into_iter().map(|cells| cells.problem).collect()
    }

    /// Why the caller may not change it on these cells. An object of the workbook has no
    /// sheet, and nothing closes it.
    fn refused(
        &self,
        locks: LocksOfObject,
        sheet: Option<&EditedSheet>,
        areas: Vec<Area>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Vec<RefusedCells> {
        let Some(own_sheet) = sheet else {
            return Vec::new();
        };
        let forbidden = locks
            .action()
            .and_then(|action| refused_on_sheet(own_sheet, action, workbook, asked));
        if let Some(on_sheet) = forbidden {
            return vec![on_sheet];
        }

        match locks {
            LocksOfObject::ItsCells { of_cells, .. } => {
                of_cells.refused(own_sheet, areas, workbook, asked)
            }
            LocksOfObject::ItsPermission => {
                let before = self.before().into_iter();
                before
                    .filter_map(|range| refused_range(range, &own_sheet.sheet_id, workbook, asked))
                    .collect()
            }
            LocksOfObject::Sheet(_) | LocksOfObject::None => Vec::new(),
        }
    }

    fn into_changes(self, scope: ObjectScope) -> DocumentChanges {
        match self {
            Self::New(object) => ObjectChanges::of_one(&scope, object).into(),
            Self::Removed(object) => {
                let key = ObjectKey::of(&object, &scope);
                ObjectChanges::default().removing(vec![key]).into()
            }
            Self::Changed { patch, .. } => DocumentChanges {
                patches: vec![patch],
                ..DocumentChanges::default()
            },
        }
    }
}

pub(super) struct AllowedObject {
    pub(super) change: AllowedChange,
    /// The cells that the object is on after the edit, if their content may change.
    pub(super) open: Vec<OpenCells>,
}

/// What an edit of an object asks.
#[derive(Clone, Copy)]
enum LocksOfObject {
    /// One closed cell refuses it, before or after the edit. On a protected sheet, the
    /// action has to be allowed, too.
    ItsCells {
        of_cells: AskedLocks,
        action: Option<SheetAction>,
    },
    /// Its own permission, as it was before the edit.
    ItsPermission,
    /// Only whether a protected sheet allows it.
    Sheet(SheetAction),
    None,
}

impl LocksOfObject {
    const fn action(self) -> Option<SheetAction> {
        match self {
            Self::ItsCells { action, .. } => action,
            Self::Sheet(action) => Some(action),
            Self::ItsPermission | Self::None => None,
        }
    }
}

/// Which locks of its cells count.
#[derive(Clone, Copy)]
enum AskedLocks {
    Content,
    Format,
}

impl AskedLocks {
    fn refused(
        self,
        sheet: &EditedSheet,
        areas: Vec<Area>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Vec<RefusedCells> {
        let refused = areas.into_iter().flat_map(|area| {
            let cells = Target { sheet, area };
            match self {
                Self::Content => refused_content(&cells, workbook, asked),
                Self::Format => refused_formats(&cells, workbook, asked, false),
            }
        });
        refused.collect()
    }
}

/// `None` for the types that nobody has decided about yet. For a protected sheet as recorded in Excel with real keys. Clearing cells asks nothing
/// here: a link then goes with their content.
const fn locks_of(object_type: ObjectType) -> Option<LocksOfObject> {
    let (of_cells, action) = match object_type {
        ObjectType::Merge => (AskedLocks::Content, Some(SheetAction::MergeCells)),
        ObjectType::Link => (AskedLocks::Content, Some(SheetAction::InsertLinks)),
        ObjectType::ValidationRule => (AskedLocks::Content, Some(SheetAction::SetValidationRules)),
        ObjectType::ConditionalFormat => (AskedLocks::Format, None),
        ObjectType::Table => (AskedLocks::Content, Some(SheetAction::ChangeTables)),
        ObjectType::ProtectedRange => return Some(LocksOfObject::ItsPermission),
        ObjectType::Note => return Some(LocksOfObject::Sheet(SheetAction::EditObjects)),
        ObjectType::DefinedName | ObjectType::SavedQuery => return Some(LocksOfObject::None),
        ObjectType::SpillHolder
        | ObjectType::NamedView
        | ObjectType::Picture
        | ObjectType::SparklineGroup
        | ObjectType::Chart
        | ObjectType::Slicer
        | ObjectType::Timeline
        | ObjectType::DashboardItem
        | ObjectType::Relationship
        | ObjectType::Measure
        | ObjectType::CalculatedColumn
        | ObjectType::DateTable
        | ObjectType::Hierarchy
        | ObjectType::StoredTable
        | ObjectType::Pivot => return None,
    };
    Some(LocksOfObject::ItsCells { of_cells, action })
}

impl AllowedChange {
    /// `sheet` is `None` for an object of the workbook. `Err` has the reasons against it.
    pub(super) fn object(
        sheet: Option<&EditedSheet>,
        object: EditedObject,
        workbook: &dyn ProtectedWorkbook,
        given: &Permissions,
    ) -> Result<AllowedObject, Vec<Problem>> {
        let problems = object.problems(sheet, workbook, &Asked::for_edit(given));
        if !problems.is_empty() {
            return Err(problems);
        }

        let locks = locks_of(object.object_type());
        // One closed cell would have refused the object, so all of them are open.
        let open = match (locks, sheet) {
            (
                Some(LocksOfObject::ItsCells {
                    of_cells: AskedLocks::Content,
                    ..
                }),
                Some(own),
            ) => {
                let cells = |area| Target { sheet: own, area }.sheet_area(area);
                let areas = object.areas_after().into_iter();
                areas.map(|area| OpenCells(cells(area))).collect()
            }
            _ => Vec::new(),
        };

        let scope = sheet.map_or(ObjectScope::Workbook, |own| {
            ObjectScope::Sheet(own.sheet_id.clone())
        });
        let change = Change::Document(object.into_changes(scope));
        Ok(AllowedObject {
            change: Self::of_this_person(change),
            open,
        })
    }

    /// Takes the cells, all of one sheet, from an object. `None` if it isn't on them. Its other
    /// cells can be locked, because nothing changes for them.
    pub(super) fn without_cells(
        before: DocumentObject,
        taken: &[AskedCells<'_>],
        formulas: &dyn FormulaReferences,
    ) -> Result<Option<Self>, ObjectRefusal> {
        let Some(first) = taken.first() else {
            return Ok(None);
        };

        let scope = ObjectScope::Sheet(first.cells().sheet_id.clone());
        let areas: Vec<_> = taken.iter().map(|asked| asked.cells().area).collect();
        let key = ObjectKey::of(&before, &scope);
        let edited = match without_cells(&before, &areas, &key, formulas)? {
            WithoutCells::Same => None,
            WithoutCells::Gone => Some(EditedObject::Removed(before)),
            WithoutCells::Smaller(rest) => {
                ObjectPatch::between(scope.clone(), &before, rest.into())
                    .map(|patch| EditedObject::Changed { before, patch })
            }
        };

        Ok(edited.map(|object| Self::of_this_person(Change::Document(object.into_changes(scope)))))
    }
}

/// An area whose locks were asked. More of its cells can be closed, and none opened.
pub(super) struct JudgedCells {
    cells: SheetArea,
    closed: Vec<Area>,
}

impl JudgedCells {
    /// For a change of the content, with the reasons for the closed cells.
    pub(super) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> WithReasons<Self> {
        let (closed, problems) = areas_and_problems(refused_content(target, workbook, asked));
        let cells = target.sheet_area(target.area);
        (Self { cells, closed }, problems)
    }

    pub(super) fn close(&mut self, areas: impl Iterator<Item = Area>) {
        self.closed.extend(areas);
    }

    pub(super) fn open(&self) -> Vec<OpenCells> {
        let areas = open_cells(self.cells.area, &self.closed).into_iter();
        areas
            .map(|area| {
                OpenCells(SheetArea {
                    sheet_id: self.cells.sheet_id.clone(),
                    area,
                })
            })
            .collect()
    }
}

/// Cells that no lock closes, so their content may change. What reaches beyond them gives
/// no change.
pub(super) struct OpenCells(SheetArea);

impl OpenCells {
    pub(super) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(super) const fn area(&self) -> Area {
        self.0.area
    }

    /// The ones in `area`, if any.
    pub(super) fn inside(self, area: Area) -> Option<Self> {
        let SheetArea {
            sheet_id,
            area: own,
        } = self.0;
        own.intersection(area).map(|open| {
            Self(SheetArea {
                sheet_id,
                area: open,
            })
        })
    }
}

/// Cells whose format may change. On a protected sheet that says nothing about their
/// content, so it is no way to write.
pub(super) struct RestylableCells(SheetArea);

impl RestylableCells {
    /// With the reasons for the cells that keep their format.
    pub(super) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
        is_clear: bool,
    ) -> WithReasons<Vec<Self>> {
        let refused = refused_formats(target, workbook, asked, is_clear);
        let (closed, problems) = areas_and_problems(refused);
        let open = open_cells(target.area, &closed).into_iter();
        let cells = open.map(|area| Self(target.sheet_area(area)));
        (cells.collect(), problems)
    }

    pub(super) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(super) fn restyle(&self, styles: StyleRuns) -> Option<AllowedChange> {
        restyled(&self.0, styles)
    }
}

/// Cells whose locks were asked for what an edit takes from them.
#[derive(Clone, Copy)]
pub(super) enum AskedCells<'a> {
    Content(&'a OpenCells),
    Format(&'a RestylableCells),
}

impl AskedCells<'_> {
    pub(super) const fn cells(&self) -> &SheetArea {
        match self {
            Self::Content(open) => open.cells(),
            Self::Format(open) => open.cells(),
        }
    }
}

/// Open cells that no pivot fills. A value may stop a spill, as in Excel.
pub(super) struct WritableCells(OpenCells);

impl WritableCells {
    /// `Err` has the pivot.
    pub(super) fn ask(
        cells: Vec<OpenCells>,
        workbook: &dyn EditedWorkbook,
    ) -> Result<Vec<Self>, CalculatedCells> {
        not_calculated(&cells, workbook, false)?;
        Ok(cells.into_iter().map(Self).collect())
    }

    pub(super) const fn open(&self) -> &OpenCells {
        &self.0
    }

    pub(super) fn part(&self, area: Area) -> Option<Self> {
        self.0.area().covers(area).then(|| {
            Self(OpenCells(SheetArea {
                sheet_id: self.0 .0.sheet_id.clone(),
                area,
            }))
        })
    }

    /// Empties them. A spill that shows something in them gives way.
    pub(super) fn clear(self) -> AllowedChange {
        AllowedChange::of_this_person(Change::Cells(CellChange::ClearCells(self.0 .0)))
    }

    /// As a cut does, so the formulas that read the cell follow it.
    pub(super) fn move_cell(&self, from: CellPos, to: CellPos) -> Option<AllowedChange> {
        let SheetArea { sheet_id, area } = &self.0 .0;
        let cut = Cut::new(Area::new(from, from), to)
            .filter(|_| area.contains(from) && area.contains(to))?;
        Some(AllowedChange::of_this_person(Change::Move(
            MoveChange::Shift {
                sheet: sheet_id.clone(),
                shift: Shift::Cut(cut),
            },
        )))
    }

    /// The format that comes with a change of the content: that of a typed 5%, or none for
    /// cells that a merge covers. As in Excel, a protected sheet needs no permission for it.
    pub(super) fn restyle_along(&self, styles: StyleRuns) -> Option<AllowedChange> {
        restyled(&self.0 .0, styles)
    }

    /// The block has the size of the cells.
    pub(super) fn write(self, block: CellBlock) -> Option<AllowedChange> {
        let SheetArea { sheet_id, area } = self.0 .0;
        let cells = BlockCells::new(area, block)?;
        let write = CellChange::Block {
            sheet: sheet_id,
            cells,
        };
        Some(AllowedChange::of_this_person(write.into()))
    }
}

/// Open cells that no pivot fills, and no spill whose formula stays.
pub(super) struct ClearableCells(OpenCells);

impl ClearableCells {
    /// Takes all cells of a clear together: a spill can go when its formula is in any of
    /// them. `Err` has the pivot or the spill.
    pub(super) fn ask(
        cells: Vec<OpenCells>,
        workbook: &dyn EditedWorkbook,
    ) -> Result<Vec<Self>, CalculatedCells> {
        not_calculated(&cells, workbook, true)?;
        Ok(cells.into_iter().map(Self).collect())
    }

    pub(super) const fn open(&self) -> &OpenCells {
        &self.0
    }

    pub(super) fn clear(self) -> AllowedChange {
        AllowedChange::of_this_person(Change::Cells(CellChange::ClearCells(self.0 .0)))
    }
}

/// With the problems that say why the other cells stay as they are.
type WithReasons<T> = (T, Vec<Problem>);

fn areas_and_problems(refused: Vec<RefusedCells>) -> WithReasons<Vec<Area>> {
    let mut closed = Vec::new();
    let mut problems = Vec::new();
    for RefusedCells { problem, areas, .. } in refused {
        closed.extend(areas);
        problems.push(problem);
    }

    (closed, problems)
}

/// `None` when the styles reach beyond the cells.
fn restyled(cells: &SheetArea, styles: StyleRuns) -> Option<AllowedChange> {
    cells.area.covers(styles.area()).then(|| {
        AllowedChange::of_this_person(Change::Cells(CellChange::Styles {
            sheet: cells.sheet_id.clone(),
            styles,
        }))
    })
}

fn not_calculated(
    cells: &[OpenCells],
    workbook: &dyn EditedWorkbook,
    is_clear: bool,
) -> Result<(), CalculatedCells> {
    for on_sheet in cells.chunk_by(|one, next| one.0.sheet_id == next.0.sheet_id) {
        let areas: Vec<Area> = on_sheet.iter().map(OpenCells::area).collect();
        let sheet = on_sheet.first().map(|open| &open.0.sheet_id);
        let fixed = sheet.and_then(|sheet_id| workbook.fixed_cells(sheet_id, &areas, is_clear));
        if let Some(calculated) = fixed {
            return Err(calculated);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
