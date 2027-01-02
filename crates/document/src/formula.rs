//! Formulas are text here. What the objects need to know of one, its references,
//! comes from the engine through [`FormulaReferences`].

use sheetwrite_base::Area;
use sheetwrite_base::Axis;
use sheetwrite_base::CellPos;
use sheetwrite_base::Lines;
use sheetwrite_base::Row;

use crate::ids::SheetId;
use crate::record::checked_text;
use crate::sheet_name::SheetName;
use crate::text_rules::is_within;
use crate::text_rules::FORMULA_UNITS_MAX;

#[cfg(test)]
pub(crate) mod a1_text;

checked_text! {
    /// With its `=`. Whether it can be read is the engine's to check.
    Formula: |formula: &str| {
        formula.len() > 1 && formula.starts_with('=') && is_within(formula, Formula::UNITS_MAX)
    }
}

impl Formula {
    /// As long as Excel's longest formula.
    pub const UNITS_MAX: usize = FORMULA_UNITS_MAX;
}

/// Where a formula stands. That of an object has no cell, and that of the workbook no sheet.
#[derive(Clone, Copy, Debug)]
pub struct FormulaPlace<'p> {
    pub sheet_id: Option<&'p SheetId>,
    pub cell: Option<CellPos>,
}

/// What becomes of each formula of an object.
pub(crate) type FormulaChange<'c> = dyn FnMut(&Formula) -> Formula + 'c;

/// Reads and writes the references in formulas, which takes the formula language
/// and the names of the sheets.
pub trait FormulaReferences {
    /// The formula with each reference replaced by what `replace` gives for it;
    /// `None` makes it `#REF!`. A reference that comes back as it was keeps its
    /// text. `replace` is called in the order of the text, but not for a
    /// reference to several sheets, to another workbook or to a table, nor for a
    /// formula that can't be read.
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String;

    /// The formula of a cell that a sort puts into another row.
    fn sorted_formula(&self, formula: &str, from: Row, to: Row) -> String;
}

/// For a formula that was written before others renamed or removed a sheet, such as one that
/// an undo brings back. It has the earlier name, which no sheet has any more.
pub trait FormulaSheetNames: FormulaReferences {
    fn with_renamed_sheet(&self, formula: &str, earlier: &SheetName, name: &SheetName) -> String;

    /// The references to the sheet become `#REF!`.
    fn without_sheet(&self, formula: &str, name: &SheetName) -> String;
}

/// What became of the name of a sheet. Formulas that were written before still have it.
#[derive(Clone, Copy)]
pub(crate) enum NamedSheet<'n> {
    Renamed {
        earlier: &'n SheetName,
        name: &'n SheetName,
    },
    Removed {
        earlier: &'n SheetName,
    },
}

impl NamedSheet<'_> {
    pub(crate) fn in_formula(self, text: &str, formulas: &dyn FormulaSheetNames) -> String {
        match self {
            Self::Renamed { earlier, name } => formulas.with_renamed_sheet(text, earlier, name),
            Self::Removed { earlier } => formulas.without_sheet(text, earlier),
        }
    }
}

/// A cell, or the cells from a first to a last one, as a formula names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaReference {
    /// `None` when the formula doesn't name a sheet.
    pub sheet_id: Option<SheetId>,
    pub rows: ReferenceLines,
    pub columns: ReferenceLines,
}

/// The first and the last row, or column, of a reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReferenceLines {
    pub first: ReferenceEnd,
    pub last: ReferenceEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReferenceEnd {
    pub line: u32,
    /// Written without `$`: seen from the next row, it is the next row too.
    pub is_relative: bool,
}

/// A reference without the cell its formula is in: `=A1` in `B2` and `=B2` in
/// `C3` are the same.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ReferenceFromCell {
    pub(crate) sheet_id: Option<SheetId>,
    pub(crate) rows: [EndFromCell; 2],
    pub(crate) columns: [EndFromCell; 2],
}

/// Past the end of the sheet, Excel counts on from its start: in a rule on
/// column B, the cell two columns to the left is in column XFD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EndFromCell {
    At(u32),
    Ahead(u32),
}

impl EndFromCell {
    /// `None` when it is the same line from every cell.
    pub(crate) const fn distance(self) -> Option<u32> {
        match self {
            Self::At(_) => None,
            Self::Ahead(distance) => Some(distance),
        }
    }

    const fn new(end: ReferenceEnd, cell_line: u32, axis: Axis) -> Self {
        if end.is_relative {
            Self::Ahead((end.line + axis.length() - cell_line) % axis.length())
        } else {
            Self::At(end.line)
        }
    }

    const fn seen_from(self, cell_line: u32, axis: Axis) -> ReferenceEnd {
        match self {
            Self::At(line) => ReferenceEnd {
                line,
                is_relative: false,
            },
            Self::Ahead(distance) => ReferenceEnd {
                line: (cell_line + distance) % axis.length(),
                is_relative: true,
            },
        }
    }
}

impl ReferenceLines {
    fn from_cell(self, cell_line: u32, axis: Axis) -> [EndFromCell; 2] {
        [self.first, self.last].map(|end| EndFromCell::new(end, cell_line, axis))
    }

    /// Counting on from the start of the sheet can put the last end first.
    fn new(ends: [EndFromCell; 2], cell_line: u32, axis: Axis) -> Self {
        let [one, other] = ends.map(|end| end.seen_from(cell_line, axis));
        if one.line <= other.line {
            Self {
                first: one,
                last: other,
            }
        } else {
            Self {
                first: other,
                last: one,
            }
        }
    }

    const fn moved_to(self, lines: Lines) -> Self {
        Self {
            first: ReferenceEnd {
                line: lines.first(),
                ..self.first
            },
            last: ReferenceEnd {
                line: lines.last(),
                ..self.last
            },
        }
    }
}

impl FormulaReference {
    pub(crate) fn from_cell(self, cell: CellPos) -> ReferenceFromCell {
        ReferenceFromCell {
            sheet_id: self.sheet_id,
            rows: self.rows.from_cell(cell.row.index(), Axis::Row),
            columns: self.columns.from_cell(cell.col.index(), Axis::Column),
        }
    }

    /// `None` for lines that no sheet has.
    pub(crate) fn area(&self) -> Option<Area> {
        let lines =
            |axis, ends: ReferenceLines| Lines::between(axis, ends.first.line, ends.last.line);
        let rows = lines(Axis::Row, self.rows)?;
        let columns = lines(Axis::Column, self.columns)?;

        let any = Area::new(CellPos::A1, CellPos::A1);
        Some(any.with_lines(rows).with_lines(columns))
    }

    pub(crate) fn moved_to(self, sheet_id: Option<SheetId>, area: Area) -> Self {
        Self {
            sheet_id,
            rows: self.rows.moved_to(area.lines(Axis::Row)),
            columns: self.columns.moved_to(area.lines(Axis::Column)),
        }
    }
}

impl ReferenceFromCell {
    pub(crate) fn seen_from(&self, cell: CellPos) -> FormulaReference {
        FormulaReference {
            sheet_id: self.sheet_id.clone(),
            rows: ReferenceLines::new(self.rows, cell.row.index(), Axis::Row),
            columns: ReferenceLines::new(self.columns, cell.col.index(), Axis::Column),
        }
    }
}

impl dyn FormulaReferences + '_ {
    /// The references of a formula in `cell`.
    pub(crate) fn references_from(
        &self,
        formula: &Formula,
        cell: CellPos,
    ) -> Vec<ReferenceFromCell> {
        let mut references = Vec::new();
        self.with_references(formula.as_str(), &mut |reference| {
            references.push(reference.clone().from_cell(cell));
            Some(reference)
        });

        references
    }

    /// The text that a formula of `from` has in `to`, when it is to say the same
    /// there.
    pub(crate) fn formula_in(&self, formula: &Formula, from: CellPos, to: CellPos) -> String {
        if from == to {
            return formula.as_str().to_owned();
        }

        self.with_references(formula.as_str(), &mut |reference| {
            Some(reference.from_cell(from).seen_from(to))
        })
    }
}
