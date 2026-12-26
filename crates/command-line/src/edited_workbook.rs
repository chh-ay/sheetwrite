//! What planning edits asks of a workbook file, and how the file takes the edits in.

use std::borrow::Cow;
use std::sync::LazyLock;

use sheetwrite_base::{Area, Axis, CellPos, Lines};
use sheetwrite_document::{
    AllowedChange, BlockCell, BlockSize, CalculatedCells, CellBlock, CellInput, Change,
    ChangeRefusal, CopiedCells, CopiedStyles, CopyOperation, DocumentObject, EditOptions,
    EditableWorkbook, EditedSheet, EditedWorkbook, FillRule, FinishedEdit, Follows, Font, Formula,
    FormulaReference, FormulaReferences, FrozenPanes, LockState, NewIds, NoOrder, NoTyping,
    ObjectChanges, ObjectId, ObjectKey, ObjectType, Operands, Permissions, ProtectedRange,
    ProtectedWorkbook, RowOrder, RowsToRemove, RuleAnswer, RuleValue, SettingsChange, SheetArea,
    SheetId, SheetKind, SheetName, SheetProtection, SheetVisibility, SortKeys, Style, StyleRuns,
    Tab, Table, Tabs, TriedCell, TypedCells, UndoList,
};
use sheetwrite_engine::check_formula_syntax;

use crate::formula_text::moved_formula;
use crate::workbook_file::{moved, offsets_of, ChangedCells, FileSheet, WorkbookFile};
use sheetwrite_xlsx::Visibility;

/// The file has no ids that last, so a sheet's place in the list serves as one.
const ID_START: &str = "sheet-";

fn index_of_id(id: &SheetId) -> Option<usize> {
    id.as_str().strip_prefix(ID_START)?.parse().ok()
}

impl WorkbookFile {
    fn sheet_with_id(&self, id: &SheetId) -> Option<&FileSheet> {
        self.sheets.get(index_of_id(id)?)
    }

    fn sheet_with_id_mut(&mut self, id: &SheetId) -> Option<&mut FileSheet> {
        self.sheets.get_mut(index_of_id(id)?)
    }
}

static NO_OPTIONS: LazyLock<EditOptions> = LazyLock::new(EditOptions::default);

/// For the formulas of locks and rules, of which a workbook file has none here.
struct UnreadReferences;

impl FormulaReferences for UnreadReferences {
    fn with_references(
        &self,
        formula: &str,
        _replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        formula.to_owned()
    }
}

/// Whether the areas together hold every cell of `whole`.
fn is_covered(whole: Area, areas: &[Area]) -> bool {
    let mut left = vec![whole];
    for area in areas {
        left = left
            .into_iter()
            .flat_map(|part| part.without(*area))
            .collect();
    }

    left.is_empty()
}

/// A file while a list of edits is made in memory.
pub(crate) struct FileEdits<'f>(pub(crate) &'f mut WorkbookFile);

impl ProtectedWorkbook for FileEdits<'_> {
    /// The reader doesn't give them yet; `edit` refuses a protected sheet as a whole. Without
    /// them, nothing asks for the locks below, which are closed to be safe.
    fn protected_ranges(&self, _sheet_id: &SheetId, _areas: &[Area]) -> Vec<ProtectedRange> {
        Vec::new()
    }

    /// Nothing asks it: [`FileEdits::make`] refuses every change of a sheet.
    fn locks_sheets(&self) -> bool {
        false
    }

    /// `edit` refuses a protected sheet as a whole.
    fn sheet_protection(&self, _sheet_id: &SheetId) -> Option<SheetProtection> {
        None
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        vec![area.area]
    }

    fn permissions(&self) -> &Permissions {
        &NO_OPTIONS.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        &UnreadReferences
    }

    fn names_all_it_reads(&self, _formula: &Formula) -> bool {
        false
    }

    fn is_same_across_row(&self, _formula: &Formula) -> bool {
        false
    }

    fn lock_states(
        &self,
        _sheet_id: &SheetId,
        _lock: &Formula,
        _written_at: CellPos,
        _area: Area,
    ) -> Vec<LockState> {
        // A cell without an answer counts as locked.
        Vec::new()
    }
}

impl EditedWorkbook for FileEdits<'_> {
    fn local_revision(&self) -> u32 {
        0
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        let index = self.0.sheet_indexes().index_of_name(typed_name)?;
        EditedSheet::new(
            SheetId::new(&format!("{ID_START}{index}"))?,
            self.0.sheets.get(index)?.name.clone(),
            BlockSize::new(Axis::Row.length(), Axis::Column.length())?,
        )
    }

    fn tabs(&self) -> Tabs {
        let ids = (0..).map_while(|index| SheetId::new(&format!("{ID_START}{index}")));
        let sheets = self.0.sheets.iter().zip(ids);
        Tabs::of_file(sheets.map(|(sheet, sheet_id)| Tab {
            sheet_id,
            name: SheetName::kept(&sheet.name),
            visibility: match sheet.visibility {
                Visibility::Visible => SheetVisibility::Visible,
                Visibility::Hidden => SheetVisibility::Hidden,
                Visibility::VeryHidden => SheetVisibility::VeryHidden,
            },
            kind: SheetKind::Worksheet,
            color: None,
        }))
    }

    /// Nothing gets it: [`FileEdits::make`] refuses every sheet.
    fn new_sheet_id(&self) -> SheetId {
        NewIds::new(0).next_of_sheet()
    }

    /// A file takes in no settings yet, see [`FileEdits`].
    fn frozen_panes(&self, _sheet_id: &SheetId) -> FrozenPanes {
        FrozenPanes::default()
    }

    fn plain_font(&self) -> Font {
        Font::default()
    }

    fn has_settings(&self, _sheet_id: &SheetId, _change: &SettingsChange) -> bool {
        false
    }

    /// The reader doesn't give them yet.
    fn object(&self, _key: &ObjectKey) -> Option<DocumentObject> {
        None
    }

    /// Nothing gets it: [`FileEdits::make`] refuses every object.
    fn new_object_id(&self) -> ObjectId {
        NewIds::new(0).next()
    }

    /// The reader doesn't give them yet either, and `edit` says so. Without them, nothing asks for
    /// the values below.
    fn objects_on(
        &self,
        _sheet_id: &SheetId,
        _object_type: ObjectType,
        _areas: &[Area],
    ) -> Vec<DocumentObject> {
        Vec::new()
    }

    /// Asked only for a sort, and nobody can sort here.
    fn tables(&self, _sheet_id: &SheetId, _areas: &[Area]) -> Vec<Table> {
        Vec::new()
    }

    /// There are no tables here that could keep a row.
    fn rows_to_remove(&self, _sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        RowsToRemove {
            removed: vec![rows],
            cleared: Vec::new(),
        }
    }

    fn rule_values(
        &self,
        _sheet_id: &SheetId,
        _formula: &Formula,
        _written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        vec![RuleValue::NotLoaded; cells.len()]
    }

    fn list_answers(
        &self,
        _sheet_id: &SheetId,
        _source: &Formula,
        _written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        vec![RuleAnswer::NotLoaded; cells.len()]
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        let filled_areas = &self.0.sheet_with_id(sheet_id)?.filled_areas;
        let fixed = filled_areas.iter().find(|filled| {
            let may_change = if filled.is_old_array {
                is_covered(filled.area, areas)
            } else {
                let first = filled.area.first();
                !is_clear || areas.iter().any(|area| area.contains(first))
            };
            let is_hit = areas.iter().any(|area| area.intersects(filled.area));
            is_hit && !may_change
        })?;

        Some(CalculatedCells::Spill { area: fixed.area })
    }

    fn spills(&self, cells: &SheetArea) -> Vec<Area> {
        let sheet = self.0.sheet_with_id(&cells.sheet_id).into_iter();
        let filled = sheet.flat_map(|own| own.filled_areas.iter().map(|one| one.area));
        filled.filter(|area| area.intersects(cells.area)).collect()
    }

    /// The reader keeps none, and nothing moves cells of a file yet.
    fn pivots(&self, _sheet_id: &SheetId) -> Vec<Area> {
        Vec::new()
    }

    /// Only a copy asks, and cells of a file can't be copied.
    fn merges(&self, _cells: &SheetArea) -> Vec<Area> {
        Vec::new()
    }

    fn cells_not_loaded(&self, _area: &SheetArea) -> Option<Area> {
        None
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        let (Some(sheet), Some(content)) = (self.0.sheet_with_id(&area.sheet_id), block.content())
        else {
            return false;
        };

        offsets_of(block).all(|offset| {
            let at = moved(area.area.first(), offset.row, offset.column);
            let written = content.cell(offset).unwrap_or(BlockCell::Blank);
            at.is_some_and(|place| sheet.cell(place).same_source(&written))
        })
    }

    fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        let sheet = self.0.sheet_with_id(&area.sheet_id)?;
        let places = sheet.cells_in(area.area).map(|(at, _)| at);
        places.min_by_key(|at| (at.row, at.col))
    }

    fn sorted_rows(&self, _rows: &SheetArea, _keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        Err(NoOrder::NotHere)
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.first_content(area).is_none()
    }

    fn has_object(&self, _cells: &SheetArea, _object_type: ObjectType) -> bool {
        false
    }

    fn add_styles(&self, _styles: &[Option<Style>]) -> Option<Vec<u32>> {
        None
    }

    fn copied_cells(&self, _cells: &SheetArea, _is_values: bool) -> Option<CopiedCells> {
        None
    }

    fn content_of(&self, _cells: &SheetArea) -> Option<CellBlock> {
        None
    }

    fn calculated(
        &self,
        _operation: CopyOperation,
        _operands: &[Operands<'_>],
    ) -> Vec<Option<CellInput<'static>>> {
        Vec::new()
    }

    fn series_after(
        &self,
        _source: Area,
        _copied: &CopiedCells,
        _target: Area,
        _rule: &FillRule,
    ) -> Option<Vec<Option<CellInput<'static>>>> {
        None
    }

    fn styles_after_paste(
        &self,
        _sheet_id: &SheetId,
        _pasted: &StyleRuns,
        _parts: CopiedStyles,
        _keeps_locks: bool,
    ) -> Option<StyleRuns> {
        None
    }

    fn styles_when_emptied(&self, _cells: &SheetArea) -> Vec<Option<u32>> {
        Vec::new()
    }

    fn formula_at<'t>(
        &self,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
        follows: Follows,
    ) -> Result<Cow<'t, str>, String> {
        if follows == Follows::Turned {
            return Err("Formulas can't be transposed in a file.".to_owned());
        }
        if let Some(fault) = check_formula_syntax(text) {
            return Err(fault.message());
        }

        if written_at == at {
            Ok(Cow::Borrowed(text))
        } else {
            Ok(Cow::Owned(moved_formula(text, written_at, at)))
        }
    }

    fn typed_cells(&self, _cells: &SheetArea, _text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        Err(NoTyping::NotHere)
    }

    fn styles_after(&self, _cells: &SheetArea, _change: Option<&Style>) -> Option<StyleRuns> {
        None
    }

    fn check_changes(&self, _changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        Ok(())
    }
}

impl EditableWorkbook for FileEdits<'_> {
    fn make(&mut self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        for change in changes {
            let (sheet_id, cells) = match change.into_change() {
                Change::Cells {
                    sheet,
                    first,
                    block,
                } => (sheet, ChangedCells::Written { first, block }),
                Change::ClearCells(area) => (area.sheet_id, ChangedCells::Cleared(area.area)),
                Change::Shift { .. }
                | Change::CutToSheet { .. }
                | Change::Permute { .. }
                | Change::ScatteredCells { .. }
                | Change::FollowedFormulas { .. }
                | Change::Styles { .. }
                | Change::Document(_)
                | Change::FollowedObjects(_) => return Err(ChangeRefusal::NotMadeHere),
            };
            if let Some(sheet) = self.0.sheet_with_id_mut(&sheet_id) {
                sheet.change(cells);
            }
        }

        Ok(())
    }

    fn finish(self, _undo_list: UndoList) -> Result<FinishedEdit, ChangeRefusal> {
        for sheet in &mut self.0.sheets {
            sheet.finish_changes();
        }

        Ok(FinishedEdit {
            local_revision: self.local_revision(),
            changed_objects: ObjectChanges::default(),
        })
    }

    /// The command ends when its edits are refused, and the file was only read.
    fn take_back(self) {}
}
