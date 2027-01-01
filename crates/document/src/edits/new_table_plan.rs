//! Making a table of cells and the way back, as Excel does: every column gets a header with a
//! name of its own, merges go, and a table has at least one row for data. Recorded in Excel
//! 16.0 (build 20625).

use sheetwrite_base::{Area, Axis, Lines};

use crate::address::A1Reference;
use crate::edits::edit::{EditAction, InsertShift};
use crate::edits::locks::allowed_change::EditedObject;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::moves::LinesEdit;
use crate::edits::plan::{invalid, not_possible, Planner};
use crate::edits::table_plan::{first_row, no_such_table};
use crate::edits::table_rows_plan::check_filter_shows_all;
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::short_text::ShortText;
use crate::table::{Table, TableFilter, TableName, TableStyle};

impl Planner<'_> {
    pub(super) fn create_table(
        &mut self,
        address: &A1Reference,
        has_header_row: bool,
        given_name: Option<&str>,
    ) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        let &[named] = address.areas() else {
            return Err(invalid(
                format!("{address} is more than one area."),
                "Name one area for the table.",
                address,
            ));
        };
        self.check_size(&Target {
            sheet: &sheet,
            area: named,
        })?;
        if let Some(other) = self.workbook.tables(&sheet.sheet_id, &[named]).first() {
            return Err(invalid(
                format!("{address} has cells of the table {}.", other.name.as_str()),
                "Leave out its cells, or use resizeTable to change that table.",
                address,
            ));
        }
        let name = self.name_for_table(given_name, address)?;

        let area = self.with_room(address, named, has_header_row)?;
        if self.list.is_refused {
            return Ok(());
        }

        // The room is made, so the cells have moved.
        self.make_planned()?;
        let sheet = sheet_of(self.workbook, address)?;
        let target = Target {
            sheet: &sheet,
            area,
        };
        self.check_size(&target)?;
        let place = ObjectPlace::on_sheet(sheet.clone());
        let merges = self
            .workbook
            .objects_on(&sheet.sheet_id, ObjectType::Merge, &[area]);
        for merge in merges {
            self.keep_object(&place, EditedObject::Removed(merge));
        }
        self.make_planned()?;

        let texts = self.header_texts(&target)?;
        let headers: Vec<_> = texts.iter().map(String::as_str).collect();
        let id = self.workbook.new_object_id();
        let plain = Table::plain(id, name, area, &headers)
            .ok_or_else(|| not_possible(EditAction::CreateTable))?;
        let table = Table {
            style: Some(first_style()),
            filter: Some(TableFilter::default()),
            ..plain
        };

        // Before they are headers, so that an undo finds them as plain cells again.
        self.write_headers(&sheet, &table, area.lines(Axis::Column))?;
        self.keep_object(
            &place,
            EditedObject::New(DocumentObject::Table(Box::new(table))),
        );
        Ok(())
    }

    /// A removed table in a change to objects says that formulas keep reading its cells.
    pub(super) fn table_to_cells(&mut self, name: &str) -> Result<(), Refusal> {
        let (sheet, table) = self
            .workbook
            .table_named(name)
            .ok_or_else(|| no_such_table(name))?;
        check_filter_shows_all(&sheet, &table)?;
        let before = DocumentObject::Table(Box::new(table));
        self.keep_object(&ObjectPlace::on_sheet(sheet), EditedObject::Removed(before));
        Ok(())
    }

    /// The area of the table after cells have made room for a missing header or data row.
    fn with_room(
        &mut self,
        address: &A1Reference,
        named: Area,
        has_header_row: bool,
    ) -> Result<Area, Refusal> {
        let rows = named.lines(Axis::Row);
        if has_header_row && rows.count() > 1 {
            return Ok(named);
        }

        let below = rows.last() + 1;
        let (Some(new), Some(all)) = (
            Lines::new(Axis::Row, below, 1),
            Lines::between(Axis::Row, rows.first(), below),
        ) else {
            return Err(invalid(
                "A table needs a header and a row for data.".to_owned(),
                "Name an area that doesn't end in the last row of the sheet.",
                address,
            ));
        };

        let room = if has_header_row {
            named.with_lines(new)
        } else {
            first_row(named)
        };
        let down = LinesEdit::insert(Some(InsertShift::Down));
        self.insert_or_delete(&A1Reference::new(address.sheet_name(), room), down)?;
        Ok(named.with_lines(all))
    }

    /// The given one, or the first of `Table1`, `Table2` and so on that is free.
    fn name_for_table(
        &self,
        given: Option<&str>,
        address: &A1Reference,
    ) -> Result<TableName, Refusal> {
        let Some(text) = given else {
            let mut numbered = (1_u32..).map(|number| format!("Table{number}"));
            let free = numbered.find(|name| !self.workbook.is_table_name_taken(name));
            return free
                .and_then(|name| TableName::new(&name))
                .ok_or_else(|| not_possible(EditAction::CreateTable));
        };

        if self.workbook.is_table_name_taken(text) {
            let message = format!("A table or a defined name is called {text} already.");
            let problem = Problem::new(ProblemCode::NameTaken, message);
            return Err(Box::new(problem.at(address.clone())));
        }

        given_table_name(text).map_err(|problem| Box::new(problem.at(address.clone())))
    }
}

pub(super) fn given_table_name(text: &str) -> Result<TableName, Refusal> {
    TableName::given(text).ok_or_else(|| {
        let message = format!("{text} can't be the name of a table.");
        let hint = "Begin with a letter, and use no spaces and no address of a cell.";
        Box::new(Problem::new(ProblemCode::InvalidEdit, message).with_hint(hint))
    })
}

/// What Excel gives a new table.
fn first_style() -> TableStyle {
    TableStyle {
        name: ShortText::new("TableStyleMedium2"),
        shows_first_column: false,
        shows_last_column: false,
        shows_row_stripes: true,
        shows_column_stripes: false,
    }
}
