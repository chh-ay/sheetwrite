//! Excel workbooks to sheets. The whole file is read first, into loads that nothing else sees; only
//! then does the store change, all at once.

mod called_functions;
mod cell_values;
mod data_model;
mod date_shift;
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
mod sheet;
mod sheet_size;
mod tables;
#[cfg(test)]
mod test_workbook;

use std::io::{Read, Seek};

pub use self::data_model::{model_from_excel, save, ModelTable, TableColumn};
pub use crate::store::bulk_load::LoadRefusal;
use rustc_hash::FxHashMap;
use sheetwrite_base::Area;
use sheetwrite_document::{
    A1Reference, DocumentChanges, FileProblems, Loss, MadeBy, Problem, ProblemCode,
    SheetVisibility, WorkbookSettings,
};
pub use sheetwrite_xlsx::{ColumnName, Error, Limits, ModelFault, ModelReader, TableLayout};
use sheetwrite_xlsx::{DefinedName, FileTable, RowSettings, Visibility, WorkbookReader};

use self::date_shift::DateShift;
use self::export::position;
use self::formulas::{SheetFormulas, SheetTable, Unreadable};
use self::linked_workbooks::{make_room_for_read_cells, LinkedWorkbooks};
use self::outside_data::reads_outside_data;
use self::sheet::LoadedSheet;
use self::sheet_size::widen;
use crate::convert::usize_from_u32;
use crate::families::Module;
use crate::sheet_handle::SheetHandle;
use crate::store::tables::WithoutTable;
use crate::store::CellStore;

#[derive(Debug)]
pub enum ImportError {
    File(Error),
    /// The sheet with this name doesn't fit.
    Sheet(String, LoadRefusal),
    /// All sheets together have more filled cells than the caller takes.
    TooManyFilledCells,
    /// The store refuses a sheet, with the reason.
    Store(String),
}

impl From<Error> for ImportError {
    fn from(error: Error) -> Self {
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

/// Each goes to the sheet of its table. The store can have tables on sheets that aren't loaded now.
fn report_repairs(store: &CellStore, handles: &[SheetHandle], problems: &mut [FileProblems]) {
    let repairs = store.load_problems();
    if repairs.is_empty() {
        return;
    }

    let names = store.tabs.names();
    let loaded = handles.iter().enumerate();
    let places: FxHashMap<&str, usize> = loaded
        .map(|(index, handle)| (&*names[*handle], index))
        .collect();
    for repair in repairs {
        let sheet = repair.location.as_ref().and_then(A1Reference::sheet_name);
        if let Some(&index) = sheet.and_then(|name| places.get(name)) {
            problems[index].add_complete(repair.clone());
        }
    }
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

/// A workbook that was read and isn't in a store yet.
#[derive(Debug)]
pub struct LoadedWorkbook {
    sheets: Vec<LoadedSheet>,
    names: Vec<DefinedName>,
    tables: Vec<FileTable>,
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
                    name: table.table.name.as_str().to_owned(),
                    area: table.area(),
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
            problems: workbook.problems().cloned().collect(),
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

    /// How many styles [`Self::fill`] takes.
    #[must_use]
    pub const fn format_count(&self) -> u32 {
        self.format_count
    }

    /// Gives the store what its sheets and the workbook have besides cells, for
    /// [`Self::fill`] afterwards. `sheets` has the store's sheet for each one of the file;
    /// `None` leaves one out. Returns what the store couldn't take.
    pub fn give_settings(&mut self, store: &mut CellStore, sheets: &[Option<u32>]) -> FileProblems {
        let own = self.sheets.iter_mut().zip(sheets);
        let of_tabs = own.filter_map(|(sheet, target)| {
            sheet.give_settings(store, SheetHandle::from_raw((*target)?))
        });
        let changes = DocumentChanges {
            tabs: of_tabs.flatten().collect(),
            ..DocumentChanges::default()
        };

        let mut problems = FileProblems::default();
        let looks = store.change_document(changes, MadeBy::ThisPerson, WithoutTable::Nothing);
        if looks.is_err() {
            problems.report(NO_VISIBLE_SHEET, None);
        }

        // Last, because the workbook's protection can lock the tabs.
        store.load_workbook_settings(std::mem::take(&mut self.settings));
        problems
    }

    /// Fills sheets that the store has already, in the order of the file; `None` leaves one out.
    /// They hold no cells yet. Names, tables, linked workbooks and the marks of spills come with
    /// them; those that the store has already stay as they are. `styles` has the store's style of
    /// each cell format of the file. After an error the store has a part of the workbook, so it is
    /// of no more use. Gives what the store couldn't take, in the order of [`Self::problems`].
    pub fn fill(
        mut self,
        store: &mut CellStore,
        sheets: &[Option<u32>],
        styles: &[u32],
    ) -> Result<Vec<FileProblems>, ImportError> {
        let targets: Vec<_> = sheets
            .iter()
            .map(|target| target.map(SheetHandle::from_raw))
            .collect();
        let all = std::mem::take(&mut self.sheets).into_iter().zip(&targets);
        let wanted = all.filter_map(|(sheet, target)| Some((sheet, (*target)?)));
        let (loaded, handles): (Vec<_>, Vec<_>) = wanted.unzip();
        self.sheets = loaded;
        for (sheet, handle) in self.sheets.iter().zip(&handles) {
            sheet.make_room(store, *handle)?;
            sheet.mark_spill_holders(store, *handle)?;
        }

        store.begin_page_load();
        let of_workbook = self.define_what_formulas_name(store, &targets)?;
        let mut filled = self
            .fill_and_calculate(store, &handles, styles)?
            .into_iter();
        let of_sheets = targets.iter().map(|target| match target {
            Some(_) => filled
                .next()
                .ok_or_else(|| ImportError::Store("A sheet wasn't filled.".to_owned())),
            None => Ok(FileProblems::default()),
        });
        std::iter::once(Ok(of_workbook)).chain(of_sheets).collect()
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
        report_repairs(store, handles, &mut problems);
        for (index, &sheet) in handles.iter().enumerate() {
            if store.lacks_room_for_a_spill(sheet) {
                problems[index].report(SPILL_NEEDS_ROOM, None);
            }
        }
        Ok(problems)
    }

    /// `sheets` has the store's sheet for each one of the file.
    fn define_what_formulas_name(
        &self,
        store: &mut CellStore,
        sheets: &[Option<SheetHandle>],
    ) -> Result<FileProblems, ImportError> {
        let mut problems = FileProblems::default();
        let mut names = self.links.attach(store, &mut problems)?;
        names.extend(names::attach(
            &self.names,
            store,
            sheets,
            &self.links,
            &mut problems,
        ));
        store.bind_inserted_names(&names);
        tables::attach(&self.tables, &self.links, store, sheets, &mut problems);
        Ok(problems)
    }

    #[inline(never)]
    fn fill_family(
        self,
        store: &mut CellStore,
        handles: &[SheetHandle],
        styles: &[u32],
    ) -> Result<Vec<FileProblems>, ImportError> {
        let formats = 0..self.format_count;
        let style_of = |format: u32| styles.get(usize_from_u32(format)).copied();
        let loaded_styles: Vec<u32> = std::iter::once(0)
            .chain(formats.map(|format| style_of(format).unwrap_or(format)))
            .collect();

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

        make_room_for_read_cells(&formulas, store);
        // The sheets of the file have no cells yet, so none has to move.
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
