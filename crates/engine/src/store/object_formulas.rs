//! The document crate calls these. It knows sheets by id.

use super::*;
use crate::calc::RefFlags;
use crate::formula_rewrite::{
    remove_formula_sheet, rename_formula_sheet, rewrite_references, sort_formula, OnSheet,
    WrittenSheet,
};
use sheetwrite_base::{Axis, Row};
use sheetwrite_document::{
    FormulaReference, FormulaReferences, FormulaSheetNames, ReferenceEnd, ReferenceLines, SheetId,
    SheetName,
};

pub(crate) struct ObjectFormulas<'a> {
    pub(super) tabs: &'a Tabs,
}

impl FormulaReferences for ObjectFormulas<'_> {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        rewrite_references(formula, &mut |node, on_sheet| {
            let named = match on_sheet {
                OnSheet::OfFormula => None,
                OnSheet::Named(name) => Some(self.id_of_sheet(name)),
                OnSheet::Elsewhere => return WrittenSheet::AsBefore,
            };

            // A sheet that doesn't exist, or not any more.
            if named == Some(None) {
                return WrittenSheet::AsBefore;
            }

            let mut sheet = WrittenSheet::AsBefore;
            for_the_cells_in(node, &mut |cells| {
                sheet = self.replaced(cells, named.flatten(), replace);
            });

            sheet
        })
    }

    fn sorted_formula(&self, formula: &str, from: Row, to: Row) -> String {
        let down = to.index().wrapping_sub(from.index()).cast_signed();
        sort_formula(formula, down)
    }
}

impl FormulaSheetNames for ObjectFormulas<'_> {
    fn with_renamed_sheet(&self, formula: &str, earlier: &SheetName, name: &SheetName) -> String {
        rename_formula_sheet(formula, earlier.as_str(), name.as_str())
    }

    fn without_sheet(&self, formula: &str, name: &SheetName) -> String {
        remove_formula_sheet(formula, name.as_str())
    }
}

impl ObjectFormulas<'_> {
    fn id_of_sheet(&self, name: &str) -> Option<&SheetId> {
        self.tabs.id(self.tabs.called(name)?)
    }

    /// A reference without a replacement becomes `#REF!`.
    fn replaced(
        &self,
        cells: &mut Ast,
        sheet_id: Option<&SheetId>,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> WrittenSheet {
        let Some((rows, columns)) = lines_of(cells) else {
            return WrittenSheet::AsBefore;
        };

        let after = replace(FormulaReference {
            sheet_id: sheet_id.cloned(),
            rows,
            columns,
        });
        let sheet = after.and_then(|reference| self.written(cells, &reference, sheet_id));

        sheet.unwrap_or_else(|| {
            *cells = Ast::InvalidRef;
            WrittenSheet::AsBefore
        })
    }

    /// Returns `None` for a sheet that is gone.
    fn written(
        &self,
        cells: &mut Ast,
        reference: &FormulaReference,
        sheet_before: Option<&SheetId>,
    ) -> Option<WrittenSheet> {
        put_lines(cells, reference.rows, reference.columns);

        let Some(sheet_id) = &reference.sheet_id else {
            return Some(if sheet_before.is_none() {
                WrittenSheet::AsBefore
            } else {
                WrittenSheet::OfFormula
            });
        };

        if sheet_before == Some(sheet_id) {
            return Some(WrittenSheet::AsBefore);
        }

        let sheet = self.tabs.with_id(sheet_id)?;
        Some(WrittenSheet::Named(self.tabs.names()[sheet].clone()))
    }
}

type CellsVisit<'v> = dyn FnMut(&mut Ast) + 'v;

/// Finds the range inside `A1#` too.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
fn for_the_cells_in(node: &mut Ast, visit: &mut CellsVisit<'_>) -> bool {
    match node {
        Ast::Cell(..) | Ast::Range(..) => {
            visit(node);
            true
        }
        _ => node.fold_children_mut(&mut |child| for_the_cells_in(child, visit)),
    }
}

type RowsAndColumns = (ReferenceLines, ReferenceLines);

/// All rows of a sheet, as in `A:A`, are the same rows from every cell.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the caller passes a cell or a range"
)]
fn lines_of(cells: &Ast) -> Option<RowsAndColumns> {
    let ([top, left, bottom, right], [start, end]) = match *cells {
        Ast::Cell(row, column, flags) => ([row, column, row, column], [flags, flags]),
        Ast::Range(top, left, bottom, right, flags) => {
            ([top, left, bottom, right], [flags.start, flags.end])
        }
        _ => return None,
    };

    let lines = |axis: Axis, first: u32, last: u32, absolute: [bool; 2]| {
        let is_whole = first == 0 && last + 1 == axis.length();
        let end = |line, is_absolute: bool| ReferenceEnd {
            line,
            is_relative: !is_absolute && !is_whole,
        };

        ReferenceLines {
            first: end(first, absolute[0]),
            last: end(last, absolute[1]),
        }
    };

    Some((
        lines(Axis::Row, top, bottom, [start.row_abs(), end.row_abs()]),
        lines(Axis::Column, left, right, [start.col_abs(), end.col_abs()]),
    ))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the caller passes a cell or a range"
)]
fn put_lines(cells: &mut Ast, rows: ReferenceLines, columns: ReferenceLines) {
    let unchanged = lines_of(cells) == Some((rows, columns));
    if unchanged {
        return;
    }

    let flags = |row: ReferenceEnd, column: ReferenceEnd, before: RefFlags| {
        RefFlags::new(!row.is_relative, !column.is_relative).with_quoted(before.quoted())
    };
    match cells {
        Ast::Cell(row, column, cell_flags) => {
            *cell_flags = flags(rows.first, columns.first, *cell_flags);
            (*row, *column) = (rows.first.line, columns.first.line);
        }
        Ast::Range(top, left, bottom, right, range_flags) => {
            range_flags.start = flags(rows.first, columns.first, range_flags.start);
            range_flags.end = flags(rows.last, columns.last, range_flags.end);
            (*top, *left) = (rows.first.line, columns.first.line);
            (*bottom, *right) = (rows.last.line, columns.last.line);
        }
        _ => {}
    }
}
