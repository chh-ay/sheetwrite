use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Col, Row};

use super::{cells_of, offset_in, plan_edits};
use crate::address::A1Reference;
use crate::cell_block::{BlockCell, BlockSize, CellBlock};
use crate::change::SheetArea;
use crate::document::tests::Random;
use crate::edits::apply::{apply_edits, check_edits, EditOptions, OnRefusedCell, Permissions};
use crate::edits::edit::edits_from_json;
use crate::edits::result::{EditResult, EditStatus};
use crate::edits::workbook::{
    CalculatedCells, CellStep, EditableWorkbook, EditedSheet, EditedWorkbook, NoRoom,
};
use crate::ids::{ObjectId, SheetId};
use crate::problem::{ProblemCode, ProblemSeverity};
use crate::protected_range::ProtectedRange;
use crate::record::from_json;
use crate::short_text::ShortText;

const ROW_COUNT: u32 = 8;
const COLUMN_COUNT: u32 = 6;

/// Sheet, row and column.
type Place = (String, u32, u32);

/// What a cell holds, as text. A blank cell isn't in the list.
type Cells = BTreeMap<Place, String>;

#[derive(Clone, Debug, PartialEq)]
struct Model {
    cells: Cells,
    not_loaded: BTreeSet<Place>,
    undo: Vec<Cells>,
    revision: u32,
    protected: Vec<ProtectedRange>,
    pivot: Option<Area>,
    spill: Option<Area>,
    unsaved_cells_max: usize,
    has_memory: bool,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            cells: Cells::new(),
            not_loaded: BTreeSet::new(),
            undo: Vec::new(),
            revision: 7,
            protected: Vec::new(),
            pivot: None,
            spill: None,
            unsaved_cells_max: 1_000,
            has_memory: true,
        }
    }
}

fn position(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn place(sheet_id: &SheetId, at: CellPos) -> Place {
    (sheet_id.as_str().to_owned(), at.row.index(), at.col.index())
}

fn text_of(cell: BlockCell<'_>) -> Option<String> {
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

/// `None` for a blank cell.
type Content = (Place, Option<String>);

fn block_cells(area: &SheetArea, block: &CellBlock) -> Vec<Content> {
    let content = block.content().unwrap();

    Model::places(area)
        .map(|(place, at)| {
            let cell = content.cell(offset_in(area.area, at)).unwrap();
            (place, text_of(cell))
        })
        .collect()
}

impl Model {
    fn places(area: &SheetArea) -> impl Iterator<Item = (Place, CellPos)> + '_ {
        cells_of(area.area).map(|at| (place(&area.sheet_id, at), at))
    }

    fn with(mut self, sheet: &str, at: (u32, u32), content: &str) -> Self {
        let held = (sheet.to_owned(), at.0, at.1);
        self.cells.insert(held, content.to_owned());
        self
    }

    fn protect(mut self, json: &str) -> Self {
        self.protected.push(from_json(json).unwrap());
        self
    }

    fn make(&mut self, step: CellStep) {
        let contents = match step {
            CellStep::Write { area, block } => block_cells(&area, &block),
            CellStep::Clear(area) => Self::places(&area)
                .map(|(place, _)| (place, None))
                .collect(),
        };

        for (place, content) in contents {
            self.not_loaded.remove(&place);
            match content {
                Some(held) => self.cells.insert(place, held),
                None => self.cells.remove(&place),
            };
        }
    }

    fn is_closed(&self, at: CellPos) -> bool {
        let areas = self
            .protected
            .iter()
            .flat_map(|range| range.areas.as_slice());
        areas.copied().any(|area| area.contains(at))
    }

    fn apply_json(&mut self, edits: &str, options: &EditOptions) -> EditResult {
        apply_edits(edits_from_json(edits).unwrap(), self, options)
    }
}

impl EditedWorkbook for Model {
    fn local_revision(&self) -> u32 {
        self.revision
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        let (id, name) = match typed_name.to_lowercase().as_str() {
            "data" => ("s1", "Data"),
            "other" => ("s2", "Other"),
            _ => return None,
        };

        Some(EditedSheet {
            sheet_id: SheetId::new(id).unwrap(),
            name: name.to_owned(),
            size: BlockSize::new(ROW_COUNT, COLUMN_COUNT).unwrap(),
        })
    }

    fn protected_ranges(&self, sheet_id: &SheetId) -> Vec<&ProtectedRange> {
        let is_here = sheet_id.as_str() == "s1";
        self.protected.iter().filter(|_| is_here).collect()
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
            let id = ObjectId::new("p1").unwrap();
            return Some(CalculatedCells::Pivot { id, area: pivot });
        }

        let has_formula = |spill: &Area| areas.iter().any(|area| area.contains(spill.first()));
        let spill = self.spill.filter(is_hit).filter(|_| is_clear)?;
        (!has_formula(&spill)).then_some(CalculatedCells::Spill { area: spill })
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        Self::places(area)
            .find(|(place, _)| self.not_loaded.contains(place))
            .map(|(_, at)| Area::new(at, at))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        block_cells(area, block)
            .into_iter()
            .all(|(place, content)| {
                !self.not_loaded.contains(&place) && self.cells.get(&place) == content.as_ref()
            })
    }

    fn is_blank(&self, area: &SheetArea) -> bool {
        Self::places(area)
            .all(|(place, _)| !self.not_loaded.contains(&place) && !self.cells.contains_key(&place))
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

    fn check_room(&self, steps: &[CellStep]) -> Result<(), NoRoom> {
        let changed: BTreeSet<Place> = steps
            .iter()
            .map(CellStep::area)
            .flat_map(Self::places)
            .map(|(place, _)| place)
            .collect();
        let count_max = self.unsaved_cells_max;

        if changed.len() > count_max {
            Err(NoRoom::UnsavedCells { count_max })
        } else {
            Ok(())
        }
    }
}

impl EditableWorkbook for Model {
    fn apply(&mut self, steps: Vec<CellStep>) -> Result<(), NoRoom> {
        if !self.has_memory {
            return Err(NoRoom::Memory);
        }

        self.undo.push(self.cells.clone());
        self.revision += 1;
        for step in steps {
            self.make(step);
        }

        Ok(())
    }
}

fn skipping() -> EditOptions {
    EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    }
}

fn with_permission(permission: &str) -> EditOptions {
    let given = from_json::<ShortText>(&format!("\"{permission}\"")).unwrap();
    EditOptions {
        permissions: Permissions::new(vec![given]).unwrap(),
        ..EditOptions::default()
    }
}

/// The code, the edit and the place of a problem.
type Reported = (ProblemCode, Option<u32>, String);

fn problems(result: &EditResult) -> Vec<Reported> {
    let list = result.problems.as_slice().iter();
    list.map(|problem| {
        let location = problem.location.as_ref().map(ToString::to_string);
        (
            problem.code,
            problem.edit_index,
            location.unwrap_or_default(),
        )
    })
    .collect()
}

fn written(result: &EditResult) -> Vec<String> {
    let cells = result.effects.written_cells.as_slice().iter();
    cells.map(ToString::to_string).collect()
}

const TOTALS: &str =
    r#"{"id":"r1","areas":["B2:C2","B4"],"label":"Totals","permission":"finance"}"#;

#[test]
fn writes_rows_one_value_and_a_formula_that_follows_its_cells() {
    let mut model = Model::default();
    let result = model.apply_json(
        r#"[
            {"action":"writeCells","target":"data!A1","values":[[2,"=A1*2"],["a",true]]},
            {"action":"writeCells","target":"Other!B1:C2","values":"=@"},
            {"action":"writeCells","target":"Other!A1:A2,A4","values":{"text":"=x"}}
        ]"#,
        &EditOptions::default(),
    );

    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(result.was_applied, Some(true));
    assert_eq!(result.local_revision, 8);
    assert_eq!(
        written(&result),
        ["Data!A1:B2", "Other!B1:C2", "Other!A1:A2", "Other!A4"]
    );

    let held = |sheet: &str, row, column| {
        let content = model.cells.get(&(sheet.to_owned(), row, column));
        content.map_or("", String::as_str)
    };
    assert_eq!(held("s1", 0, 0), "Number(2.0)");
    assert_eq!(held("s1", 0, 1), "=A1*2");
    assert_eq!(held("s1", 1, 0), "Text(\"a\")");
    assert_eq!(held("s1", 1, 1), "Bool(true)");
    assert_eq!(held("s2", 0, 1), "=@");
    assert_eq!(held("s2", 1, 2), "=@+1,1");
    assert_eq!(held("s2", 3, 0), "Text(\"=x\")");
}

fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(position(first.0, first.1), position(last.0, last.1))
}

fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"{target}","values":{values}}}"#)
}

fn clear(target: &str) -> String {
    format!(r#"{{"action":"clearCells","target":"{target}"}}"#)
}

/// Whatever is asked about protected cells, the good edit before the refused one
/// isn't made either.
fn assert_refused(model: &Model, edit: &str, code: ProblemCode, location: &str) {
    let good = write("Data!D7", "5");

    for options in [EditOptions::default(), skipping()] {
        let mut edited = model.clone();
        let result = edited.apply_json(&format!("[{good},{edit}]"), &options);

        assert_eq!(result.status, EditStatus::Refused, "{edit}");
        assert_eq!(result.was_applied, Some(false), "{edit}");
        assert_eq!(
            problems(&result),
            [(code, Some(1), location.to_owned())],
            "{edit}"
        );
        assert!(written(&result).is_empty(), "{edit}");
        assert_eq!(&edited, model, "{edit}");
    }
}

#[test]
fn refuses_a_wrong_place_size_or_formula() {
    for (target, values, code, location) in [
        ("A1", "1", ProblemCode::InvalidAddress, "A1"),
        ("Gone!A1", "1", ProblemCode::SheetNotFound, "Gone!A1"),
        ("Data!A9", "1", ProblemCode::OutsideSheet, "Data!A9"),
        ("Data!G:G", "1", ProblemCode::OutsideSheet, "Data!G:G"),
        (
            "Data!F8",
            "[[1,2]]",
            ProblemCode::OutsideSheet,
            "Data!F8:G8",
        ),
        (
            "Data!XFD1",
            "[[1,2]]",
            ProblemCode::OutsideSheet,
            "Data!XFD1",
        ),
        (
            "Data!A1:B2",
            "[[1,2]]",
            ProblemCode::InvalidEdit,
            "Data!A1:B2",
        ),
        (
            "Data!A1,B2",
            "[[1]]",
            ProblemCode::InvalidEdit,
            "Data!A1,B2",
        ),
        (
            "Data!B2",
            r#"[["=("]]"#,
            ProblemCode::FormulaSyntax,
            "Data!B2",
        ),
    ] {
        assert_refused(&Model::default(), &write(target, values), code, location);
    }
}

#[test]
fn refuses_to_change_calculated_cells_and_to_clear_unknown_ones() {
    let with_pivot = Model {
        pivot: Some(area((2, 2), (4, 4))),
        ..Model::default()
    };
    let output = "Data!C3:E5";
    assert_refused(
        &with_pivot,
        &write("Data!C3", "1"),
        ProblemCode::PivotOutput,
        output,
    );
    assert_refused(
        &with_pivot,
        &clear("Data!A1:F8"),
        ProblemCode::PivotOutput,
        output,
    );

    let with_spill = Model {
        spill: Some(area((2, 2), (4, 2))),
        ..Model::default()
    };
    assert_refused(
        &with_spill,
        &clear("Data!C4"),
        ProblemCode::SplitsSpill,
        "Data!C3:C5",
    );

    let loading = Model {
        not_loaded: BTreeSet::from([("s1".to_owned(), 1, 1)]),
        ..Model::default()
    };
    assert_refused(
        &loading,
        &clear("Data!A1:C3"),
        ProblemCode::NotLoaded,
        "Data!B2",
    );
}

/// Two edits can fit alone and not together, and memory can end at any time.
#[test]
fn refuses_edits_that_there_is_no_room_for() {
    let small = Model {
        unsaved_cells_max: 3,
        ..Model::default()
    };
    let without_memory = Model {
        has_memory: false,
        ..Model::default()
    };
    let edits = format!(
        "[{},{}]",
        write("Data!A2:B2", "1"),
        write("Data!A3:B3", "1")
    );

    for model in [&small, &without_memory] {
        let mut edited = model.clone();
        let result = edited.apply_json(&edits, &EditOptions::default());

        assert_eq!(result.status, EditStatus::Refused);
        assert_eq!(result.was_applied, Some(false));
        assert!(written(&result).is_empty());
        assert_eq!(
            problems(&result),
            [(ProblemCode::NoRoom, None, String::new())]
        );
        assert_eq!(&edited, model);
    }
}

#[test]
fn the_number_of_cells_is_checked_before_they_are_made() {
    struct Huge(Model);

    impl EditedWorkbook for Huge {
        fn local_revision(&self) -> u32 {
            self.0.local_revision()
        }

        fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
            let size = BlockSize::new(1_048_576, 16_384).unwrap();
            self.0
                .sheet(typed_name)
                .map(|sheet| EditedSheet { size, ..sheet })
        }

        fn protected_ranges(&self, sheet_id: &SheetId) -> Vec<&ProtectedRange> {
            self.0.protected_ranges(sheet_id)
        }

        fn fixed_cells(
            &self,
            _sheet_id: &SheetId,
            _areas: &[Area],
            _is_clear: bool,
        ) -> Option<CalculatedCells> {
            None
        }

        fn cells_not_loaded(&self, _area: &SheetArea) -> Option<Area> {
            None
        }

        fn holds(&self, _area: &SheetArea, _block: &CellBlock) -> bool {
            false
        }

        fn is_blank(&self, _area: &SheetArea) -> bool {
            false
        }

        fn formula_at<'t>(
            &self,
            _sheet_id: &SheetId,
            text: &'t str,
            _written_at: CellPos,
            _at: CellPos,
        ) -> Result<Cow<'t, str>, String> {
            Ok(Cow::Borrowed(text))
        }

        fn check_room(&self, _steps: &[CellStep]) -> Result<(), NoRoom> {
            Ok(())
        }
    }

    let check = |edits: &str| {
        let list = edits_from_json(edits).unwrap();
        check_edits(list, &Huge(Model::default()), &EditOptions::default())
    };

    let whole_sheet = check(r#"[{"action":"writeCells","target":"Data!A:XFD","values":1}]"#);
    let too_many = |edit| {
        let reported = (ProblemCode::TooManyCells, Some(edit));
        move |result: &EditResult| {
            let first = &problems(result)[0];
            assert_eq!((first.0, first.1), reported);
        }
    };
    too_many(0)(&whole_sheet);

    // Together they are too many: 1 million and 19.5 million.
    let two = check(
        r#"[{"action":"writeCells","target":"Data!A1:A1000000","values":1},
            {"action":"writeCells","target":"Data!B1:U975000","values":1}]"#,
    );
    too_many(1)(&two);

    let cleared = check(r#"[{"action":"clearCells","target":"Data!A:XFD"}]"#);
    assert_eq!(cleared.status, EditStatus::Changed);
}

#[test]
fn a_protected_range_refuses_the_list_or_only_its_cells() {
    let edit = r#"[{"action":"writeCells","target":"Data!A1:C4","values":1}]"#;
    let model = Model::default().protect(TOTALS);

    let mut refused = model.clone();
    let result = refused.apply_json(edit, &EditOptions::default());
    let places = [
        (ProblemCode::Protected, Some(0), "Data!B2:C2".to_owned()),
        (ProblemCode::Protected, Some(0), "Data!B4".to_owned()),
    ];
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(problems(&result), places);
    assert_eq!(refused, model);

    let problem = &result.problems.as_slice()[1];
    assert_eq!(problem.severity, ProblemSeverity::Error);
    assert_eq!(problem.message, "Data!B4 is in the protected range Totals.");
    assert_eq!(
        problem.hint,
        "Write outside Data!B4, or add \"finance\" to the workbook's permissions."
    );
    assert_eq!(
        problem.object.as_ref().unwrap().name.as_deref(),
        Some("Totals")
    );

    let mut skipped = model.clone();
    let partly = skipped.apply_json(edit, &skipping());
    assert_eq!(partly.status, EditStatus::Changed);
    assert_eq!(problems(&partly), places);
    let mut left_out = partly.problems.as_slice().iter();
    assert!(left_out.all(|problem| problem.severity == ProblemSeverity::Warning));
    assert_eq!(skipped.cells.len(), 9);

    let mut allowed = model;
    let whole = allowed.apply_json(edit, &with_permission("finance"));
    assert_eq!(whole.status, EditStatus::Changed);
    assert!(problems(&whole).is_empty());
    assert_eq!(allowed.cells.len(), 12);
}

#[test]
fn a_range_without_a_permission_is_closed_to_everyone() {
    let mut model = Model::default().protect(r#"{"id":"r1","areas":["A1"]}"#);
    let edit = r#"[{"action":"clearCells","target":"Data!A1"}]"#;

    let result = model.apply_json(edit, &with_permission("finance"));
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(
        result.problems.as_slice()[0].hint,
        "Write outside Data!A1. The range has no permission, so nobody can change it."
    );
}

#[test]
fn an_edit_that_changes_nothing_says_so() {
    let model = Model::default().with("s1", (0, 0), "Number(1.0)");

    let mut same = model.clone();
    let blank = r#"{"action":"clearCells","target":"Data!B:F"}"#;
    let result = same.apply_json(
        &format!("[{},{blank}]", write("Data!A1", "1")),
        &EditOptions::default(),
    );
    assert_eq!(result.status, EditStatus::Unchanged);
    assert_eq!(result.was_applied, Some(false));
    assert_eq!(
        problems(&result),
        [
            (ProblemCode::NoChange, Some(0), "Data!A1".to_owned()),
            (ProblemCode::NoChange, Some(1), "Data!B:F".to_owned()),
        ]
    );
    assert_eq!(same, model);

    // The second edit repeats what the cell holds now, but not what the first
    // one leaves there.
    let mut back = model.clone();
    let there_and_back = format!("[{},{}]", write("Data!A1", "2"), write("Data!A1", "1"));
    let result = back.apply_json(&there_and_back, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(back.cells, model.cells);
}

#[test]
fn writing_over_a_cell_that_is_not_loaded_always_counts() {
    let mut model = Model {
        not_loaded: BTreeSet::from([("s1".to_owned(), 0, 0)]),
        ..Model::default()
    };

    // Taken for blank, it would hold this already.
    let edit = r#"[{"action":"writeCells","target":"Data!A1","values":null}]"#;
    let result = model.apply_json(edit, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
    assert!(model.not_loaded.is_empty());
}

#[test]
fn a_whole_column_or_row_ends_with_the_sheet() {
    let mut model = Model::default();
    let edits = format!(
        "[{},{},{}]",
        write("Data!B:B", "1"),
        write("Data!3:3", "2"),
        clear("Data!A7:C20")
    );

    let result = model.apply_json(&edits, &EditOptions::default());
    assert_eq!(written(&result), ["Data!B1:B8", "Data!A3:F3", "Data!A7:C8"]);
    assert_eq!(model.cells.len(), 6 + 6 - 1);
}

#[test]
fn no_values_change_nothing() {
    let model = Model::default().with("s1", (0, 0), "Number(1.0)");
    let mut edited = model.clone();

    let result = edited.apply_json(
        &format!("[{}]", write("Data!A1", "[]")),
        &EditOptions::default(),
    );
    assert_eq!(result.status, EditStatus::Unchanged);
    assert_eq!(
        problems(&result),
        [(ProblemCode::NoChange, Some(0), "Data!A1".to_owned())]
    );
    assert_eq!(edited, model);
}

/// A short edit must not take a gigabyte.
#[test]
fn one_value_is_stored_once_for_all_its_cells() {
    let text_count = |values: &str| {
        let edits = format!("[{}]", write("Data!A1:F8", values));
        let options = EditOptions::default();
        let plan = plan_edits(
            edits_from_json(&edits).unwrap(),
            &Model::default(),
            &options,
        );
        let CellStep::Write { block, .. } = &plan.steps[0] else {
            panic!("a write");
        };

        let cells = block.content().unwrap().columns().flatten();
        let texts: BTreeSet<_> = cells
            .map(|cell| match cell {
                BlockCell::Text(text) => text.as_ptr(),
                BlockCell::Formula(formula) => formula.text().as_ptr(),
                BlockCell::Blank
                | BlockCell::Number(_)
                | BlockCell::Bool(_)
                | BlockCell::Error(_)
                | BlockCell::NotLoaded => panic!("{cell:?}"),
            })
            .collect();
        texts.len()
    };

    assert_eq!(text_count("\"a long text\""), 1);
    assert_eq!(text_count("\"=1+1\""), 1);
    assert_eq!(text_count("\"=@\""), 48);
}

#[test]
fn a_spill_can_be_cleared_through_several_areas() {
    let mut model = Model {
        spill: Some(area((0, 0), (4, 0))),
        ..Model::default().with("s1", (0, 0), "=@")
    };

    let edits = format!("[{}]", clear("Data!A2:A5,Data!A1"));
    let result = model.apply_json(&edits, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
}

/// What a list of edits does, worked out one cell at a time.
#[derive(Default)]
struct Expected {
    cells: Cells,
    /// Cells of protected ranges that an edit names.
    skipped: BTreeSet<Place>,
    /// An edit would change a pivot table, or has a formula that can't be read.
    has_fault: bool,
    /// Some allowed cell of some edit differed from what it held then.
    has_change: bool,
    /// Edits on cells that no other edit names, which hold all of it already.
    without_change: BTreeSet<u32>,
    /// Edits that aren't in the list above for certain.
    with_change: BTreeSet<u32>,
}

struct RandomEdit {
    json: String,
    sheet_id: &'static str,
    /// As written; it can go past the end of the sheet.
    area: Area,
    is_clear: bool,
    /// Row by row; one entry when every cell gets the same.
    values: Vec<&'static str>,
}

/// A blank cell, two numbers, a formula with references, and sometimes one that
/// can't be read.
fn random_value(random: &mut Random) -> &'static str {
    match random.below(60) {
        0..=14 => "null",
        15..=34 => "1",
        35..=49 => "2",
        50..=58 => "\"=@\"",
        _ => "\"=(\"",
    }
}

impl RandomEdit {
    fn new(random: &mut Random) -> Self {
        let (sheet_id, name) = if random.below(5) == 0 {
            ("s2", "Other")
        } else {
            ("s1", "Data")
        };
        let first = (random.below(ROW_COUNT), random.below(COLUMN_COUNT));
        let size = (random.below(4), random.below(4));
        let is_whole_column = random.below(8) == 0;
        let is_clear = random.below(4) == 0;
        let is_one_value = is_whole_column || random.below(3) == 0;

        let last_column = (first.1 + size.1).min(COLUMN_COUNT - 1);
        let last_row = (first.0 + size.0).min(ROW_COUNT - 1);
        let area = match (is_whole_column, is_clear) {
            (true, _) => area((0, first.1), (1_048_575, last_column)),
            (false, true) => area(first, (first.0 + size.0, first.1 + size.1)),
            (false, false) => area(first, (last_row, last_column)),
        };
        let target = A1Reference::new(Some(name), area);

        if is_clear {
            return Self {
                json: clear(&target.to_string()),
                sheet_id,
                area,
                is_clear,
                values: Vec::new(),
            };
        }

        let column_count = last_column - first.1 + 1;
        let count = if is_one_value {
            1
        } else {
            (last_row - first.0 + 1) * column_count
        };
        let values: Vec<_> = (0..count).map(|_| random_value(random)).collect();
        let values_json = if is_one_value {
            values.concat()
        } else {
            let chunks = values.chunks(usize_from_u32(column_count));
            let rows: Vec<_> = chunks.map(|row| format!("[{}]", row.join(","))).collect();
            format!("[{}]", rows.join(","))
        };

        Self {
            json: write(&target.to_string(), &values_json),
            sheet_id,
            area,
            is_clear,
            values,
        }
    }

    fn cells(&self) -> impl Iterator<Item = CellPos> + '_ {
        let sheet = area((0, 0), (ROW_COUNT - 1, COLUMN_COUNT - 1));
        cells_of(sheet).filter(|&at| self.area.contains(at))
    }

    /// `Err` for a formula that can't be read.
    fn content_at(&self, at: CellPos) -> Result<Option<String>, ()> {
        let first = self.area.first();
        let column_count = self.area.last().col.index() - first.col.index() + 1;
        let row = at.row.index() - first.row.index();
        let column = at.col.index() - first.col.index();

        let value = match self.values.as_slice() {
            _ if self.is_clear => "null",
            [one] => one,
            all => all[usize_from_u32(row * column_count + column)],
        };
        let is_moved = self.values.len() == 1 && (row, column) != (0, 0);
        match value {
            "null" => Ok(None),
            "\"=@\"" if is_moved => Ok(Some(format!("=@+{row},{column}"))),
            "\"=@\"" => Ok(Some("=@".to_owned())),
            "\"=(\"" => Err(()),
            number => Ok(Some(format!("Number({number}.0)"))),
        }
    }
}

fn expected(model: &Model, edits: &[RandomEdit]) -> Expected {
    let mut expected = Expected {
        cells: model.cells.clone(),
        ..Expected::default()
    };
    let mut named = BTreeSet::new();

    for (index, edit) in (0..).zip(edits) {
        let sheet_id = SheetId::new(edit.sheet_id).unwrap();
        let mut holds_all = true;
        let mut is_first_on_cells = true;

        for at in edit.cells() {
            let place = place(&sheet_id, at);
            is_first_on_cells &= named.insert(place.clone());

            if edit.sheet_id == "s1" && model.is_closed(at) {
                expected.skipped.insert(place);
                holds_all = false;
                continue;
            }

            let is_in_pivot = model.pivot.is_some_and(|pivot| pivot.contains(at));
            let Ok(content) = edit.content_at(at) else {
                expected.has_fault = true;
                continue;
            };
            expected.has_fault |= edit.sheet_id == "s1" && is_in_pivot;

            let is_there = expected.cells.get(&place) == content.as_ref();
            holds_all &= is_there;
            expected.has_change |= !is_there;
            match content {
                Some(held) => expected.cells.insert(place, held),
                None => expected.cells.remove(&place),
            };
        }

        match (holds_all, is_first_on_cells) {
            (false, _) => expected.with_change.insert(index),
            (true, true) => expected.without_change.insert(index),
            (true, false) => false,
        };
    }

    expected
}

fn random_model(random: &mut Random) -> Model {
    let mut model = Model::default();
    for _ in 0..random.below(40) {
        let sheet = if random.below(4) == 0 { "s2" } else { "s1" };
        let at = (random.below(ROW_COUNT), random.below(COLUMN_COUNT));
        let content = ["Number(1.0)", "Number(1.0)", "Number(2.0)", "=@"];
        let place = usize_from_u32(random.below(4));
        model = model.with(sheet, at, content[place]);
    }

    if random.below(3) > 0 {
        let other = r#"{"id":"r2","areas":["C1:C3","E5:F8"]}"#;
        model = model.protect(TOTALS).protect(other);
    }
    // One inside a protected range, and one partly outside.
    model.pivot = match random.below(8) {
        0 => Some(area((4, 4), (5, 5))),
        1 => Some(area((1, 1), (1, 3))),
        _ => None,
    };

    model
}

/// The cells that the result names as protected.
fn skipped_places(result: &EditResult) -> BTreeSet<Place> {
    let sheet_id = SheetId::new("s1").unwrap();
    let skipped = result.problems.as_slice().iter();

    skipped
        .filter(|problem| problem.code == ProblemCode::Protected)
        .flat_map(|problem| problem.location.as_ref().unwrap().areas())
        .flat_map(|area| cells_of(*area))
        .map(|at| place(&sheet_id, at))
        .collect()
}

fn assert_as_expected(
    model: &Model,
    json: &str,
    expected: &Expected,
    options: &EditOptions,
) -> EditStatus {
    let mut edited = model.clone();
    let checked = check_edits(edits_from_json(json).unwrap(), &edited, options);
    let result = edited.apply_json(json, options);

    // A refused list leaves the undo list and the revision alone too.
    let is_skipping = options.on_refused_cell == OnRefusedCell::Skip;
    let is_refused = expected.has_fault || !is_skipping && !expected.skipped.is_empty();
    let status = match (is_refused, expected.has_change) {
        (true, _) => EditStatus::Refused,
        (false, true) => EditStatus::Changed,
        (false, false) => EditStatus::Unchanged,
    };
    assert_eq!(result.status, status, "{json}");
    if status == EditStatus::Changed {
        assert_eq!(edited.cells, expected.cells, "{json}");
        assert_eq!((edited.undo.len(), edited.revision), (1, 8), "{json}");
    } else {
        assert_eq!(&edited, model, "{json}");
    }

    if !is_refused {
        assert_eq!(skipped_places(&result), expected.skipped, "{json}");

        let reported = result.problems.as_slice().iter();
        let unchanged: BTreeSet<u32> = reported
            .filter(|problem| problem.code == ProblemCode::NoChange)
            .filter_map(|problem| problem.edit_index)
            .collect();
        assert!(unchanged.is_superset(&expected.without_change), "{json}");
        assert!(unchanged.is_disjoint(&expected.with_change), "{json}");
    }

    // The check gave the same answer beforehand.
    assert_eq!(checked.status, result.status, "{json}");
    assert_eq!(checked.problems, result.problems, "{json}");
    assert_eq!(checked.effects, result.effects, "{json}");

    status
}

#[test]
fn random_lists_do_what_their_cells_do_one_by_one() {
    let mut random = Random(20_261_222);
    let mut seen = Vec::new();

    for _ in 0..10_000 {
        let model = random_model(&mut random);
        let edits: Vec<RandomEdit> = (0..=random.below(4))
            .map(|_| RandomEdit::new(&mut random))
            .collect();
        let list: Vec<&str> = edits.iter().map(|edit| edit.json.as_str()).collect();
        let json = format!("[{}]", list.join(","));
        let expected = expected(&model, &edits);

        for options in [EditOptions::default(), skipping()] {
            seen.push(assert_as_expected(&model, &json, &expected, &options));
        }
    }

    for status in [
        EditStatus::Changed,
        EditStatus::Unchanged,
        EditStatus::Refused,
    ] {
        let count = seen.iter().filter(|&&one| one == status).count();
        assert!(count > 100, "{status:?} came up {count} times");
    }
}
