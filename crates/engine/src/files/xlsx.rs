//! Excel workbooks to sheets. The whole file is read first, into loads that nothing else sees; only
//! then does the store change, all at once.

mod called_functions;
mod cell_values;
pub mod data_model;
mod date_shift;
#[cfg(test)]
mod date_shift_tests;
pub mod export;
#[cfg(test)]
mod export_tests;
mod formulas;
mod hidden_rows;
mod linked_workbooks;
#[cfg(test)]
mod loading_tests;
mod names;
mod outside_data;
#[cfg(test)]
mod outside_data_tests;
mod reach;
mod sheet;
mod sheet_size;
mod spill_room;
mod tables;
#[cfg(test)]
mod test_workbook;
mod unread;

use std::io::{Read, Seek};

pub use crate::store::bulk_load::LoadRefusal;
use sheetwrite_base::Area;
use sheetwrite_document::{
    DocumentChanges, FileProblems, Loss, MadeBy, Problem, ProblemCode, SheetVisibility,
    WorkbookSettings,
};
pub use sheetwrite_xlsx::Limits;
use sheetwrite_xlsx::{DefinedName, RowSettings, Table, Visibility, WorkbookReader};

use self::date_shift::DateShift;
use self::export::position;
use self::formulas::{SheetFormulas, SheetTable, Unreadable};
use self::linked_workbooks::LinkedWorkbooks;
use self::outside_data::reads_outside_data;
use self::reach::{widen, Reach};
use self::sheet::LoadedSheet;
use self::spill_room::make_room_for_spills;
use self::unread::unread_problems;
use crate::convert::usize_from_u32;
use crate::families::Module;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

#[derive(Debug)]
pub enum ImportError {
    File(sheetwrite_xlsx::Error),
    /// The sheet with this name doesn't fit.
    Sheet(String, LoadRefusal),
    /// All sheets together have more filled cells than the caller takes.
    TooManyFilledCells,
    /// The store refuses a sheet, with the reason.
    Store(String),
}

impl From<sheetwrite_xlsx::Error> for ImportError {
    fn from(error: sheetwrite_xlsx::Error) -> Self {
        Self::File(error)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImportOptions {
    pub filled_cells_max: usize,
    pub limits: Limits,
    /// For a caller that reads what the engine doesn't: see [`LoadedWorkbook::take_markup`].
    pub keeps_markup: bool,
}

const NO_VISIBLE_SHEET: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "Every sheet of the workbook is hidden. They are shown here, with tabs of the usual color.",
);

const SPILL_NEEDS_ROOM: Loss<'static> = (
    ProblemCode::SpillNeedsRoom,
    "A formula has more results than fit on the sheet, so it shows #SPILL!.",
);

fn more_formulas(count: u32) -> String {
    match count {
        1 => "1 more formula like this was found.".to_owned(),
        _ => format!("{count} more formulas like this were found."),
    }
}

/// The number of a link that wasn't read, as a file writes it: `[1]`.
fn reads_link(formula: &str) -> bool {
    let mut brackets = formula.split('[').skip(1);
    brackets.any(|rest| {
        let number = rest.split_once(']').map_or("", |(inner, _)| inner);
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn report_formula(problems: &mut FileProblems, unreadable: &Unreadable) {
    // A shared formula has no text when the cell with it comes too late.
    let formula = match unreadable.text.as_str() {
        "" => "A formula",
        text => text,
    };
    let is_outside = reads_link(formula) || reads_outside_data(formula);
    let (code, reason) = if is_outside {
        let reason = "reads data from outside the workbook";
        (ProblemCode::OutsideFormulaNotLoaded, reason)
    } else {
        (ProblemCode::FormulaNotLoaded, "can't be calculated here")
    };
    let shown = if unreadable.has_saved_value {
        "The cell keeps the value from the file."
    } else {
        "The cell shows the formula as text."
    };
    let message = format!("{formula} {reason}. {shown}");
    problems.report_own((code, &message), more_formulas, position(unreadable.at));
}

/// A cell with a value and no formula, before any store has it.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundCell {
    pub at: (u32, u32),
    /// The number of its cell format in the file.
    pub format: u32,
    pub value: FoundValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FoundValue {
    Number(f64),
    Bool(bool),
    Text(String),
    /// As Excel shows it, such as `#DIV/0!`.
    Error(&'static str),
}

#[derive(Debug)]
pub struct AttachedWorkbook {
    pub sheets: Vec<u32>,
    /// What the store couldn't take: first what belongs to no sheet, then a list for each sheet.
    pub problems: Vec<FileProblems>,
}

/// A workbook that was read and isn't in a store yet.
#[derive(Debug)]
pub struct LoadedWorkbook {
    sheets: Vec<LoadedSheet>,
    names: Vec<DefinedName>,
    tables: Vec<Table>,
    links: LinkedWorkbooks,
    format_count: u32,
    problems: Vec<Problem>,
    settings: WorkbookSettings,
}

const fn visibility_of(sheet: Visibility) -> SheetVisibility {
    match sheet {
        Visibility::Visible => SheetVisibility::Visible,
        Visibility::Hidden => SheetVisibility::Hidden,
        Visibility::VeryHidden => SheetVisibility::VeryHidden,
    }
}

impl LoadedWorkbook {
    pub fn read<F: Read + Seek>(file: F, options: &ImportOptions) -> Result<Self, ImportError> {
        let mut workbook = WorkbookReader::open(file, &options.limits)?;
        if options.keeps_markup {
            workbook.keep_sheet_markup();
        }
        let names: Vec<String> = workbook
            .sheets()
            .iter()
            .map(|sheet| sheet.name.clone())
            .collect();

        let dates = DateShift::of(&workbook);
        let links = LinkedWorkbooks::new(workbook.linked_workbooks());
        let mut sheets = Vec::with_capacity(names.len());
        let mut cells_left = options.filled_cells_max;
        for (index, name) in names.into_iter().enumerate() {
            let visibility = visibility_of(workbook.sheets()[index].visibility);
            let mut sheet = LoadedSheet::new(name, visibility, cells_left);
            let on_sheet = workbook
                .tables()
                .iter()
                .filter(|table| table.sheet == index);
            let sheet_tables: Vec<_> = on_sheet
                .map(|table| SheetTable {
                    name: table.name.clone(),
                    area: table.area,
                })
                .collect();
            if let Some(mut reader) = workbook.sheet(index)? {
                sheet.read_family(&mut reader, &links, &sheet_tables, &dates)?;
            }

            let tables = workbook.tables().iter();
            for table in tables.filter(|table| table.sheet == index) {
                sheet.add_table(table);
            }

            sheet.separate_filtered_rows();

            sheet.check_size()?;
            cells_left -= sheet.cell_count();
            sheets.push(sheet);
        }

        Ok(Self {
            sheets,
            names: workbook.names().to_vec(),
            tables: workbook.tables().to_vec(),
            links,
            format_count: workbook.cell_format_count(),
            problems: workbook
                .problems()
                .cloned()
                .chain(unread_problems(workbook.unread()))
                .collect(),
            settings: workbook.settings(),
        })
    }

    pub fn sheet_names(&self) -> impl Iterator<Item = &str> {
        self.sheets.iter().map(LoadedSheet::name)
    }

    /// Rows and columns of each sheet.
    pub fn sheet_sizes(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.sheets.iter().map(|sheet| {
            let size = sheet.size();
            (size.rows, size.columns)
        })
    }

    /// What isn't kept as the file has it, or not read: first what belongs to no sheet, such as
    /// shared texts, then a list for each sheet.
    pub fn problems(&self) -> impl Iterator<Item = &[Problem]> {
        let of_sheets = self.sheets.iter().map(LoadedSheet::problems);
        std::iter::once(self.problems.as_slice()).chain(of_sheets)
    }

    /// The first cells of a sheet's array formulas entered with Ctrl+Shift+Enter that fill several
    /// cells, as row and column.
    #[must_use]
    pub fn old_arrays(&self, sheet: usize) -> &[(u32, u32)] {
        self.sheets.get(sheet).map_or(&[], LoadedSheet::old_arrays)
    }

    /// The formulas of a sheet to mark as holders of the cells they spill into, as row and column:
    /// they filled them, and one that comes first was saved as `#SPILL!`.
    pub fn spill_holders(&self, sheet: usize) -> impl Iterator<Item = (u32, u32)> + '_ {
        let sheets = self.sheets.get(sheet).into_iter();
        sheets.flat_map(LoadedSheet::spill_holders)
    }

    /// How many cells of each sheet have a value, a formula or a format of their own in the file,
    /// those that [`Self::clear`] took out too.
    pub fn cell_counts(&self) -> impl Iterator<Item = usize> + '_ {
        self.sheets.iter().map(LoadedSheet::cell_count)
    }

    #[must_use]
    pub fn rows(&self, sheet: usize) -> &[RowSettings] {
        self.sheets.get(sheet).map_or(&[], LoadedSheet::rows)
    }

    /// The values in an area of a sheet, in no fixed order.
    #[must_use]
    pub fn values_in(&self, sheet: usize, area: Area) -> Vec<FoundCell> {
        let sheets = self.sheets.get(sheet).into_iter();
        sheets.flat_map(|loaded| loaded.values_in(area)).collect()
    }

    #[must_use]
    pub fn has_formula_in(&self, sheet: usize, area: Area) -> bool {
        let loaded = self.sheets.get(sheet);
        loaded.is_some_and(|sheet| sheet.has_formula_in(area))
    }

    /// Takes the cells of an area out: values, formulas and formats. The sheet keeps its size.
    pub fn clear(&mut self, sheet: usize, area: Area) {
        if let Some(loaded) = self.sheets.get_mut(sheet) {
            loaded.clear(area);
        }
    }

    /// The part of a sheet without its rows. Empty the second time, and without `keeps_markup`.
    pub fn take_markup(&mut self, sheet: usize) -> Vec<u8> {
        let loaded = self.sheets.get_mut(sheet);
        loaded.map(LoadedSheet::take_markup).unwrap_or_default()
    }

    /// The bits of the engine modules to load before the cells go to a store: how far a spill
    /// reaches has to be known then. 0 without an array formula, since no other formula spills.
    #[must_use]
    pub fn modules_for_spills(&self) -> u32 {
        let formulas = || self.sheets.iter().map(LoadedSheet::formulas);
        if !formulas().any(SheetFormulas::has_arrays) {
            return 0;
        }

        // Functions of the main module need these two for some arguments.
        let always = Module::Array.bit() | Module::Math.bit();
        formulas().fold(always, |modules, sheet| modules | sheet.modules())
    }

    /// How many styles [`Self::attach`] takes.
    #[must_use]
    pub const fn format_count(&self) -> u32 {
        self.format_count
    }

    /// Adds the sheets with all that formulas refer to, and fills them. `styles` has the store's
    /// style of each cell format of the file. After an error the store has a part of the workbook,
    /// so it is of no more use.
    pub fn attach(
        mut self,
        store: &mut CellStore,
        styles: &[u32],
    ) -> Result<AttachedWorkbook, ImportError> {
        self.check_styles(styles)?;
        store.begin_page_load();
        let mut of_workbook = FileProblems::default();
        let handles = self.add_sheets(store, &mut of_workbook)?;
        for (sheet, handle) in self.sheets.iter().zip(&handles) {
            let holders: Vec<_> = sheet.spill_holders().collect();
            store.open_spill_holders(*handle, &holders);
        }

        self.give_settings(store, &handles, &mut of_workbook);

        let mut problems = vec![of_workbook];
        problems.extend(self.fill_and_calculate(store, &handles, styles)?);
        Ok(AttachedWorkbook {
            sheets: handles.iter().map(|handle| handle.raw()).collect(),
            problems,
        })
    }

    /// The workbook's own come last, because its protection can lock the tabs.
    fn give_settings(
        &mut self,
        store: &mut CellStore,
        handles: &[SheetHandle],
        problems: &mut FileProblems,
    ) {
        let sheets = self.sheets.iter_mut().zip(handles);
        let of_tabs = sheets.filter_map(|(sheet, handle)| sheet.give_settings(store, *handle));
        let changes = DocumentChanges {
            tabs: of_tabs.flatten().collect(),
            ..DocumentChanges::default()
        };
        if store.change_document(changes, MadeBy::ThisPerson).is_err() {
            problems.report(NO_VISIBLE_SHEET, None);
        }

        let settings = std::mem::take(&mut self.settings);
        store.load_workbook_settings(settings);
    }

    /// Fills sheets that the store has already, in the order of the file; `None` leaves one out.
    /// The caller gave the store their settings too.
    /// They hold nothing yet, and names, tables and linked workbooks are there, so that formulas
    /// bind. After an error the store has a part of the workbook, so it is of no more use. Gives for
    /// each sheet of the file what the store couldn't take.
    pub fn fill(
        mut self,
        store: &mut CellStore,
        sheets: &[Option<u32>],
        styles: &[u32],
    ) -> Result<Vec<FileProblems>, ImportError> {
        self.check_styles(styles)?;
        if sheets.len() != self.sheets.len() {
            let message = "Each sheet of the file needs a sheet, or none on purpose.";
            return Err(ImportError::Store(message.to_owned()));
        }

        let all = std::mem::take(&mut self.sheets).into_iter().zip(sheets);
        let wanted =
            all.filter_map(|(sheet, target)| Some((sheet, SheetHandle::from_raw((*target)?))));
        let (loaded, handles): (Vec<_>, Vec<_>) = wanted.unzip();
        self.sheets = loaded;
        for (sheet, handle) in self.sheets.iter().zip(&handles) {
            sheet.make_room(store, *handle)?;
        }

        store.begin_page_load();
        let mut filled = self
            .fill_and_calculate(store, &handles, styles)?
            .into_iter();
        let of_sheets = sheets.iter().map(|target| match target {
            Some(_) => filled
                .next()
                .ok_or_else(|| ImportError::Store("A sheet wasn't filled.".to_owned())),
            None => Ok(FileProblems::default()),
        });
        of_sheets.collect()
    }

    /// Cells would otherwise get a style that has nothing to do with theirs.
    fn check_styles(&self, styles: &[u32]) -> Result<(), ImportError> {
        if styles.len() == usize_from_u32(self.format_count) {
            return Ok(());
        }

        let message = "Each cell format of the file needs a style.";
        Err(ImportError::Store(message.to_owned()))
    }

    /// Gives for each sheet what the store couldn't take.
    fn fill_and_calculate(
        self,
        store: &mut CellStore,
        handles: &[SheetHandle],
        styles: &[u32],
    ) -> Result<Vec<FileProblems>, ImportError> {
        let mut problems = self.fill_family(store, handles, styles)?;
        store.commit_sources();
        for index in make_room_for_spills(store, handles) {
            problems[index].report(SPILL_NEEDS_ROOM, None);
        }

        Ok(problems)
    }

    fn add_sheets(
        &self,
        store: &mut CellStore,
        problems: &mut FileProblems,
    ) -> Result<Vec<SheetHandle>, ImportError> {
        let mut handles = Vec::with_capacity(self.sheets.len());
        for (index, sheet) in self.sheets.iter().enumerate() {
            handles.push(sheet.add_to(store, index)?);
        }

        let mut names = self.links.attach(store, problems)?;
        names.extend(names::attach(
            &self.names,
            store,
            &handles,
            &self.links,
            problems,
        ));
        store.bind_inserted_names(&names);
        tables::attach(&self.tables, store, &handles, problems);
        Ok(handles)
    }

    #[inline(never)]
    fn fill_family(
        self,
        store: &mut CellStore,
        handles: &[SheetHandle],
        styles: &[u32],
    ) -> Result<Vec<FileProblems>, ImportError> {
        let loaded_styles: Vec<u32> = std::iter::once(0).chain(styles.iter().copied()).collect();

        let last_set = self.sheets.iter().map(LoadedSheet::last_set_column);
        let set_columns: Vec<_> = last_set.collect();
        let sheets = self.sheets.into_iter().zip(handles);
        let names = store.names_by_values();
        let mut problems = Vec::with_capacity(handles.len());
        let (contents, formulas): (Vec<_>, Vec<_>) = sheets
            .map(|(sheet, handle)| {
                let (content, formulas) = sheet.into_parts();
                let mut unreadable = Vec::new();
                let on_sheet = names.on_sheet(*handle);
                let bound = formulas.bind(store, on_sheet, styles, &mut unreadable);

                let mut on_this_sheet = FileProblems::on_sheet(&store.tabs.names()[*handle]);
                for formula in &unreadable {
                    report_formula(&mut on_this_sheet, formula);
                }
                problems.push(on_this_sheet);
                (content, bound)
            })
            .unzip();

        // The sheets of the file have no cells yet, so none has to move.
        let reach = Reach::of(&formulas, store);
        reach.make_room(store);
        let set = handles.iter().zip(set_columns);
        let last_columns = set.filter_map(|(handle, column)| Some((*handle, column?)));
        widen(store, last_columns);

        for (content, handle) in contents.into_iter().zip(handles) {
            content.attach(store, *handle, &loaded_styles)?;
        }

        for (loaded, handle) in formulas.into_iter().zip(handles) {
            for formula in loaded {
                store.load_formula(*handle, formula);
            }
        }

        Ok(problems)
    }
}
