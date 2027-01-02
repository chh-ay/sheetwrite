use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{name_key, Area, Axis, NameKey};
use sheetwrite_document::{
    ColumnId, ColumnTotal, FileProblems, FilterColor, HeaderText, ObjectId, ProblemCode, ShortText,
    Table, TableColumn, TableColumns, TableFilter, TableFilterColumn, TableFilterColumns,
    TableName, TableSortKey, TableSortKeys, TableStyle, TotalsFunction,
};

use super::{ColumnFormulas, FileTable, ObjectFormula};
use crate::address::parse_area;
use crate::defined_names::DefinedName;
use crate::error::{PackageFault, Result, XmlFault};
use crate::escaped_text::decode_escapes;
use crate::file_words::FileWord;
use crate::filters::{read_filter, read_sort, FileFilter, SortTag, SortedColumn};
use crate::input::Input;
use crate::number::parse_index;
use crate::problem::{TABLE_SETTING, UNKNOWN_TOTAL};
use crate::spreadsheet::{flag_or, has_flag, is_root, read_text};
use crate::subjects::TABLES;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// The attributes of the root, and what the elements in it say.
struct Parsed {
    id: ObjectId,
    name: TableName,
    area: Area,
    hides_header: bool,
    has_totals: bool,
    had_totals: bool,
    columns: Vec<TableColumn>,
    formulas: Vec<ColumnFormulas>,
    filter: Option<FileFilter>,
    sorted: Vec<SortedColumn>,
    style: Option<TableStyle>,
}

impl FileTable {
    /// `None` for a table that a workbook can't have, which is reported: its cells stay, and the
    /// rest of the file opens. `filter_colors` are those of the file's list of changes.
    pub(crate) fn read(
        mut xml: XmlReader<impl Input>,
        sheet: usize,
        filter_colors: &[Option<FilterColor>],
        taken_numbers: &mut TakenNumbers,
        problems: &mut FileProblems,
    ) -> Result<Option<Self>> {
        let Token::Start(root) = xml.next_token()? else {
            return Err(xml.locate(XmlFault::Syntax));
        };

        if !is_root(root, TABLES.word.as_bytes()) {
            return Err(xml.locate(PackageFault::Root));
        }

        let shown_name = text(root, b"displayName").and_then(|name| ShortText::new(&name));
        let name = shown_name
            .as_ref()
            .map_or("without a name", ShortText::as_str);
        let begun = Parsed::of(root, taken_numbers);
        let read = match begun {
            Some(table) => table.with_contents(&mut xml, filter_colors, problems)?,
            None => None,
        };
        if read.as_ref().is_some_and(|table| !table.has_data_row()) {
            let message = format!(
                "The table {name} had no row for data, so its cells are an ordinary range now."
            );
            problems.report((ProblemCode::TableNotLoaded, &message), None);
            return Ok(None);
        }

        let finished = read.and_then(|table| table.finish(sheet));
        if finished.is_none() {
            report_unusable(name, problems);
        }
        Ok(finished)
    }
}

impl Parsed {
    /// With everything inside the table's element. `None` when it has a column that no table can
    /// have.
    fn with_contents(
        mut self,
        xml: &mut XmlReader<impl Input>,
        filter_colors: &[Option<FilterColor>],
        problems: &mut FileProblems,
    ) -> Result<Option<Self>> {
        let mut taken_columns = TakenNumbers::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"tableColumn" => {
                    let number = taken_columns.take(&tag);
                    let id = format!("{}-column-{number}", self.id.as_str());
                    match column(tag, &id, problems) {
                        Some(column) => self.columns.push(column),
                        None => return Ok(None),
                    }
                    self.formulas.push(ColumnFormulas::read(xml, problems)?);
                }
                Token::Start(tag) if tag.local_name() == b"tableColumns" => {}
                Token::Start(tag) if tag.local_name() == b"autoFilter" => {
                    let mut filter = read_filter(xml, filter_colors, problems)?;
                    self.sorted = filter.sort.take().map_or_else(Vec::new, |sort| sort.keys);
                    self.filter = Some(filter);
                }
                Token::Start(tag) if tag.local_name() == b"sortState" => {
                    let sort = SortTag::parse(tag);
                    self.sorted = read_sort(xml, sort, filter_colors, problems)?.keys;
                }
                Token::Start(tag) if tag.local_name() == b"tableStyleInfo" => {
                    self.style = Some(style(tag));
                    xml.skip_element()?;
                }
                Token::Start(_) => {
                    problems.report(TABLE_SETTING, None);
                    xml.skip_element()?;
                }
                Token::Finish => return Ok(Some(self)),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    fn of(tag: StartTag<'_>, taken_numbers: &mut TakenNumbers) -> Option<Self> {
        let has_row = |name: &[u8], default: bool| match tag.attribute(name) {
            Some(count) => match parse_index(count.bytes())? {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            None => Some(default),
        };

        Some(Self {
            id: ObjectId::new(&format!("xlsx-table-{}", taken_numbers.take(&tag)))?,
            name: TableName::new(&tag.attribute(b"displayName")?.decode())?,
            area: parse_area(tag.attribute(b"ref")?.bytes())?,
            hides_header: !has_row(b"headerRowCount", true)?,
            has_totals: has_row(b"totalsRowCount", false)?,
            had_totals: flag_or(tag, b"totalsRowShown", true),
            columns: Vec::new(),
            formulas: Vec::new(),
            filter: None,
            sorted: Vec::new(),
            style: None,
        })
    }

    /// Sheetwrite 0.8.1 let people delete all rows of data, and saved the table without one.
    fn has_data_row(&self) -> bool {
        let own_rows = u32::from(!self.hides_header) + u32::from(self.has_totals);
        self.area.lines(Axis::Row).count() > own_rows
    }

    /// `None` for a table with which Excel opens no workbook.
    fn finish(self, sheet: usize) -> Option<FileTable> {
        let written_count = self
            .filter
            .as_ref()
            .map_or(0, |filter| filter.condition_count);
        let id_at = |place: u32| {
            let column = self.columns.get(usize_from_u32(place));
            column.map(|found| found.id.clone())
        };
        // Its buttons are in the header.
        let shown_filter = self.filter.filter(|_| !self.hides_header);
        let filter = shown_filter.and_then(|written| {
            // Of two conditions for one column, the first counts.
            let mut seen = FxHashSet::default();
            let mut columns = written.columns;
            columns.retain(|filtered| seen.insert(filtered.place));
            let known = columns.into_iter().filter_map(|filtered| {
                Some(TableFilterColumn {
                    column_id: id_at(filtered.place)?,
                    condition: filtered.condition,
                    hides_button: filtered.hides_button,
                })
            });
            TableFilterColumns::new(known.collect()).map(|columns| TableFilter { columns })
        });
        let first_column = self.area.first().col.index();
        let keys = self.sorted.into_iter().filter_map(|key| {
            Some(TableSortKey {
                column_id: id_at(key.column.index().checked_sub(first_column)?)?,
                by: key.by,
                is_descending: key.is_descending,
            })
        });
        let sort_keys = TableSortKeys::new(keys.collect());

        // While the totals row is shown, only its cells say what it holds.
        let mut columns = self.columns;
        let mut formulas = self.formulas;
        if self.has_totals {
            for (column, own) in columns.iter_mut().zip(&mut formulas) {
                column.hidden_total = None;
                own.total = None;
            }
        }

        let kept_count = filter.as_ref().map_or(0, |kept| {
            let columns = kept.columns.as_slice().iter();
            columns.filter(|column| column.condition.is_some()).count()
        });
        let table = Table {
            id: self.id,
            name: self.name,
            area: self.area,
            hides_header: self.hides_header,
            has_totals: self.has_totals,
            had_totals: self.had_totals && !self.has_totals,
            columns: TableColumns::new(columns)?,
            last_removed_number: None,
            style: self.style,
            filter,
            sort_keys: sort_keys.filter(|keys| !keys.as_slice().is_empty()),
        };
        table.fits_with_data().then_some(FileTable {
            sheet,
            table,
            formulas,
            is_filtered: written_count > 0,
            has_lost_condition: kept_count < written_count,
        })
    }
}

pub(crate) fn report_unusable(name: &str, problems: &mut FileProblems) {
    let message = format!("The table {name} can't be used here. Its cells were kept.");
    problems.report((ProblemCode::TableNotLoaded, &message), None);
}

fn column(tag: StartTag<'_>, id: &str, problems: &mut FileProblems) -> Option<TableColumn> {
    let function = match tag.attribute(b"totalsRowFunction").map(|word| word.bytes()) {
        // The formula of `custom` follows in an element of its own.
        None | Some(b"none" | b"custom") => None,
        Some(word) => {
            let known = TotalsFunction::from_word(word);
            if known.is_none() {
                problems.report(UNKNOWN_TOTAL, None);
            }

            known
        }
    };
    let label = || ShortText::new(&text(tag, b"totalsRowLabel")?).map(ColumnTotal::Label);

    Some(TableColumn {
        id: ColumnId::new(id)?,
        name: HeaderText::new(&text(tag, b"name")?)?,
        formula: None,
        hidden_total: function.map(ColumnTotal::Function).or_else(label),
    })
}

fn style(tag: StartTag<'_>) -> TableStyle {
    TableStyle {
        name: text(tag, b"name").and_then(|name| ShortText::new(&name)),
        shows_first_column: has_flag(tag, b"showFirstColumn"),
        shows_last_column: has_flag(tag, b"showLastColumn"),
        shows_row_stripes: has_flag(tag, b"showRowStripes"),
        shows_column_stripes: has_flag(tag, b"showColumnStripes"),
    }
}

fn text(tag: StartTag<'_>, name: &[u8]) -> Option<String> {
    let mut decoded = tag.attribute(name)?.decode().into_owned();
    decode_escapes(&mut decoded, 0);
    Some(decoded)
}

impl ColumnFormulas {
    /// Reads the open `<tableColumn>` up to its end tag.
    fn read(xml: &mut XmlReader<impl Input>, problems: &mut FileProblems) -> Result<Self> {
        let mut found = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"calculatedColumnFormula" => {
                    found.calculated = Some(ObjectFormula::read(has_flag(tag, b"array"), xml)?);
                }
                Token::Start(tag) if tag.local_name() == b"totalsRowFormula" => {
                    found.total = Some(ObjectFormula::read(has_flag(tag, b"array"), xml)?);
                }
                Token::Start(_) => {
                    problems.report(TABLE_SETTING, None);
                    xml.skip_element()?;
                }
                Token::End | Token::Finish => return Ok(found),
                Token::Text(_) => {}
            }
        }
    }
}

impl ObjectFormula {
    /// Reads the element whose start tag was given last, and which says `is_array`.
    fn read(is_array: bool, xml: &mut XmlReader<impl Input>) -> Result<Self> {
        let mut text = String::new();
        read_text(xml, &mut text)?;
        Ok(Self { text, is_array })
    }
}

/// The numbers that a file gave so far, to its tables or to the columns of one.
#[derive(Default)]
pub(crate) struct TakenNumbers {
    taken: FxHashSet<u32>,
    last_free: u32,
}

impl TakenNumbers {
    /// The number of `tag`. Without one, or when another has it, the next that is free.
    fn take(&mut self, tag: &StartTag<'_>) -> u32 {
        let written = tag.attribute(b"id").and_then(|id| parse_index(id.bytes()));
        if let Some(number) = written.filter(|number| self.taken.insert(*number)) {
            return number;
        }

        loop {
            self.last_free += 1;
            if self.taken.insert(self.last_free) {
                return self.last_free;
            }
        }
    }
}

/// The names that no further table can have: those of the whole workbook and of the tables so far.
pub(crate) struct TakenNames(FxHashSet<NameKey>);

impl TakenNames {
    pub(crate) fn of(names: &[DefinedName]) -> Self {
        let of_workbook = names.iter().filter(|defined| defined.sheet.is_none());
        Self(of_workbook.map(|defined| name_key(&defined.name)).collect())
    }

    /// Gives `false` for a name that is taken, with which Excel opens no workbook.
    pub(crate) fn take(&mut self, name: &TableName) -> bool {
        self.0.insert(name_key(name.as_str()))
    }
}
