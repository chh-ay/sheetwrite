use std::borrow::Cow;

use sheetwrite_base::{Area, Axis, CellError, CellPos, Col, LineShift, Lines, PartShift};

use crate::block_area::area_of_block;
use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockSize, CellBlock};
use crate::change::{ChangeRefusal, MoveChange};
use crate::column_id::ColumnName;
use crate::document::AllNames;
use crate::document::RowsToRemove;
use crate::edits::apply::Permissions;
use crate::edits::cell_input::{CellInput, UnreadTexts};
use crate::edits::copied_parts::CopiedStyles;
use crate::edits::edit::FillRule;
use crate::edits::locks::allowed_change::{AllowedChange, AllowedUndo};
use crate::edits::locks::opened_cells::Compared;
use crate::formula::{Formula, FormulaPlace, FormulaReferences};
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
use crate::undo_step::saved_names::RenamedSince;
use crate::version::Version;
use crate::workbook_settings::CalculationSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoCells {
    NoSuchSheet,
    /// The data source of the sheet has no rows or no columns.
    EmptySheet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditedSheet {
    pub sheet_id: SheetId,
    /// As its tab shows it.
    pub name: String,
    /// All cells that it can have: Excel's, or those of its data source.
    pub whole: Area,
    /// From A1 to its last stored cell. The ones behind it are blank, and an edit there makes
    /// the sheet larger.
    pub stored: Area,
}

impl EditedSheet {
    /// `None` for a sheet larger than Excel's.
    #[must_use]
    pub fn new(sheet_id: SheetId, name: String, size: BlockSize) -> Option<Self> {
        let excel_size = BlockSize::new(Axis::Row.length(), Axis::Column.length())?;
        Some(Self {
            sheet_id,
            name,
            whole: area_of_block(CellPos::A1, excel_size)?,
            stored: area_of_block(CellPos::A1, size)?,
        })
    }

    /// The sheet that has only its stored cells, as one with a data source.
    #[must_use]
    pub fn of_fixed_size(self) -> Self {
        Self {
            whole: self.stored,
            ..self
        }
    }

    /// The stored cells, and behind them as many lines as cells that are pushed or pulled
    /// can need.
    pub(crate) fn cells_for(&self, part: PartShift) -> Area {
        let axis = part.shift().axis();
        let stored = self.stored.lines(axis).last();
        let last = match part.shift() {
            LineShift::Insert(lines) => stored.max(lines.last()) + lines.count(),
            LineShift::Remove(lines) => stored.max(lines.last() + lines.count()),
            LineShift::Move(_) => stored,
        };
        let end = last.min(self.whole.lines(axis).last());
        Lines::between(axis, 0, end).map_or(self.stored, |all| self.stored.with_lines(all))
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
    Refused(ChangeRefusal),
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

/// What somebody should know about a cell that took a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryNote {
    /// The number can't hold all digits that the text has before its decimal point.
    LostDigits,
    /// It looks like a phone number, `+49-170-1234567`, and became a formula.
    LikeASum,
}

/// Cells in which a typed text makes the same.
#[derive(Clone, Debug, PartialEq)]
pub struct TypedCells {
    pub area: Area,
    pub input: CellInput<'static>,
    /// The number of the format that shows it as typed. `None` keeps the cells' own.
    pub style: Option<u32>,
    pub note: Option<EntryNote>,
}

/// The formats that come along with texts from another program.
#[derive(Clone, Copy, Debug)]
pub struct BroughtStyles<'s> {
    /// `None` for a cell that brings none.
    pub styles: &'s StyleRuns,
    /// A text is read for its format also where a protected sheet doesn't take the format.
    pub is_written: bool,
}

/// What texts from another program are in the cells where they land.
#[derive(Clone, Debug)]
pub struct ReadTexts {
    pub block: CellBlock,
    /// For the cells that only show an entry as it was written with another format, such as
    /// a date. `None` leaves a cell alone.
    pub styles: Option<StyleRuns>,
    /// Down each column.
    pub noted: Vec<(Area, EntryNote)>,
}

/// What a fill writes, down one column of its target after the other. `None` is a copy of
/// the source cell.
pub type SeriesCells = Vec<Option<CellInput<'static>>>;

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
    /// Of the workbook with the edit.
    pub version: Version,
    /// Those that changed, as they are now.
    pub changed_objects: ObjectChanges,
    /// The sheets whose settings changed, or moved with rows or columns.
    pub changed_settings: Vec<SheetId>,
}

/// Why rows can't be sorted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoOrder {
    /// Merged cells don't divide the rows into records of one size.
    MergedCells,
    Refused(ChangeRefusal),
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
    /// Whether any range or sheet is protected. Nearly no workbook has one, so it's asked before
    /// anything else about locks.
    fn closes_cells(&self) -> bool;

    /// The sheets with a protected range, and those that are protected as a whole.
    fn sheets_with_locks(&self) -> Vec<EditedSheet>;

    /// Those with a cell in one of the areas.
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange>;

    /// Whether the structure of the workbook is protected.
    fn locks_sheets(&self) -> bool;

    /// `None` for a sheet that isn't protected as a whole.
    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection>;

    /// The parts of the area that their format locks, as it does without a format. Asked
    /// only on a protected sheet.
    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area>;

    /// Whether a formula fills one of these cells, from there or from another cell.
    fn has_calculated_cells(&self, areas: &[SheetArea]) -> bool;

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

    /// The index of the first row or column behind the stored cells of every sheet. All cells
    /// from there on are blank. The length of the axis when there is no such line.
    ///
    /// One of these lines can speak for the others only about a formula that
    /// [`Self::names_all_it_reads`]: `=ROW()>1000` doesn't, and it differs between blank rows.
    fn first_blank_line(&self, axis: Axis) -> u32;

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
    /// Before the edit that is being planned.
    fn version(&self) -> Version;

    /// By the name as someone typed it, in capital or small letters.
    ///
    /// # Errors
    ///
    /// Why there are no cells to edit.
    fn sheet(&self, typed_name: &str) -> Result<EditedSheet, NoCells>;

    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet>;

    fn tabs(&self) -> Tabs;

    /// Another one each time.
    fn new_sheet_id(&self) -> SheetId;

    fn frozen_panes(&self, sheet_id: &SheetId) -> FrozenPanes;

    fn calculation(&self) -> CalculationSettings;

    /// Of the workbook's plain style. Widths of columns count in its digits.
    fn plain_font(&self) -> Font;

    fn column_name(&self, sheet_id: &SheetId, column: Col) -> Option<ColumnName>;

    /// Whether the change would leave the settings of the sheet as they are.
    fn has_settings(&self, sheet_id: &SheetId, change: &SettingsChange) -> bool;

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject>;

    /// On whichever sheet it is.
    fn table_with_id(&self, table_id: &ObjectId) -> Option<(EditedSheet, Table)>;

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

    /// In any letter case, with its sheet.
    fn table_named(&self, name: &str) -> Option<(EditedSheet, Table)>;

    /// Whether a table or a defined name has it.
    fn is_table_name_taken(&self, name: &str) -> bool;

    /// Whether these cells of one column show numbers and nothing else but blanks. A date
    /// isn't a number here, and a blank column has none. The cells are loaded.
    ///
    /// # Errors
    ///
    /// When their sheet isn't there.
    fn shows_only_numbers(&self, cells: &SheetArea) -> Result<bool, BlockError>;

    /// The names that these cells give as headers of a table, from left to right: what they
    /// show, with their number formats. Blank cells give an empty one. The cells are loaded.
    ///
    /// # Errors
    ///
    /// When there is no memory for them.
    fn header_texts(&self, cells: &SheetArea) -> Result<Vec<String>, BlockError>;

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

    /// The first cells of the area that aren't loaded from the data source.
    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area>;

    /// Whether the cells hold exactly this. A cell that isn't loaded holds
    /// nothing we know, so the answer is `false`.
    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool;

    /// The first cell, row by row, that holds something itself. What a spill shows isn't
    /// in the cell. Cells that aren't loaded count as blank.
    fn first_content(&self, area: &SheetArea) -> Option<CellPos>;

    /// Neither content of a cell, nor a sparkline, a note, a link, nor a merge or protected
    /// range that has all its cells there.
    fn has_nothing(&self, area: &SheetArea) -> bool;

    /// Whether an object of the type goes with the cells, as [`Objects::go_with`] says.
    ///
    /// [`Objects::go_with`]: crate::objects::Objects::go_with
    fn has_object(&self, cells: &SheetArea, object_type: ObjectType) -> bool;

    /// The numbers of the styles in this workbook.
    ///
    /// # Errors
    ///
    /// Why the workbook can't take them.
    fn add_styles(&self, styles: &[Style]) -> Result<Vec<u32>, ChangeRefusal>;

    /// The rows in the order of the keys, without a header.
    ///
    /// # Errors
    ///
    /// Why there is no such order.
    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder>;

    /// What the text makes in the cells, which depends on the number format that each
    /// shows.
    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping>;

    /// What texts from another program are in the cells, by the format that comes along with
    /// each, or by what the cell shows where none does. The block has the size of the cells.
    ///
    /// # Errors
    ///
    /// Why nobody can read them.
    fn read_texts(
        &self,
        cells: &SheetArea,
        texts: &UnreadTexts,
        brought: Option<BroughtStyles<'_>>,
    ) -> Result<ReadTexts, NoTyping>;

    /// The styles of the cells after a change of what they show, or without a style of
    /// their own.
    ///
    /// # Errors
    ///
    /// Why the cells can't get them.
    fn styles_after(
        &self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal>;

    /// The cells are loaded. Without `is_values`, a cell that only shows a part of a spill
    /// comes as blank.
    ///
    /// # Errors
    ///
    /// Why they can't be copied.
    fn copied_cells(
        &self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal>;

    /// # Errors
    ///
    /// Why the cells can't be filled.
    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal>;

    /// The styles of the cells after a paste of these. With `keeps_locks`, each cell
    /// stays as locked as it is.
    ///
    /// # Errors
    ///
    /// Why the cells can't get them.
    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Result<StyleRuns, ChangeRefusal>;

    /// What is wrong with a formula that can't be read, as a sentence.
    fn formula_fault(&self, text: &str) -> Option<String>;

    /// The formula in cell `at` that says what `text` says in `written_at`.
    fn formula_at<'t>(
        &self,
        sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Cow<'t, str>;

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
    fn make(&mut self, changes: Compared<Vec<AllowedChange>>) -> Result<(), ChangeRefusal>;

    /// Keeps for the undo which cells the changes so far have closed, because they moved what
    /// a lock reads.
    fn note_closed_by_own_move(&mut self, cells: &[SheetArea]);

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
    /// The cells that these styles would unlock, or whose hidden formula they would show.
    /// Asked only on a protected sheet.
    fn less_protected_by(&self, sheet_id: &SheetId, styles: &StyleRuns) -> Vec<Area>;
    /// Empty when it's gone or on no cells.
    fn cells_of_object(&self, key: &ObjectKey) -> Vec<SheetArea>;

    /// As [`crate::Objects::as_they_are`] says, with the parts so far in place.
    fn objects_now(&self, keys: &[&ObjectKey]) -> ObjectChanges;

    /// As [`crate::undo_step::objects_that_hold`] says, with the parts so far in place.
    fn objects_that_hold(&self, theirs: &[ObjectKey], moved: &MoveChange) -> Vec<SheetArea>;

    /// As [`crate::undo_step::covered_cells`] says, with the parts so far in place.
    fn covered_cells(&self, theirs: &[ObjectKey], moved: Option<&MoveChange>) -> Vec<SheetArea>;

    /// The cells among these whose formula would lose a reference with the sheet.
    fn formulas_that_read(&self, sheet_id: &SheetId, among: &[SheetArea]) -> Vec<SheetArea>;

    /// As [`crate::Document::objects_that_read`] says.
    fn objects_that_read(&self, sheet_id: &SheetId, theirs: &[ObjectKey]) -> Vec<ObjectKey>;

    fn all_names(&self) -> AllNames;

    /// The formula with the new names, all at once.
    fn with_new_names(
        &self,
        formula: &str,
        place: FormulaPlace<'_>,
        renamed: &RenamedSince,
    ) -> String;

    /// As [`crate::undo_step::merges_beside`] says.
    fn merges_beside(&self, moved: &MoveChange) -> Vec<ObjectKey>;

    /// Makes a part of an undo. It doesn't finish the edit.
    ///
    /// # Errors
    ///
    /// Why nothing of it was made.
    fn make_undo(&mut self, part: Compared<AllowedUndo>) -> Result<(), ChangeRefusal>;

    /// Names the columns of each table that came back by its header cells, in which somebody
    /// else can have written since. For the time after the last part: the cells of a table can
    /// come back in a later part than the table.
    ///
    /// # Errors
    ///
    /// Why no column got another name.
    fn name_columns_by_headers(&mut self) -> Result<(), ChangeRefusal>;
}
