mod read;
mod write;

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{ColumnTotal, Formula, Table, TableColumn, TableColumns, TotalsFunction};

pub(crate) use read::{report_unusable, TakenNames, TakenNumbers};
pub(crate) use write::NewTable;
pub(crate) use write::TableRow;

use crate::file_words::file_words;

file_words! {
    TotalsFunction {
        Sum = "sum",
        Average = "average",
        Count = "count",
        CountNumbers = "countNums",
        Least = "min",
        Greatest = "max",
        Deviation = "stdDev",
        Variance = "var",
    }
}

/// A table of a file. What its formulas mean depends on the names of the whole workbook, so they
/// keep the file's spelling until [`Self::with_formulas`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTable {
    /// The place of its sheet in the workbook's list.
    pub sheet: usize,
    /// Without its formulas. Its cells, also those of the header and the totals row, are in the
    /// sheet.
    pub table: Table,
    /// One for each column.
    pub formulas: Vec<ColumnFormulas>,
    /// Whether its filter hides rows, also by a condition that can't be read here.
    pub is_filtered: bool,
    /// Whether the file's filter has a condition that `table` is without.
    pub has_lost_condition: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnFormulas {
    /// The formula that new rows get.
    pub calculated: Option<ObjectFormula>,
    /// The user's own total, while the totals row is hidden.
    pub total: Option<ObjectFormula>,
}

/// A formula of an object, as the file spells it, without `=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectFormula {
    pub text: String,
    /// Calculated over whole ranges. Without it, Excel takes one value of a range and shows `@`.
    pub is_array: bool,
}

impl FileTable {
    /// For a file that is written anew.
    #[must_use]
    pub fn without_formulas(sheet: usize, table: Table) -> Self {
        let formulas = vec![ColumnFormulas::default(); table.columns.as_slice().len()];
        Self {
            sheet,
            table,
            formulas,
            is_filtered: false,
            has_lost_condition: false,
        }
    }

    #[must_use]
    pub const fn area(&self) -> Area {
        self.table.area
    }

    #[must_use]
    pub fn has_formulas(&self) -> bool {
        let mut all = self.formulas.iter();
        all.any(|own| own.calculated.is_some() || own.total.is_some())
    }

    /// The table as the document has it. `read` gets each formula with the cell it is written for,
    /// the first data cell of its column. It gives `None` for one that can't be used; the column
    /// goes without.
    #[must_use]
    pub fn with_formulas(
        &self,
        mut read: impl FnMut(&ObjectFormula, CellPos) -> Option<Formula>,
    ) -> Table {
        let columns = self.table.columns_with_cells().into_iter().flatten();
        let complete = columns.zip(&self.formulas).map(|((column, cells), own)| {
            let mut read_here = |formula: Option<&ObjectFormula>| read(formula?, cells.first());
            let total = read_here(own.total.as_ref());
            TableColumn {
                formula: read_here(own.calculated.as_ref()),
                hidden_total: total
                    .map(ColumnTotal::Formula)
                    .or_else(|| column.hidden_total.clone()),
                ..column.clone()
            }
        });

        let columns = TableColumns::new(complete.collect());
        Table {
            columns: columns.unwrap_or_else(|| self.table.columns.clone()),
            ..self.table.clone()
        }
    }
}
