use std::borrow::Cow;

use sheetwrite_base::{Area, CellError, CellPos, Lines};

use crate::block_area::area_of_block;
use crate::cell_block::{BlockSize, CellBlock};
use crate::change::{Change, ChangeRefusal};
use crate::document::RowsToRemove;
use crate::edits::allowed_change::AllowedChange;
use crate::edits::apply::Permissions;
use crate::edits::cell_input::CellInput;
use crate::edits::copied_parts::{CopiedStyles, CopyOperation};
use crate::edits::edit::FillRule;
use crate::formula::{Formula, FormulaReferences};
use crate::frozen_panes::FrozenPanes;
use crate::ids::{ObjectId, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::sheet_protection::SheetProtection;
use crate::sheet_settings::SettingsChange;
use crate::sort_keys::SortKeys;
use crate::sorted_rows::RowOrder;
use crate::style::{Font, Style};
use crate::style_runs::StyleRuns;
use crate::table::Table;
use crate::tabs::Tabs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditedSheet {
    pub sheet_id: SheetId,
    /// As its tab shows it.
    pub name: String,
    /// From A1 to its last cell.
    pub cells: Area,
}

impl EditedSheet {
    /// `None` for a sheet larger than Excel's.
    #[must_use]
    pub fn new(sheet_id: SheetId, name: String, size: BlockSize) -> Option<Self> {
        let cells = area_of_block(CellPos::A1, size)?;
        Some(Self {
            sheet_id,
            name,
            cells,
        })
    }
}

/// Calculated cells that an edit can't change one by one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalculatedCells {
    Pivot {
        /// `None` while the document doesn't hold the pivot.
        id: Option<ObjectId>,
        area: Area,
    },
    /// What a formula spills into these cells, its own cell included.
    Spill { area: Area },
}

/// What the lock of a protected range says about a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockState {
    /// The formula gives FALSE, 0 or nothing.
    Open,
    /// It gives TRUE or another number.
    Locked,
    /// It gives a text, which says neither.
    Text,
    Error(CellError),
    /// It reads a cell that isn't loaded from the data source.
    NotLoaded,
}

/// A cell and the value that an edit writes to it.
#[derive(Clone, Debug, PartialEq)]
pub struct TriedCell<'v> {
    pub at: CellPos,
    pub value: CellInput<'v>,
}

/// Why nobody can type into cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoTyping {
    /// This workbook can't read typed texts.
    NotHere,
    /// The number locale of a column that nobody has passed: `1,5` is another number in each.
    UnknownLocale(String),
}

/// What a copy of some cells takes along.
#[derive(Clone, Debug)]
pub struct CopiedCells {
    pub content: CellBlock,
    /// The style that each cell shows, also where that is the one of its column.
    pub styles: StyleRuns,
    /// For each column, the style that its cells without one of their own show.
    pub column_styles: Vec<u32>,
}

/// The two sides of an operation in one cell.
#[derive(Clone, Debug)]
pub struct Operands<'c> {
    /// `None` for a formula, which takes the number on the right into its text.
    pub left: Option<f64>,
    /// No formula.
    pub right: CellInput<'c>,
}

/// Cells in which a typed text makes the same.
#[derive(Clone, Debug, PartialEq)]
pub struct TypedCells {
    pub area: Area,
    pub input: CellInput<'static>,
    /// The number of the format that shows it as typed. `None` keeps the cells' own.
    pub style: Option<u32>,
}

/// The result of a formula in a validation rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RuleValue {
    Number(f64),
    True,
    False,
    /// A text, an error or nothing.
    Other,
    NotLoaded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleAnswer {
    Passes,
    Fails,
    /// It depends on a cell that isn't loaded from the data source.
    NotLoaded,
}

#[derive(Debug)]
pub struct FinishedEdit {
    pub local_revision: u32,
    /// Those that changed, as they are now.
    pub changed_objects: ObjectChanges,
}

/// Why rows can't be sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoOrder {
    /// Merged cells don't divide the rows into records of one size.
    MergedCells,
    /// This workbook can't sort.
    NotHere,
}

/// How the references of a copied formula follow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follows {
    Along,
    /// With rows for columns, as in a transposed copy.
    Turned,
}

/// Whether an edit goes into the list of what the user can undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoList {
    Added,
    /// The edit used a permission that the user doesn't have, so the user couldn't
    /// undo it.
    LeftOut,
}

/// What it takes to say which cells protected ranges close. It changes nothing.
pub trait ProtectedWorkbook {
    /// Those with a cell in one of the areas.
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange>;

    /// Whether the structure of the workbook is protected.
    fn locks_sheets(&self) -> bool;

    /// `None` for a sheet that isn't protected as a whole.
    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection>;

    /// The parts of the area that their format locks, as it does without a format. Asked
    /// only on a protected sheet.
    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area>;

    /// Those of the person or the program that uses the workbook.
    fn permissions(&self) -> &Permissions;

    fn formula_references(&self) -> &dyn FormulaReferences;

    /// Whether the references in the formula are all that it reads, and nothing else
    /// in it depends on the cell it is in. `false` for a name, a table, several
    /// sheets, another workbook, a formula that can't be read, and functions such
    /// as `INDIRECT`, `OFFSET`, `ROW` and `COLUMN`. When in doubt, it is `false`:
    /// a lock then closes all cells of its range. So answer from a list of the
    /// functions that are safe, and a new one is `false` until someone adds it.
    fn names_all_it_reads(&self, formula: &Formula) -> bool;

    /// Whether the formula says the same for all cells of a row. `false` is right
    /// for any formula, and slower.
    fn is_same_across_row(&self, formula: &Formula) -> bool;

    /// What the formula of a lock, written for `written_at`, says about each cell
    /// of the area, down each column and then from left to right.
    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState>;
}

/// What planning asks of a workbook. It changes nothing.
pub trait EditedWorkbook: ProtectedWorkbook {
    fn local_revision(&self) -> u32;

    /// By the name as someone typed it, in capital or small letters.
    fn sheet(&self, typed_name: &str) -> Option<EditedSheet>;

    fn tabs(&self) -> Tabs;

    /// Another one each time.
    fn new_sheet_id(&self) -> SheetId;

    fn frozen_panes(&self, sheet_id: &SheetId) -> FrozenPanes;

    /// Of the workbook's plain style. Widths of columns count in its digits.
    fn plain_font(&self) -> Font;

    /// Whether the change would leave the settings of the sheet as they are.
    fn has_settings(&self, sheet_id: &SheetId, change: &SettingsChange) -> bool;

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject>;

    /// Another one each time.
    fn new_object_id(&self) -> ObjectId;

    /// Those with a cell in one of the areas.
    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<DocumentObject>;

    /// Those with a cell in one of the areas.
    fn tables(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<Table>;

    /// See [`crate::Document::rows_to_remove`].
    fn rows_to_remove(&self, sheet_id: &SheetId, rows: Lines) -> RowsToRemove;

    /// What the formula of a rule, written for `written_at`, gives in each of the
    /// cells, as if that cell already held its new value.
    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue>;

    /// Whether each new value is in the list that `source` names, a range or a name.
    /// Values compare as texts without regard to case, and a source that names no
    /// cells has none.
    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer>;

    /// Cells of the areas that writing to them, or clearing them, may not change.
    /// All areas of a clear come together: with its formula, a spill can go.
    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells>;

    /// What each pivot table of the sheet fills.
    fn pivots(&self, sheet_id: &SheetId) -> Vec<Area>;

    /// The areas of more than one cell that one formula fills, if they meet the cells.
    fn spills(&self, cells: &SheetArea) -> Vec<Area>;

    /// Those with a cell in the area.
    fn merges(&self, cells: &SheetArea) -> Vec<Area>;

    /// The first cells of the area that aren't loaded from the data source.
    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area>;

    /// Whether the cells hold exactly this. A cell that isn't loaded holds
    /// nothing we know, so the answer is `false`.
    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool;

    /// The first cell, row by row, that holds something itself. What a spill shows isn't
    /// in the cell. Cells that aren't loaded count as blank.
    fn first_content(&self, area: &SheetArea) -> Option<CellPos>;

    /// Neither content of a cell, nor a sparkline, a note, a link or a merge that has all its
    /// cells there.
    fn has_nothing(&self, area: &SheetArea) -> bool;

    /// Whether an object of the type goes with the cells, as [`Objects::go_with`] says.
    ///
    /// [`Objects::go_with`]: crate::objects::Objects::go_with
    fn has_object(&self, cells: &SheetArea, object_type: ObjectType) -> bool;

    /// The numbers of the styles in this workbook, with [`StyleId::NOT_LISTED`] for
    /// `None`. No numbers where cells can't get styles.
    ///
    /// [`StyleId::NOT_LISTED`]: crate::style::StyleId::NOT_LISTED
    fn add_styles(&self, styles: &[Option<Style>]) -> Option<Vec<u32>>;

    /// The rows in the order of the keys, without a header.
    ///
    /// # Errors
    ///
    /// Why there is no such order.
    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder>;

    /// What the text makes in the cells, which depends on the number format that each
    /// shows.
    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping>;

    /// The styles of the cells after a change of what they show, or without a style of
    /// their own. `None` where cells can't get styles.
    fn styles_after(&self, cells: &SheetArea, change: Option<&Style>) -> Option<StyleRuns>;

    /// The cells are loaded. Without `is_values`, a cell that only shows a part of a spill
    /// comes as blank. `None` where cells can't be copied.
    fn copied_cells(&self, cells: &SheetArea, is_values: bool) -> Option<CopiedCells>;

    /// What the cells hold, with formulas as texts. `None` when a block of them can't be
    /// made, such as without the memory for it.
    fn content_of(&self, cells: &SheetArea) -> Option<CellBlock>;

    /// The result for each pair, or the number on the right where there is no left side.
    /// `None` for a pair whose right side is no number, although a text can be one and a
    /// blank counts as 0.
    fn calculated(
        &self,
        operation: CopyOperation,
        operands: &[Operands<'_>],
    ) -> Vec<Option<CellInput<'static>>>;

    /// What a fill of the target writes, down one column after the other, with `None` for a
    /// cell that gets a copy of its source cell. `None` where cells can't be filled.
    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Option<Vec<Option<CellInput<'static>>>>;

    /// The styles of the cells after a paste of these. With `keeps_locks`, each cell
    /// stays as locked as it is. `None` where cells can't get styles.
    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Option<StyleRuns>;

    /// The style that each cell needs to keep its lock when a cut empties it, down one
    /// column after the other. `None` for a cell that needs none.
    fn styles_when_emptied(&self, cells: &SheetArea) -> Vec<Option<u32>>;

    /// The formula in cell `at` that says what `text` says in `written_at`.
    ///
    /// # Errors
    ///
    /// What is wrong with a formula that can't be read, as a sentence.
    fn formula_at<'t>(
        &self,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
        follows: Follows,
    ) -> Result<Cow<'t, str>, String>;

    /// Asked once for all changes, because together they can need more room than
    /// there is.
    ///
    /// # Errors
    ///
    /// Why they can't be made.
    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal>;
}

/// A workbook while a list of edits is made. Nobody else sees any of it before
/// [`Self::finish`].
pub trait EditableWorkbook: EditedWorkbook {
    /// Makes changes after those of earlier calls. From then on, every question is
    /// answered with them in place. The limit of unsaved cells counts for the whole
    /// list, so only [`Self::finish`] asks it.
    ///
    /// # Errors
    ///
    /// Why none of these was made. Those of earlier calls stay.
    fn make(&mut self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal>;

    /// Keeps all changes with one new revision, and as one entry of the undo list if they
    /// go there.
    ///
    /// # Errors
    ///
    /// Why they can't be kept. Then everything is as it was before the first one.
    fn finish(self, undo_list: UndoList) -> Result<FinishedEdit, ChangeRefusal>
    where
        Self: Sized;

    /// Leaves everything as it was before the first change.
    fn take_back(self)
    where
        Self: Sized;
}

/// A workbook in which edits are taken back.
pub trait UndoableWorkbook: EditableWorkbook {
    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet>;

    /// Makes changes after those of earlier calls, asks, and takes them back. Nobody has
    /// asked their locks.
    ///
    /// # Errors
    ///
    /// Why they can't be made.
    fn on_trial<T>(
        &mut self,
        changes: &[Change],
        ask: impl FnOnce(&Self) -> T,
    ) -> Result<T, ChangeRefusal>;
}
