//! Excel workbooks to sheets. The whole file is read first, into loads that nothing else sees; only
//! then does the store change, all at once.

mod cell_values;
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
mod reach;
mod sheet;
mod sheet_size;
mod tables;
#[cfg(test)]
mod test_workbook;

use std::io::{Read, Seek};

use sheetwrite_base::a1_notation::{
    sheet_name_needs_quotes, write_column_letters, write_sheet_name,
};
use sheetwrite_xlsx::{DefinedName, Limits, Table, WorkbookReader};

use self::date_shift::DateShift;
use self::linked_workbooks::LinkedWorkbooks;
use self::reach::{widen, Reach};
use self::sheet::LoadedSheet;
use crate::store::bulk_load::LoadRefusal;
use crate::store::CellStore;
use crate::types::CellKey;

#[derive(Debug)]
pub enum ImportError {
    File(sheetwrite_xlsx::Error),
    /// The sheet with this name doesn't fit.
    Sheet(String, LoadRefusal),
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
    /// Rows times columns of one sheet.
    pub cells_max: usize,
    pub limits: Limits,
}

fn spell_cell(sheet: &str, (row, column): CellKey) -> String {
    let mut text = String::new();
    write_sheet_name(sheet, sheet_name_needs_quotes(sheet), &mut text);
    text.push('!');
    write_column_letters(column, &mut text);
    text.push_str(&(row + 1).to_string());
    text
}

/// Something of the file that the store can't take, by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadProblem {
    Name(String),
    Table(String),
    /// Another workbook with the same file name as one before it, by its address.
    LinkedWorkbook(String),
    /// The saved values of a sheet of another workbook, such as `[Budget.xlsx]Annual`.
    LinkedValues(String),
    /// Formulas read cells so far down or right of this sheet that they get `#REF!`.
    FarReference(String),
    /// A formula that the engine can't read or calculate, by its sheet and cell, such as `Data!B7`.
    /// The cell has the saved result.
    Formula(String),
}

#[derive(Debug)]
pub struct AttachedWorkbook {
    /// The handle of each sheet, in the order of the file.
    pub sheets: Vec<u32>,
    pub problems: Vec<LoadProblem>,
}

/// A workbook that was read and isn't in a store yet.
#[derive(Debug)]
pub struct LoadedWorkbook {
    sheets: Vec<LoadedSheet>,
    names: Vec<DefinedName>,
    tables: Vec<Table>,
    links: LinkedWorkbooks,
    format_count: u32,
    cells_max: usize,
}

impl LoadedWorkbook {
    pub fn read<F: Read + Seek>(file: F, options: &ImportOptions) -> Result<Self, ImportError> {
        let mut workbook = WorkbookReader::open(file, &options.limits)?;
        let names: Vec<String> = workbook
            .sheets()
            .iter()
            .map(|sheet| sheet.name.clone())
            .collect();

        let dates = DateShift::of(&workbook);
        let links = LinkedWorkbooks::new(workbook.linked_workbooks());
        let mut sheets = Vec::with_capacity(names.len());
        for (index, name) in names.into_iter().enumerate() {
            let mut sheet = LoadedSheet::new(name, options.cells_max);
            if let Some(mut reader) = workbook.sheet(index)? {
                sheet.read(&mut reader, &links, &dates)?;
            }

            let tables = workbook.tables().iter();
            for table in tables.filter(|table| table.sheet == index) {
                sheet.add_table(table);
            }

            sheet.check_size(options.cells_max)?;
            sheets.push(sheet);
        }

        Ok(Self {
            sheets,
            names: workbook.names().to_vec(),
            tables: workbook.tables().to_vec(),
            links,
            format_count: workbook.cell_format_count(),
            cells_max: options.cells_max,
        })
    }

    /// How many styles [`Self::attach`] takes.
    #[must_use]
    pub const fn format_count(&self) -> u32 {
        self.format_count
    }

    /// Adds the sheets. `styles` has the store's style of each cell format of the file. After an
    /// error the store has a part of the workbook, so it is of no more use.
    pub fn attach(
        self,
        store: &mut CellStore,
        styles: &[u32],
    ) -> Result<AttachedWorkbook, ImportError> {
        store.begin_page_load();
        let attached = self.attach_sheets(store, styles);
        store.commit_sources();
        attached
    }

    fn attach_sheets(
        self,
        store: &mut CellStore,
        styles: &[u32],
    ) -> Result<AttachedWorkbook, ImportError> {
        // What a formula can refer to is there before the first one is read, so that it binds.
        let mut handles = Vec::with_capacity(self.sheets.len());
        for (index, sheet) in self.sheets.iter().enumerate() {
            handles.push(sheet.add_to(store, index)?);
        }

        let mut problems = Vec::new();
        let mut keys = self.links.attach(store, &mut problems)?;
        keys.extend(names::attach(
            &self.names,
            store,
            &handles,
            &self.links,
            &mut problems,
        ));
        store.bind_inserted_names(keys);
        tables::attach(&self.tables, store, &handles, &mut problems);

        let last_set = self.sheets.iter().map(LoadedSheet::last_set_column);
        let set_columns: Vec<_> = last_set.collect();
        let sheets = self.sheets.into_iter().zip(&handles);
        let (contents, formulas): (Vec<_>, Vec<_>) = sheets
            .map(|(sheet, handle)| {
                let (content, formulas) = sheet.into_parts();
                let mut unreadable = Vec::new();
                let bound = formulas.bind(store, *handle, styles, &mut unreadable);

                let name = &store.sheet_names[*handle];
                let cells = unreadable.into_iter();
                problems.extend(cells.map(|at| LoadProblem::Formula(spell_cell(name, at))));
                (content, bound)
            })
            .unzip();

        // The sheets of the file have no cells yet, so none has to move.
        let reach = Reach::of(&formulas, store, self.cells_max);
        reach.make_room(store, &mut problems);
        let set = handles.iter().zip(set_columns);
        let last_columns = set.filter_map(|(handle, column)| Some((*handle, column?)));
        widen(store, last_columns);

        for (content, handle) in contents.into_iter().zip(&handles) {
            content.attach(store, *handle, styles);
        }

        for (loaded, handle) in formulas.into_iter().zip(&handles) {
            for formula in loaded {
                store.load_formula(*handle, formula);
            }
        }

        Ok(AttachedWorkbook {
            sheets: handles.iter().map(|handle| handle.raw()).collect(),
            problems,
        })
    }
}
