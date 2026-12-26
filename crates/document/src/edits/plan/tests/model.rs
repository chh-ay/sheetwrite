//! A small workbook that answers the planner's questions.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{Area, Axis, CellError, CellPos, Col, Lines, Row};

use crate::areas::Areas;
use crate::block_area::{cells_of, offset_in};
use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockCell, BlockSize, CellBlock};
use crate::change::{CellChange, Change, ChangeRefusal, NoRoom};
use crate::document::RowsToRemove;
use crate::edits::allowed_change::AllowedChange;
use crate::edits::apply::{apply_edits, check_edits, EditOptions, OnRefusedCell, Permissions};
use crate::edits::cell_input::CellInput;
use crate::edits::copied_parts::CopiedStyles;
use crate::edits::edit::{edits_from_json, Edit, FillRule};
use crate::edits::result::EditResult;
use crate::edits::workbook::{
    CalculatedCells, CopiedCells, EditableWorkbook, EditedSheet, EditedWorkbook, FinishedEdit,
    LockState, NoCells, NoOrder, NoTyping, ProtectedWorkbook, RuleAnswer, RuleValue, SeriesCells,
    TriedCell, TypedCells, UndoList,
};
use crate::formula::a1_text::A1Text;
use crate::formula::{EndFromCell, Formula, FormulaReferences};
use crate::ids::{ObjectId, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::protected_range::ProtectedRange;
use crate::record::from_json;
use crate::sheet_area::SheetArea;
use crate::sheet_protection::SheetProtection;
use crate::sort_keys::SortKeys;
use crate::sorted_rows::RowOrder;
use crate::style::Style;
use crate::style_runs::StyleRuns;
use crate::table::Table;
use crate::validation_rule::ValidationRule;

/// A lock that names a range and still depends on the row it is in.
pub(in crate::edits) const READS_BY_ROW: &str = "=INDEX($A:$A,ROW())=1";

/// A lock for ranges that start in the first row.
pub(in crate::edits) const READS_THE_NEXT_ROW: &str = "=$A2=1";

pub(in crate::edits) const ROW_COUNT: u32 = 8;
pub(in crate::edits) const COLUMN_COUNT: u32 = 6;

/// Sheet, row and column.
pub(in crate::edits) type Place = (String, u32, u32);

/// What a cell holds, as text. A blank cell isn't in the list.
pub(in crate::edits) type Cells = BTreeMap<Place, String>;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::edits) struct Model {
    pub(in crate::edits) size: BlockSize,
    pub(in crate::edits) cells: Cells,
    pub(in crate::edits) not_loaded: BTreeSet<Place>,
    pub(in crate::edits) undo: Vec<Cells>,
    pub(in crate::edits) revision: u32,
    pub(in crate::edits) protected: Vec<ProtectedRange>,
    pub(in crate::edits) sheet_protection: Option<SheetProtection>,
    /// Cells of a protected sheet that their format leaves open.
    pub(in crate::edits) unlocked: Option<Area>,
    pub(in crate::edits) rules: Vec<ValidationRule>,
    pub(in crate::edits) pivot: Option<Area>,
    pub(in crate::edits) spill: Option<Area>,
    pub(in crate::edits) unsaved: BTreeSet<Place>,
    pub(in crate::edits) unsaved_cells_max: usize,
    pub(in crate::edits) styles: BTreeMap<Place, u32>,
    pub(in crate::edits) has_memory: bool,
    pub(in crate::edits) permissions: Permissions,
    /// Whether locks are asked once for each row.
    pub(in crate::edits) knows_same_rows: bool,
    /// Only so many cells get an answer about their lock or their new value.
    pub(in crate::edits) answer_count_max: usize,
    /// Why it neither copies, sorts, reads typed texts nor takes new styles.
    pub(in crate::edits) refusal: ChangeRefusal,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            size: BlockSize::new(ROW_COUNT, COLUMN_COUNT).unwrap(),
            cells: Cells::new(),
            not_loaded: BTreeSet::new(),
            undo: Vec::new(),
            revision: 7,
            protected: Vec::new(),
            sheet_protection: None,
            unlocked: None,
            rules: Vec::new(),
            pivot: None,
            spill: None,
            unsaved: BTreeSet::new(),
            unsaved_cells_max: 1_000,
            styles: BTreeMap::new(),
            has_memory: true,
            permissions: Permissions::new(Vec::new()).unwrap(),
            knows_same_rows: true,
            answer_count_max: usize::MAX,
            refusal: ChangeRefusal::NotMadeHere,
        }
    }
}

pub(in crate::edits) fn position(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

pub(in crate::edits) fn place(sheet_id: &SheetId, at: CellPos) -> Place {
    (sheet_id.as_str().to_owned(), at.row.index(), at.col.index())
}

pub(in crate::edits) fn text_of(cell: BlockCell<'_>) -> Option<String> {
    match cell {
        BlockCell::Blank => None,
        BlockCell::Formula(formula) => Some(formula.text().to_owned()),
        BlockCell::Number(_)
        | BlockCell::Text(_)
        | BlockCell::Bool(_)
        | BlockCell::Error(_)
        | BlockCell::NotLoaded => Some(format!("{cell:?}")),
    }
}

/// From what a cell holds as text. `None` when that is no number.
pub(in crate::edits) fn number_in(held: &str) -> Option<f64> {
    let digits = held.strip_prefix("Number(")?.strip_suffix(')')?;
    digits.parse().ok()
}

/// `None` for a blank cell.
pub(in crate::edits) type Content = (Place, Option<String>);

pub(in crate::edits) fn block_cells(area: &SheetArea, block: &CellBlock) -> Vec<Content> {
    let content = block.content().unwrap();

    Model::places(area)
        .map(|(place, at)| {
            let cell = content.cell(offset_in(area.area, at)).unwrap();
            (place, text_of(cell))
        })
        .collect()
}

impl Model {
    /// Understands one comparison with what a cell holds, such as `=$F2=1`.
    pub(in crate::edits) fn lock_state(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        at: CellPos,
    ) -> LockState {
        let references = self.formula_references().references_from(lock, written_at);
        let read = references[0].seen_from(at).area().unwrap().first();
        let read_place = place(sheet_id, read);
        if self.not_loaded.contains(&read_place) {
            return LockState::NotLoaded;
        }

        let wanted = lock.as_str().rsplit('=').next().unwrap();
        let held = self.cells.get(&read_place).map(String::as_str);
        match held {
            Some("Error(Na)") => LockState::Error(CellError::Na),
            Some(text) if text.starts_with("Text(") => LockState::Text,
            Some(number) if number == format!("Number({wanted}.0)") => LockState::Locked,
            _ => LockState::Open,
        }
    }

    pub(in crate::edits) fn places(
        area: &SheetArea,
    ) -> impl Iterator<Item = (Place, CellPos)> + '_ {
        cells_of(area.area).map(|at| (place(&area.sheet_id, at), at))
    }

    pub(in crate::edits) fn with(mut self, sheet: &str, at: (u32, u32), content: &str) -> Self {
        let held = (sheet.to_owned(), at.0, at.1);
        self.cells.insert(held, content.to_owned());
        self
    }

    pub(in crate::edits) fn protect(mut self, json: &str) -> Self {
        self.protected.push(from_json(json).unwrap());
        self
    }

    pub(in crate::edits) fn validate(mut self, json: &str) -> Self {
        self.rules.push(from_json(json).unwrap());
        self
    }

    /// Understands `=A1` and one comparison with a number, such as `=A1>5`. A
    /// blank cell counts as 0.
    fn rule_value(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cell: &TriedCell<'_>,
    ) -> RuleValue {
        let references = self
            .formula_references()
            .references_from(formula, written_at);
        let read = references[0].seen_from(cell.at).area().unwrap().first();
        let read_place = place(sheet_id, read);
        if self.not_loaded.contains(&read_place) {
            return RuleValue::NotLoaded;
        }

        let held = match (&cell.value, self.cells.get(&read_place)) {
            (CellInput::Number(number), _) if read == cell.at => Some(*number),
            (CellInput::Blank, _) if read == cell.at => Some(0.0),
            _ if read == cell.at => None,
            (_, None) => Some(0.0),
            (_, Some(text)) => number_in(text),
        };
        let Some(number) = held else {
            return RuleValue::Other;
        };

        let compared = formula.as_str()[1..].split_once(['=', '>']);
        let Some((_, bound)) = compared else {
            return RuleValue::Number(number);
        };
        let is_equality = formula.as_str()[1..].contains('=');
        let limit: f64 = bound.parse().unwrap();
        if is_equality && number.to_bits() == limit.to_bits() || !is_equality && number > limit {
            RuleValue::True
        } else {
            RuleValue::False
        }
    }

    /// What the change gives the cells that it touches.
    fn contents(&self, change: &Change) -> Vec<Content> {
        match change {
            Change::Cells(CellChange::Block {
                sheet,
                cells: placed,
            }) => {
                let block = placed.block();
                let area = SheetArea {
                    sheet_id: sheet.clone(),
                    area: placed.area(),
                };

                block_cells(&area, block)
            }
            Change::Cells(CellChange::ClearCells(area)) => {
                let filled = self.cells.keys().chain(&self.not_loaded);
                let cleared = filled.filter(|place| is_in(area, place));

                cleared.map(|place| (place.clone(), None)).collect()
            }
            Change::Cells(CellChange::Styles { .. }) => Vec::new(),
            Change::Move(_)
            | Change::Cells(
                CellChange::ScatteredCells { .. } | CellChange::FollowedFormulas { .. },
            )
            | Change::Document(_) => panic!("the plan of cell edits gave {change:?}"),
        }
    }

    fn make(&mut self, change: &Change) {
        if let Change::Cells(CellChange::Styles { sheet, styles }) = change {
            let of_cells = cells_of(styles.area()).zip(styles.styles());
            let changed = of_cells.filter_map(|(at, style)| Some((place(sheet, at), style?)));
            self.styles.extend(changed);
        }

        for (place, content) in self.contents(change) {
            self.not_loaded.remove(&place);
            match content {
                Some(held) => self.cells.insert(place, held),
                None => self.cells.remove(&place),
            };
        }
    }

    /// Whether a protected range closes the cell of the sheet `s1`, with the cells
    /// as they are.
    pub(in crate::edits) fn is_closed(&self, at: CellPos) -> bool {
        let sheet_id = SheetId::new("s1").unwrap();
        let mut own = self.protected.iter().filter(|range| {
            let areas = range.areas.as_slice().iter();
            areas.copied().any(|area| area.contains(at))
        });

        own.any(|range| match &range.locked_when {
            None => true,
            Some(lock) if lock.as_str() == READS_BY_ROW => true,
            Some(lock)
                if lock.as_str() == READS_THE_NEXT_ROW
                    && range.areas.first_cell().row.index() == 0 =>
            {
                true
            }
            Some(lock) => {
                let written_at = range.areas.first_cell();
                self.lock_state(&sheet_id, lock, written_at, at) != LockState::Open
            }
        })
    }

    pub(in crate::edits) fn apply_json(
        &mut self,
        edits: &str,
        options: &EditOptions,
    ) -> EditResult {
        self.apply_list(edits_from_json(edits).unwrap(), options)
    }

    /// Also checks the list first, which has to say the same and to change nothing.
    pub(in crate::edits) fn apply_list(
        &mut self,
        edits: Vec<Edit>,
        options: &EditOptions,
    ) -> EditResult {
        let before = self.clone();
        let checked = check_edits(edits.clone(), self.in_steps(), options);
        assert_eq!(*self, before, "a check leaves nothing behind");

        let result = apply_edits(edits, self.in_steps(), options);
        if self.has_memory {
            assert_eq!(checked.status, result.status);
            assert_eq!(checked.problems, result.problems);
            assert_eq!(checked.written_cells, result.written_cells);
        }
        result
    }

    pub(in crate::edits) fn check_json(
        &mut self,
        edits: &str,
        options: &EditOptions,
    ) -> EditResult {
        check_edits(edits_from_json(edits).unwrap(), self.in_steps(), options)
    }

    pub(super) fn in_steps(&mut self) -> ModelInSteps<'_> {
        ModelInSteps {
            before: self.clone(),
            model: self,
        }
    }
}

fn is_in(area: &SheetArea, (sheet, row, column): &Place) -> bool {
    area.sheet_id.as_str() == sheet && area.area.contains(position(*row, *column))
}

fn is_on(own: &Areas, areas: &[Area]) -> bool {
    let mut own_areas = own.as_slice().iter();
    own_areas.any(|cells| areas.iter().any(|area| area.intersects(*cells)))
}

impl ProtectedWorkbook for Model {
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange> {
        let is_here = sheet_id.as_str() == "s1";
        let mut ranges = self.protected.clone();
        ranges.retain(|range| is_here && is_on(&range.areas, areas));
        ranges
    }

    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection> {
        let own = self.sheet_protection.clone();
        own.filter(|_| sheet_id.as_str() == "s1")
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        let open = self.unlocked;
        open.map_or_else(
            || vec![area.area],
            |cells| area.area.without(cells).into_iter().collect(),
        )
    }

    fn permissions(&self) -> &Permissions {
        &self.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        &A1Text
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        let text = formula.as_str();
        let reads_nothing = self
            .formula_references()
            .references_from(formula, CellPos::A1)
            .is_empty();

        !reads_nothing
            && !["[", "ROW(", "INDIRECT("]
                .iter()
                .any(|part| text.contains(part))
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        let references = self
            .formula_references()
            .references_from(formula, CellPos::A1);
        let is_fixed = |end: EndFromCell| end.distance().is_none();

        self.knows_same_rows
            && references
                .iter()
                .all(|one| one.columns.into_iter().all(is_fixed))
    }

    fn first_blank_line(&self, axis: Axis) -> u32 {
        match axis {
            Axis::Row => self.size.rows,
            Axis::Column => self.size.columns,
        }
        .get()
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        cells_of(area)
            .map(|at| self.lock_state(sheet_id, lock, written_at, at))
            .take(self.answer_count_max)
            .collect()
    }
}

impl EditedWorkbook for Model {
    fn local_revision(&self) -> u32 {
        self.revision
    }

    fn sheet(&self, typed_name: &str) -> Result<EditedSheet, NoCells> {
        let (id, name) = match typed_name.to_lowercase().as_str() {
            "data" => ("s1", "Data"),
            "other" => ("s2", "Other"),
            _ => return Err(NoCells::NoSuchSheet),
        };

        let sheet = EditedSheet::new(SheetId::new(id).unwrap(), name.to_owned(), self.size);
        sheet
            .map(EditedSheet::of_fixed_size)
            .ok_or(NoCells::EmptySheet)
    }

    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet> {
        let both = ["Data", "Other"].into_iter();
        both.filter_map(|name| self.sheet(name).ok())
            .find(|sheet| sheet.sheet_id == *sheet_id)
    }

    fn object(&self, _key: &ObjectKey) -> Option<DocumentObject> {
        None
    }

    fn table_with_id(&self, _table_id: &ObjectId) -> Option<(EditedSheet, Table)> {
        None
    }

    fn new_object_id(&self) -> ObjectId {
        ObjectId::new("new").unwrap()
    }

    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<DocumentObject> {
        if sheet_id.as_str() != "s1" || object_type != ObjectType::ValidationRule {
            return Vec::new();
        }

        let mut rules = self.rules.clone();
        rules.retain(|rule| is_on(&rule.areas, areas));
        rules
            .into_iter()
            .map(|rule| OnDemandObject::ValidationRule(Box::new(rule)).into())
            .collect()
    }

    fn tables(&self, _sheet_id: &SheetId, _areas: &[Area]) -> Vec<Table> {
        Vec::new()
    }

    fn table_named(&self, _name: &str) -> Option<(EditedSheet, Table)> {
        None
    }

    fn is_table_name_taken(&self, _name: &str) -> bool {
        false
    }

    fn shows_only_numbers(&self, _cells: &SheetArea) -> Result<bool, BlockError> {
        unreachable!("there are no tables here")
    }

    fn header_texts(&self, _cells: &SheetArea) -> Result<Vec<String>, BlockError> {
        unreachable!("there are no tables here")
    }

    fn rows_to_remove(&self, _sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        RowsToRemove {
            removed: vec![rows],
            cleared: Vec::new(),
        }
    }

    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        let tried = cells.iter();
        tried
            .map(|cell| self.rule_value(sheet_id, formula, written_at, cell))
            .take(self.answer_count_max)
            .collect()
    }

    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        let references = self
            .formula_references()
            .references_from(source, written_at);
        let tried = cells.iter();

        tried
            .map(|cell| {
                let list = references[0].seen_from(cell.at).area().unwrap();
                let places: Vec<Place> = cells_of(list).map(|at| place(sheet_id, at)).collect();
                let wanted = match &cell.value {
                    CellInput::Number(number) => format!("Number({number:?})"),
                    CellInput::Text(text) => format!("Text({text:?})"),
                    CellInput::Bool(is_true) => format!("Bool({is_true})"),
                    CellInput::Blank | CellInput::Formula(_) | CellInput::Error(_) => {
                        unreachable!("a list isn't asked about {cell:?}")
                    }
                };

                if places.iter().any(|one| self.not_loaded.contains(one)) {
                    RuleAnswer::NotLoaded
                } else if places
                    .iter()
                    .any(|one| self.cells.get(one) == Some(&wanted))
                {
                    RuleAnswer::Passes
                } else {
                    RuleAnswer::Fails
                }
            })
            .collect()
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        if sheet_id.as_str() != "s1" {
            return None;
        }

        let is_hit = |cells: &Area| areas.iter().any(|area| cells.intersects(*area));
        if let Some(pivot) = self.pivot.filter(is_hit) {
            let id = ObjectId::new("p1");
            return Some(CalculatedCells::Pivot { id, area: pivot });
        }

        let has_formula = |spill: &Area| areas.iter().any(|area| area.contains(spill.first()));
        let spill = self.spill.filter(is_hit).filter(|_| is_clear)?;
        (!has_formula(&spill)).then_some(CalculatedCells::Spill { area: spill })
    }

    fn spills(&self, cells: &SheetArea) -> Vec<Area> {
        let is_here = cells.sheet_id.as_str() == "s1";
        let met = |own: &Area| is_here && own.intersects(cells.area);
        self.spill.filter(met).into_iter().collect()
    }

    fn pivots(&self, sheet_id: &SheetId) -> Vec<Area> {
        let is_here = sheet_id.as_str() == "s1";
        self.pivot.filter(|_| is_here).into_iter().collect()
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        let mut unknown = self.not_loaded.iter();
        unknown
            .find(|place| is_in(area, place))
            .map(|&(_, row, column)| Area::new(position(row, column), position(row, column)))
    }

    /// Numbers, percents and formulas. Only a percent brings a format.
    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        let refused = |_| NoTyping::Refused(self.refusal.clone());
        let number = |digits: &str| digits.parse::<f64>().map_err(refused);
        let (input, style) = if text.starts_with('=') {
            (CellInput::Formula(Cow::Owned(text.to_owned())), None)
        } else if let Some(percent) = text.strip_suffix('%') {
            (CellInput::Number(number(percent)? / 100.0), Some(9))
        } else {
            (CellInput::Number(number(text)?), None)
        };

        let area = cells.area;
        Ok(vec![TypedCells { area, input, style }])
    }

    fn styles_after(
        &self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal> {
        Ok(StyleRuns::uniform(cells.area, change.map_or(0, |_| 7)))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        block_cells(area, block)
            .into_iter()
            .all(|(place, content)| {
                !self.not_loaded.contains(&place) && self.cells.get(&place) == content.as_ref()
            })
    }

    fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        // The places are in the order of rows, then columns.
        let held = self.cells.keys().find(|held| is_in(area, held))?;
        Some(position(held.1, held.2))
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.first_content(area).is_none()
    }

    fn has_object(&self, _cells: &SheetArea, _object_type: ObjectType) -> bool {
        false
    }

    fn add_styles(&self, _styles: &[Style]) -> Result<Vec<u32>, ChangeRefusal> {
        Err(self.refusal.clone())
    }

    fn sorted_rows(&self, _rows: &SheetArea, _keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        Err(NoOrder::Refused(self.refusal.clone()))
    }

    fn copied_cells(
        &self,
        _cells: &SheetArea,
        _is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal> {
        Err(self.refusal.clone())
    }

    fn series_after(
        &self,
        _source: Area,
        _copied: &CopiedCells,
        _target: Area,
        _rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal> {
        Err(self.refusal.clone())
    }

    fn styles_after_paste(
        &self,
        _sheet_id: &SheetId,
        _pasted: &StyleRuns,
        _parts: CopiedStyles,
        _keeps_locks: bool,
    ) -> Result<StyleRuns, ChangeRefusal> {
        Err(self.refusal.clone())
    }

    /// `=@` stands for a formula with references: it says how far it moved.
    fn formula_at<'t>(
        &self,
        _sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, String> {
        if text == "=(" {
            return Err("The formula ends too early.".to_owned());
        }
        if text != "=@" || written_at == at {
            return Ok(Cow::Borrowed(text));
        }

        let rows = at.row.index() - written_at.row.index();
        let columns = at.col.index() - written_at.col.index();
        Ok(Cow::Owned(format!("=@+{rows},{columns}")))
    }

    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        let contents = changes.iter().flat_map(|own| self.contents(own.change()));
        let written: BTreeSet<Place> = contents.map(|(place, _)| place).collect();
        let unsaved = self.unsaved.union(&written).count();
        let count_max = self.unsaved_cells_max;

        if unsaved > count_max {
            let no_room = NoRoom::UnsavedCells { count_max };
            Err(ChangeRefusal::NoRoom(no_room))
        } else {
            Ok(())
        }
    }
}

/// The model while a list of edits is made.
pub(super) struct ModelInSteps<'m> {
    before: Model,
    model: &'m mut Model,
}

impl ProtectedWorkbook for ModelInSteps<'_> {
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange> {
        self.model.protected_ranges(sheet_id, areas)
    }

    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection> {
        self.model.sheet_protection(sheet_id)
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        self.model.locked_by_format(area)
    }

    fn permissions(&self) -> &Permissions {
        self.model.permissions()
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        self.model.formula_references()
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        self.model.names_all_it_reads(formula)
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        self.model.is_same_across_row(formula)
    }

    fn first_blank_line(&self, axis: Axis) -> u32 {
        self.model.first_blank_line(axis)
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        self.model.lock_states(sheet_id, lock, written_at, area)
    }
}

impl EditedWorkbook for ModelInSteps<'_> {
    fn local_revision(&self) -> u32 {
        self.model.local_revision()
    }

    fn sheet(&self, typed_name: &str) -> Result<EditedSheet, NoCells> {
        self.model.sheet(typed_name)
    }

    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet> {
        self.model.sheet_with_id(sheet_id)
    }

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject> {
        self.model.object(key)
    }

    fn table_with_id(&self, table_id: &ObjectId) -> Option<(EditedSheet, Table)> {
        self.model.table_with_id(table_id)
    }

    fn new_object_id(&self) -> ObjectId {
        self.model.new_object_id()
    }

    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<DocumentObject> {
        self.model.objects_on(sheet_id, object_type, areas)
    }

    fn tables(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<Table> {
        self.model.tables(sheet_id, areas)
    }

    fn table_named(&self, name: &str) -> Option<(EditedSheet, Table)> {
        self.model.table_named(name)
    }

    fn is_table_name_taken(&self, name: &str) -> bool {
        self.model.is_table_name_taken(name)
    }

    fn shows_only_numbers(&self, cells: &SheetArea) -> Result<bool, BlockError> {
        self.model.shows_only_numbers(cells)
    }

    fn header_texts(&self, cells: &SheetArea) -> Result<Vec<String>, BlockError> {
        self.model.header_texts(cells)
    }

    fn rows_to_remove(&self, sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        self.model.rows_to_remove(sheet_id, rows)
    }

    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        self.model.rule_values(sheet_id, formula, written_at, cells)
    }

    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        self.model.list_answers(sheet_id, source, written_at, cells)
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        self.model.fixed_cells(sheet_id, areas, is_clear)
    }

    fn spills(&self, cells: &SheetArea) -> Vec<Area> {
        self.model.spills(cells)
    }

    fn pivots(&self, sheet_id: &SheetId) -> Vec<Area> {
        self.model.pivots(sheet_id)
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        self.model.cells_not_loaded(area)
    }

    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        self.model.typed_cells(cells, text)
    }

    fn styles_after(
        &self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal> {
        self.model.styles_after(cells, change)
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        self.model.holds(area, block)
    }

    fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        self.model.first_content(area)
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.model.has_nothing(area)
    }

    fn has_object(&self, cells: &SheetArea, object_type: ObjectType) -> bool {
        self.model.has_object(cells, object_type)
    }

    fn add_styles(&self, styles: &[Style]) -> Result<Vec<u32>, ChangeRefusal> {
        self.model.add_styles(styles)
    }

    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        self.model.sorted_rows(rows, keys)
    }

    fn copied_cells(
        &self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal> {
        self.model.copied_cells(cells, is_values)
    }

    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal> {
        self.model.series_after(source, copied, target, rule)
    }

    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Result<StyleRuns, ChangeRefusal> {
        self.model
            .styles_after_paste(sheet_id, pasted, parts, keeps_locks)
    }

    fn formula_at<'t>(
        &self,
        sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, String> {
        self.model.formula_at(sheet_id, text, written_at, at)
    }

    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        self.model.check_changes(changes)
    }
}

impl EditableWorkbook for ModelInSteps<'_> {
    fn make(&mut self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        if !self.model.has_memory {
            return Err(ChangeRefusal::NoRoom(NoRoom::Memory));
        }

        for change in changes.iter().map(AllowedChange::change) {
            for (place, _) in self.model.contents(change) {
                self.model.unsaved.insert(place);
            }
            self.model.make(change);
        }
        Ok(())
    }

    fn finish(self, undo_list: UndoList) -> Result<FinishedEdit, ChangeRefusal> {
        if let Err(refusal) = self.model.check_changes(Vec::new()) {
            self.take_back();
            return Err(refusal);
        }

        if undo_list == UndoList::Added {
            self.model.undo.push(self.before.cells);
        }
        // Each list of a test has all the room.
        self.model.unsaved.clear();
        self.model.revision += 1;
        Ok(FinishedEdit {
            local_revision: self.model.revision,
            changed_objects: ObjectChanges::default(),
        })
    }

    fn take_back(self) {
        *self.model = self.before;
    }
}

pub(in crate::edits) fn skipping() -> EditOptions {
    EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    }
}

pub(in crate::edits) const TOTALS: &str =
    r#"{"id":"r1","areas":["B2:C2","B4"],"label":"Totals","permission":"finance"}"#;

pub(in crate::edits) fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(position(first.0, first.1), position(last.0, last.1))
}

pub(in crate::edits) fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"{target}","values":{values}}}"#)
}

pub(in crate::edits) fn clear(target: &str) -> String {
    format!(r#"{{"action":"clearCells","target":"{target}"}}"#)
}
