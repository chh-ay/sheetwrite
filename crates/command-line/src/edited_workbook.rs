//! What planning edits asks of a workbook file, and how the file takes the edits in.

use std::borrow::Cow;
use std::sync::LazyLock;

use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Lines;
use sheetwrite_document::address::SheetArea;
use sheetwrite_document::cells::BlockCell;
use sheetwrite_document::cells::BlockSize;
use sheetwrite_document::cells::CellBlock;
use sheetwrite_document::cells::Formula;
use sheetwrite_document::cells::FormulaReference;
use sheetwrite_document::cells::FormulaReferences;
use sheetwrite_document::document::ObjectType;
use sheetwrite_document::document::RowsToRemove;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::AllowedChange;
use sheetwrite_document::edit::CalculatedCells;
use sheetwrite_document::edit::CellChange;
use sheetwrite_document::edit::Change;
use sheetwrite_document::edit::ChangeRefusal;
use sheetwrite_document::edit::CopiedCells;
use sheetwrite_document::edit::CopiedStyles;
use sheetwrite_document::edit::EditOptions;
use sheetwrite_document::edit::EditableWorkbook;
use sheetwrite_document::edit::EditedSheet;
use sheetwrite_document::edit::EditedWorkbook;
use sheetwrite_document::edit::FillRule;
use sheetwrite_document::edit::LockState;
use sheetwrite_document::edit::NoCells;
use sheetwrite_document::edit::NoOrder;
use sheetwrite_document::edit::NoTyping;
use sheetwrite_document::edit::Permissions;
use sheetwrite_document::edit::ProtectedWorkbook;
use sheetwrite_document::edit::RuleAnswer;
use sheetwrite_document::edit::RuleValue;
use sheetwrite_document::edit::SeriesCells;
use sheetwrite_document::edit::TriedCell;
use sheetwrite_document::edit::TypedCells;
use sheetwrite_document::edit::UndoList;
use sheetwrite_document::rule::ValidationRule;
use sheetwrite_document::sheet::ProtectedRange;
use sheetwrite_document::sheet::SheetProtection;
use sheetwrite_document::style::Style;
use sheetwrite_document::style::StyleRuns;
use sheetwrite_document::table::RowOrder;
use sheetwrite_document::table::SortKeys;
use sheetwrite_document::table::Table;
use sheetwrite_engine::formula_help::check_formula_syntax;

use crate::formula_text::moved_formula;
use crate::workbook_file::{moved, offsets_of, ChangedCells, FileSheet, WorkbookFile};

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

    fn first_blank_line(&self, axis: Axis) -> u32 {
        axis.length()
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

    fn sheet(&self, typed_name: &str) -> Result<EditedSheet, NoCells> {
        let find = || {
            let index = self.0.sheet_indexes().index_of_name(typed_name)?;
            EditedSheet::new(
                SheetId::new(&format!("{ID_START}{index}"))?,
                self.0.sheets.get(index)?.name.clone(),
                BlockSize::new(Axis::Row.length(), Axis::Column.length())?,
            )
        };
        find().ok_or(NoCells::NoSuchSheet)
    }

    /// The reader doesn't give them yet either, and `edit` says so. Without them, nothing asks for
    /// the values below.
    fn validation_rules(&self, _sheet_id: &SheetId, _areas: &[Area]) -> Vec<ValidationRule> {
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

    fn sorted_rows(&self, _rows: &SheetArea, _keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        Err(NoOrder::Refused(ChangeRefusal::NotMadeHere))
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.is_blank(area)
    }

    fn has_object(&self, _cells: &SheetArea, _object_type: ObjectType) -> bool {
        false
    }

    fn add_styles(&self, _styles: &[Style]) -> Result<Vec<u32>, ChangeRefusal> {
        Err(ChangeRefusal::NotMadeHere)
    }

    fn is_blank(&self, area: &SheetArea) -> bool {
        self.0
            .sheet_with_id(&area.sheet_id)
            .is_none_or(|sheet| sheet.cells_in(area.area).next().is_none())
    }

    fn copied_cells(
        &self,
        _cells: &SheetArea,
        _is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal> {
        Err(ChangeRefusal::NotMadeHere)
    }

    fn series_after(
        &self,
        _source: Area,
        _copied: &CopiedCells,
        _target: Area,
        _rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal> {
        Err(ChangeRefusal::NotMadeHere)
    }

    fn styles_after_paste(
        &self,
        _sheet_id: &SheetId,
        _pasted: &StyleRuns,
        _parts: CopiedStyles,
        _keeps_locks: bool,
    ) -> Result<StyleRuns, ChangeRefusal> {
        Err(ChangeRefusal::NotMadeHere)
    }

    fn formula_at<'t>(
        &self,
        _sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, String> {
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
        Err(NoTyping::Refused(ChangeRefusal::NotMadeHere))
    }

    fn styles_after(
        &self,
        _cells: &SheetArea,
        _change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal> {
        Err(ChangeRefusal::NotMadeHere)
    }

    fn check_changes(&self, _changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        Ok(())
    }
}

impl EditableWorkbook for FileEdits<'_> {
    fn make(&mut self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        for change in changes {
            let (sheet_id, cells) = match change.into_change() {
                Change::Cells(CellChange::Block { sheet, cells }) => {
                    let first = cells.area().first();
                    let block = cells.into_block();
                    (sheet, ChangedCells::Written { first, block })
                }
                Change::Cells(CellChange::ClearCells(area)) => {
                    (area.sheet_id, ChangedCells::Cleared(area.area))
                }
                Change::Move(_)
                | Change::Cells(
                    CellChange::ScatteredCells { .. }
                    | CellChange::FollowedFormulas { .. }
                    | CellChange::Styles { .. },
                )
                | Change::Document(_) => return Err(ChangeRefusal::NotMadeHere),
            };
            if let Some(sheet) = self.0.sheet_with_id_mut(&sheet_id) {
                sheet.change(cells);
            }
        }

        Ok(())
    }

    fn finish(self, _undo_list: UndoList) -> Result<u32, ChangeRefusal> {
        for sheet in &mut self.0.sheets {
            sheet.finish_changes();
        }

        Ok(self.local_revision())
    }

    /// The command ends when its edits are refused, and the file was only read.
    fn take_back(self) {}
}
