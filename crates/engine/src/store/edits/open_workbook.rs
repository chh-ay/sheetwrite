//! The workbook as `applyEdits` plans and makes a list of edits in it.

use std::borrow::Cow;
use std::cell::RefCell;

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};
use sheetwrite_document::{
    cells_of_object, covered_cells, merges_beside, objects_that_hold, AllNames, AllowedChange,
    AllowedUndo, AlreadyClosed, AreaIndex, BlockError, BlockSize, BroughtStyles, CalculatedCells,
    CalculationSettings, CellBlock, ChangeRefusal, ColumnName, Compared, CopiedCells, CopiedStyles,
    DocumentObject, EditPart, EditableWorkbook, EditedSheet, EditedWorkbook, FillRule,
    FinishedEdit, Font, Formula, FormulaPlace, FormulaReference, FormulaReferences,
    FormulaSheetNames, FrozenPanes, LockState, MadeBy, MoveChange, NewIds, NoCells, NoOrder,
    NoTyping, ObjectChanges, ObjectId, ObjectKey, ObjectScope, ObjectType, Permissions,
    ProtectedRange, ProtectedWorkbook, ReadTexts, RenamedSince, RowOrder, RowsToRemove, RuleAnswer,
    RuleValue, SeriesCells, SettingsChange, SheetArea, SheetId, SheetName, SheetProtection,
    SortKeys, Style, StyleRuns, Table, Tabs, TriedCell, TypedCells, UndoList, UndoPart,
    UndoableWorkbook, UnreadTexts, Version, WhenMade,
};

use super::header_names::with_new_names;
use crate::calc::parse;
use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::formula_rewrite::{remove_formula_sheet, translate_formula};
use crate::graph::DirtyRect;
use crate::sheet_handle::SheetHandle;
use crate::store::edits::changes_in_steps::{parts_of, ChangesInSteps};
use crate::store::edits::made_changes::MadeChanges;
use crate::store::edits::typing::ReadTyping;
use crate::store::pivots::STATUS_STRIDE;
use crate::store::CellStore;

/// The workbook while a list of edits is planned and made. Dropped before
/// [`EditableWorkbook::finish`], it leaves everything as it was.
pub(crate) struct OpenWorkbook<'s> {
    /// Reading can calculate, and a new value stands in its cell for as long as a
    /// rule looks at it.
    steps: RefCell<ChangesInSteps<'s>>,
    version: Version,
    permissions: &'s Permissions,
    new_ids: &'s NewIds,
    read_typing: &'s ReadTyping<'s>,
    made: &'s mut Option<MadeEdit>,
}

/// What [`EditableWorkbook::finish`] leaves for the list of what the user can undo,
/// which isn't part of the store.
#[derive(Debug)]
pub(crate) struct MadeEdit {
    pub changes: MadeChanges,
    pub undo_list: UndoList,
    /// Of the workbook with the edit.
    pub version: Version,
}

impl<'s> OpenWorkbook<'s> {
    /// `made` is written when the edit is finished, and stays as it is when nothing
    /// was changed.
    pub(crate) fn new(
        steps: ChangesInSteps<'s>,
        version: Version,
        permissions: &'s Permissions,
        new_ids: &'s NewIds,
        read_typing: &'s ReadTyping<'s>,
        made: &'s mut Option<MadeEdit>,
    ) -> Self {
        Self {
            steps: RefCell::new(steps),
            version,
            permissions,
            new_ids,
            read_typing,
            made,
        }
    }

    fn read<T>(&self, question: impl FnOnce(&CellStore) -> T) -> T {
        question(self.steps.borrow().store())
    }

    /// A lock or a rule must not take a formula without a result for a blank cell,
    /// so what waits is calculated first.
    fn read_results<T>(&self, question: impl FnOnce(&mut CellStore) -> T) -> T {
        question(self.steps.borrow_mut().calculated_store())
    }

    /// Asked while the part is the newest one: an undo meets its cells where they are now.
    /// Nearly every workbook closes nothing and has no merges, and then this costs nothing.
    fn note_when_made(&mut self) {
        let steps = self.steps.get_mut();
        let document = steps.store().objects.document();
        let closes_cells = document.closes_cells() || steps.store().pivots.is_some();
        let can_have_spills = steps.store().can_have_spills();
        let Some(newest) = steps.newest_undo() else {
            unreachable!("a part was just made")
        };
        // An array can fill cells only once they are sorted.
        let is_sorted_spill = can_have_spills
            && matches!(&newest.part, EditPart::Move(own) if matches!(own.moved, MoveChange::Permute(_)));
        let can_be_closed = closes_cells || is_sorted_spill;
        let can_be_hidden =
            matches!(&newest.part, EditPart::Move(own) if own.brings_content_back());
        let has_followed =
            newest.part.moves_cells() && newest.part.followed_objects().next().is_some();
        if !can_be_closed && !can_be_hidden && !has_followed {
            return;
        }

        // The questions read the workbook, so the part can't stay in it meanwhile.
        let part = std::mem::replace(&mut newest.part, EditPart::InPlace(Vec::new()));
        let closed = if can_be_closed {
            AlreadyClosed::right_after(&part, self)
        } else {
            AlreadyClosed::default()
        };
        let when_made = WhenMade::right_after(closed, &part, self);
        let Some(newest) = self.steps.get_mut().newest_undo() else {
            unreachable!("questions don't change the steps")
        };
        *newest = UndoPart { part, when_made };
    }
}

const fn place(at: CellPos) -> (u32, u32) {
    (at.row.index(), at.col.index())
}

impl FormulaSheetNames for OpenWorkbook<'_> {
    fn with_renamed_sheet(&self, formula: &str, earlier: &SheetName, name: &SheetName) -> String {
        self.read(|store| {
            store
                .object_formulas()
                .with_renamed_sheet(formula, earlier, name)
        })
    }

    fn without_sheet(&self, formula: &str, name: &SheetName) -> String {
        self.read(|store| store.object_formulas().without_sheet(formula, name))
    }
}

impl FormulaReferences for OpenWorkbook<'_> {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        self.read(|store| store.object_formulas().with_references(formula, replace))
    }

    fn sorted_formula(&self, formula: &str, from: Row, to: Row) -> String {
        self.read(|store| store.object_formulas().sorted_formula(formula, from, to))
    }
}

impl ProtectedWorkbook for OpenWorkbook<'_> {
    fn closes_cells(&self) -> bool {
        self.read(|store| store.objects.document().closes_cells())
    }

    fn sheets_with_locks(&self) -> Vec<EditedSheet> {
        self.read(|store| {
            let handles =
                (0..store.sheets.len()).map(|at| SheetHandle::from_raw(u32_from_usize(at)));
            let sheets = handles.filter_map(|handle| store.edited_sheet(handle).ok());
            let has_locks = |sheet: &EditedSheet| {
                let whole = &[sheet.whole];
                let ranges = store.objects_on(&sheet.sheet_id, ObjectType::ProtectedRange, whole);
                let settings = store.objects.document().settings(&sheet.sheet_id);
                !ranges.is_empty() || settings.is_some_and(|own| own.protection.is_some())
            };
            sheets.filter(has_locks).collect()
        })
    }

    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange> {
        self.read(|store| {
            let found = store
                .objects_on(sheet_id, ObjectType::ProtectedRange, areas)
                .into_iter();
            found.filter_map(protected_range).cloned().collect()
        })
    }

    fn locks_sheets(&self) -> bool {
        self.read(|store| {
            let settings = store.document().workbook_settings();
            settings
                .protection
                .as_ref()
                .is_some_and(|own| own.locks_sheets)
        })
    }

    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection> {
        self.read(|store| {
            let settings = store.objects.document().settings(sheet_id)?;
            settings.protection.clone()
        })
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        self.read_results(|store| store.locked_by_format(area))
    }

    fn has_calculated_cells(&self, areas: &[SheetArea]) -> bool {
        self.read(|store| {
            store.sheets.iter().enumerate().any(|(at, data)| {
                let sheet = SheetHandle::from_raw(u32_from_usize(at));
                let is_here =
                    |cells: &&SheetArea| store.tabs.with_id(&cells.sheet_id) == Some(sheet);
                let own = areas.iter().filter(is_here).map(|cells| cells.area);
                let asked: AreaIndex = own.collect();
                let mut formulas = data.formulas.keys().filter_map(|at| area_between(at, at));
                formulas.any(|cell| asked.meeting(cell).next().is_some())
                    || asked
                        .all()
                        .any(|area| store.spills_over(sheet, area).next().is_some())
            })
        })
    }

    fn permissions(&self) -> &Permissions {
        self.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        self
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        self.read(|store| store.names_all_it_reads(formula))
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        self.read(|store| store.is_same_across_row(formula))
    }

    fn first_blank_line(&self, axis: Axis) -> u32 {
        self.read(|store| {
            let counts = store.sheets.iter().map(|sheet| match axis {
                Axis::Row => sheet.cells.row_count(),
                Axis::Column => sheet.cells.n_cols(),
            });
            u32_from_usize(counts.max().unwrap_or(0))
        })
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| {
                store.lock_states(handle, lock, place(written_at), area)
            })
        })
    }
}

impl EditedWorkbook for OpenWorkbook<'_> {
    fn version(&self) -> Version {
        self.version
    }

    fn sheet(&self, typed_name: &str) -> Result<EditedSheet, NoCells> {
        self.read(|store| {
            let handle = store.sheet_called(typed_name).ok_or(NoCells::NoSuchSheet)?;
            store.edited_sheet(handle)
        })
    }

    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet> {
        self.read(|store| store.edited_sheet(store.tabs.with_id(sheet_id)?).ok())
    }

    fn table_with_id(&self, table_id: &ObjectId) -> Option<(EditedSheet, Table)> {
        self.read(|store| {
            let sheets = SheetHandle::all(&store.sheets).filter(|&sheet| store.is_live(sheet));
            let mut found = sheets.filter_map(|sheet| {
                let key = ObjectKey {
                    scope: ObjectScope::Sheet(store.tabs.id(sheet)?.clone()),
                    object_type: ObjectType::Table,
                    id: table_id.clone(),
                };
                let own = table(store.document().objects().object(&key)?)?;
                Some((store.edited_sheet(sheet).ok()?, own.clone()))
            });
            found.next()
        })
    }

    fn tabs(&self) -> Tabs {
        self.read(|store| store.document().tabs().clone())
    }

    fn new_sheet_id(&self) -> SheetId {
        self.new_ids.next_of_sheet()
    }

    fn frozen_panes(&self, sheet_id: &SheetId) -> FrozenPanes {
        self.read(|store| {
            let settings = store.objects.document().settings(sheet_id);
            settings.map(|own| own.frozen).unwrap_or_default()
        })
    }

    fn calculation(&self) -> CalculationSettings {
        self.read(|store| store.document().workbook_settings().calculation)
    }

    fn plain_font(&self) -> Font {
        self.read(|store| store.styles.plain().font.clone())
    }

    fn column_name(&self, sheet_id: &SheetId, column: Col) -> Option<ColumnName> {
        self.read(|store| {
            let settings = store.document().settings(sheet_id)?;
            settings.column_names.name_of(column).cloned()
        })
    }

    fn has_settings(&self, sheet_id: &SheetId, change: &SettingsChange) -> bool {
        self.read(|store| store.objects.document().has_settings(sheet_id, change))
    }

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject> {
        self.read(|store| store.document().objects().object(key).cloned())
    }

    fn new_object_id(&self) -> ObjectId {
        self.new_ids.next()
    }

    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<DocumentObject> {
        self.read(|store| {
            let found = store.objects_on(sheet_id, object_type, areas);
            found.into_iter().cloned().collect()
        })
    }

    fn tables(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<Table> {
        self.read(|store| {
            let found = store
                .objects_on(sheet_id, ObjectType::Table, areas)
                .into_iter();
            found.filter_map(table).cloned().collect()
        })
    }

    fn is_table_name_taken(&self, name: &str) -> bool {
        self.read(|store| store.document().is_table_name_taken(name))
    }

    fn table_named(&self, name: &str) -> Option<(EditedSheet, Table)> {
        self.read(|store| {
            let (sheet_id, table) = store.document().table_named(name)?;
            let sheet = store.edited_sheet(store.tabs.with_id(&sheet_id)?).ok()?;
            Some((sheet, table.clone()))
        })
    }

    fn shows_only_numbers(&self, cells: &SheetArea) -> Result<bool, BlockError> {
        self.read_results(|store| store.shows_only_numbers(cells))
    }

    fn header_texts(&self, cells: &SheetArea) -> Result<Vec<String>, BlockError> {
        self.read_results(|store| store.header_texts(cells))
    }

    fn rows_to_remove(&self, sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        self.read(|store| store.objects.document().rows_to_remove(sheet_id, rows))
    }

    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| {
                store.rule_values(handle, formula, place(written_at), cells)
            })
        })
    }

    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| {
                store.list_answers(handle, source, place(written_at), cells)
            })
        })
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        // Calculating for each edit of a list would cost far more than the edit.
        let has_none =
            self.read(|store| store.pivots.is_none() && !(is_clear && store.can_have_spills()));
        if has_none {
            return None;
        }

        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id)?;
            let is_hit = |pivot: &Area| areas.iter().any(|area| pivot.intersects(*area));
            if let Some(area) = store.pivot_areas(sheet).into_iter().find(is_hit) {
                return Some(CalculatedCells::Pivot { id: None, area });
            }
            if !is_clear {
                return None;
            }

            // With its formula, a spill can go.
            let keeps_formula =
                |spill: &Area| !areas.iter().any(|area| area.contains(spill.first()));
            let mut spills = areas
                .iter()
                .flat_map(|area| store.spills_over(sheet, *area));
            let area = spills.find(keeps_formula)?;
            Some(CalculatedCells::Spill { area })
        })
    }

    fn spills(&self, cells: &SheetArea) -> Vec<Area> {
        if self.read(|store| !store.can_have_spills()) {
            return Vec::new();
        }
        self.read_results(|store| {
            // Nothing is known of a sheet that isn't there, so nothing may be sorted.
            let Some(sheet) = store.tabs.with_id(&cells.sheet_id) else {
                return vec![cells.area];
            };
            let met = store.spills_over(sheet, cells.area);
            met.filter(|area| area.first() != area.last()).collect()
        })
    }

    fn pivots(&self, sheet_id: &SheetId) -> Vec<Area> {
        if self.read(|store| store.pivots.is_none()) {
            return Vec::new();
        }
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| store.pivot_areas(handle))
        })
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        let first = self.read(|store| store.first_cell_not_loaded(area))?;
        Some(Area::new(first, first))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        self.read(|store| store.holds_block(area, block))
    }

    fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        self.read(|store| store.first_content(area))
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.read(|store| store.has_nothing(area))
    }

    fn has_object(&self, cells: &SheetArea, object_type: ObjectType) -> bool {
        let scope = ObjectScope::Sheet(cells.sheet_id.clone());
        self.read(|store| {
            let objects = store.objects.document().objects();
            objects.go_with(&scope, object_type, cells.area)
        })
    }

    fn add_styles(&self, styles: &[Style]) -> Result<Vec<u32>, ChangeRefusal> {
        let mut steps = self.steps.borrow_mut();
        let table = steps.styles();
        let numbers = styles.iter().map(|style| table.add(style.clone()).number());
        Ok(numbers.collect())
    }

    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        self.read_results(|store| store.sorted_rows(rows, keys))
    }

    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        self.read_results(|store| store.typed_cells(cells, text, self.read_typing))
    }

    fn read_texts(
        &self,
        cells: &SheetArea,
        texts: &UnreadTexts,
        brought: Option<BroughtStyles<'_>>,
    ) -> Result<ReadTexts, NoTyping> {
        self.read_results(|store| store.read_texts(cells, texts, brought, self.read_typing))
    }

    fn styles_after(
        &self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal> {
        self.read_results(|store| store.styles_after(cells, change))
    }

    fn copied_cells(
        &self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal> {
        self.read_results(|store| store.copied_cells(cells, is_values))
    }

    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal> {
        self.read(|store| store.series_after(source, copied, target, rule))
    }

    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Result<StyleRuns, ChangeRefusal> {
        self.read_results(|store| store.styles_after_paste(sheet_id, pasted, parts, keeps_locks))
    }

    fn formula_fault(&self, text: &str) -> Option<String> {
        let reason = parse(text).err()?;
        Some(format!("The formula {text} can't be read: {reason}."))
    }

    fn formula_at<'t>(
        &self,
        _sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Cow<'t, str> {
        if written_at == at {
            return Cow::Borrowed(text);
        }

        let distance = |from: u32, to: u32| to.wrapping_sub(from).cast_signed();
        Cow::Owned(translate_formula(
            text,
            distance(written_at.row.index(), at.row.index()),
            distance(written_at.col.index(), at.col.index()),
        ))
    }

    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        let steps = self.steps.borrow();
        // The steps can pass the limit already when these changes need no more room.
        steps.check_limits()?;
        let list: Vec<_> = changes
            .into_iter()
            .map(AllowedChange::into_change)
            .collect();
        steps.store().check_changes(&list)
    }
}

impl EditableWorkbook for OpenWorkbook<'_> {
    fn note_closed_by_own_move(&mut self, cells: &[SheetArea]) {
        if cells.is_empty() {
            return;
        }
        let Some(newest) = self.steps.get_mut().newest_undo() else {
            unreachable!("only a part that was made closes cells")
        };
        newest.when_made.add_closed_by_own_move(cells);
    }

    fn make(&mut self, compared: Compared<Vec<AllowedChange>>) -> Result<(), ChangeRefusal> {
        let steps = self.steps.get_mut();
        let part_count = steps.part_count();
        let renamed = steps.store().with_names_after(compared.into_inner())?;
        for (part, made_by) in parts_of(renamed) {
            let steps = self.steps.get_mut();
            if let Err(refusal) = steps.make_part(&part, made_by) {
                steps.take_back_to(part_count);
                return Err(refusal);
            }
            self.note_when_made();
        }
        Ok(())
    }

    fn finish(self, undo_list: UndoList) -> Result<FinishedEdit, ChangeRefusal> {
        let mut changes = self.steps.into_inner().finish()?;
        let changed_objects = std::mem::take(&mut changes.changed_objects);
        let changed_settings = std::mem::take(&mut changes.changed_settings);
        let version = self.version.next();
        *self.made = Some(MadeEdit {
            changes,
            undo_list,
            version,
        });
        Ok(FinishedEdit {
            version,
            changed_objects,
            changed_settings,
        })
    }

    fn take_back(self) {
        self.steps.into_inner().take_back();
    }
}

impl UndoableWorkbook for OpenWorkbook<'_> {
    fn less_protected_by(&self, sheet_id: &SheetId, styles: &StyleRuns) -> Vec<Area> {
        self.read_results(|store| store.less_protected_by(sheet_id, styles))
    }
    fn cells_of_object(&self, key: &ObjectKey) -> Vec<SheetArea> {
        self.read(|store| {
            let object = store.objects.document().objects().object(key);
            object.map_or_else(Vec::new, |own| cells_of_object(key, own))
        })
    }

    fn objects_now(&self, keys: &[&ObjectKey]) -> ObjectChanges {
        self.read(|store| {
            let objects = store.objects.document().objects();
            objects.as_they_are(keys.iter().copied())
        })
    }

    fn objects_that_hold(&self, theirs: &[ObjectKey], moved: &MoveChange) -> Vec<SheetArea> {
        self.read(|store| {
            let objects = store.objects.document().objects();
            objects_that_hold(objects, theirs, moved, &store.object_formulas())
        })
    }

    fn covered_cells(&self, theirs: &[ObjectKey], moved: Option<&MoveChange>) -> Vec<SheetArea> {
        self.read(|store| {
            let objects = store.objects.document().objects();
            covered_cells(objects, theirs, moved, &store.object_formulas())
        })
    }

    fn formulas_that_read(&self, sheet_id: &SheetId, among: &[SheetArea]) -> Vec<SheetArea> {
        self.read(|store| store.formulas_that_read(sheet_id, among))
    }

    fn objects_that_read(&self, sheet_id: &SheetId, theirs: &[ObjectKey]) -> Vec<ObjectKey> {
        self.read(|store| {
            let document = store.objects.document();
            document.objects_that_read(sheet_id, theirs, &store.object_formulas())
        })
    }

    fn merges_beside(&self, moved: &MoveChange) -> Vec<ObjectKey> {
        self.read(|store| merges_beside(store.objects.document().objects(), moved))
    }

    fn all_names(&self) -> AllNames {
        self.read(|store| store.document().all_names())
    }

    fn with_new_names(
        &self,
        formula: &str,
        place: FormulaPlace<'_>,
        renamed: &RenamedSince,
    ) -> String {
        let follow_tables = |text: &str| {
            if renamed.tables.is_empty() {
                return text.to_owned();
            }
            let cell = place.sheet_id.zip(place.cell);
            with_new_names(text, cell, &renamed.tables)
        };
        let on_sheets = renamed.sheets_in(formula, self);
        self.read(|store| {
            store.with_renamed_names(&on_sheets, place.sheet_id, &renamed.names, follow_tables)
        })
    }

    fn make_undo(&mut self, compared: Compared<AllowedUndo>) -> Result<(), ChangeRefusal> {
        let steps = self.steps.get_mut();
        steps.make_part(&compared.into_inner().into_part(), MadeBy::Undo)?;
        self.note_when_made();
        Ok(())
    }

    fn name_columns_by_headers(&mut self) -> Result<(), ChangeRefusal> {
        self.steps.get_mut().name_columns_by_headers()
    }
}

const fn protected_range(object: &DocumentObject) -> Option<&ProtectedRange> {
    if let DocumentObject::ProtectedRange(range) = object {
        Some(range)
    } else {
        None
    }
}

const fn table(object: &DocumentObject) -> Option<&Table> {
    if let DocumentObject::Table(table) = object {
        Some(table)
    } else {
        None
    }
}

impl CellStore {
    fn edited_sheet(&self, handle: SheetHandle) -> Result<EditedSheet, NoCells> {
        let cells = &self.sheets[handle].cells;
        let is_fixed = cells.is_datasource_paged();
        // A sheet still has all of its blank cells when every stored one was deleted.
        let count_min = usize::from(!is_fixed);
        let count = |stored: usize| u32_from_usize(stored.max(count_min));
        let sheet = EditedSheet::new(
            self.tabs.id(handle).ok_or(NoCells::NoSuchSheet)?.clone(),
            self.tabs.names()[handle].clone(),
            BlockSize::new(count(cells.row_count()), count(cells.n_cols()))
                .ok_or(NoCells::EmptySheet)?,
        )
        .ok_or(NoCells::NoSuchSheet)?;

        Ok(if is_fixed {
            sheet.of_fixed_size()
        } else {
            sheet
        })
    }

    pub(super) fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<&DocumentObject> {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let objects = self.objects.document().objects();

        objects.meeting(&scope, object_type, areas)
    }

    /// Exactly those that would say `#REF!` without the sheet.
    fn formulas_that_read(&self, sheet_id: &SheetId, among: &[SheetArea]) -> Vec<SheetArea> {
        let Some(removed) = self.tabs.with_id(sheet_id) else {
            return Vec::new();
        };
        let name = &self.tabs.names()[removed];

        let mut readers = Vec::new();
        for cells in among {
            let Some(handle) = self.tabs.with_id(&cells.sheet_id) else {
                continue;
            };
            let formulas = &self.sheets[handle].formulas;
            let entries = formulas.iter_in(DirtyRect::of(cells.area), &self.formula_slots);
            readers.extend(entries.filter_map(|(at, entry)| {
                let text = entry.source(&self.written_names());
                let loses_it = remove_formula_sheet(&text, name) != *text;
                let area = area_between(at, at).filter(|_| loses_it)?;
                Some(SheetArea {
                    sheet_id: cells.sheet_id.clone(),
                    area,
                })
            }));
        }
        readers
    }

    fn pivot_areas(&self, sheet: SheetHandle) -> Vec<Area> {
        let status = self.pivot_status(sheet.raw());
        let outputs = status.as_chunks::<STATUS_STRIDE>().0.iter();

        outputs
            .filter_map(|&[_, row, column, rows, columns, ..]| {
                let last = (
                    (row + rows).checked_sub(1)?,
                    (column + columns).checked_sub(1)?,
                );
                area_between((row, column), last).filter(|_| rows > 0 && columns > 0)
            })
            .collect()
    }

    pub(super) fn spills_over(
        &self,
        sheet: SheetHandle,
        area: Area,
    ) -> impl Iterator<Item = Area> + '_ {
        let data = self.sheets.get(sheet.index()).into_iter();
        let installed = data.flat_map(move |own| own.spill.installed_over(DirtyRect::of(area)));

        installed.filter_map(|range| area_between(range.anchor, (range.row_end, range.col_end)))
    }
}
