//! The table of a pivot, as the file has it: where it stands, and its fields by their place in the
//! cache.

use sheetwrite_base::Area;
use sheetwrite_document::PivotRankUnit;

use super::cache::{flag, number, place, text};
use super::{LabelTest, ShownAsType, SortType, ValueTest};
use crate::address::parse_area;
use crate::error::Result;
use crate::file_words::FileWord;
use crate::input::Input;
use crate::number::parse_flag;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// What stands for the values among the fields of an axis.
const VALUES_FIELD: &[u8] = b"-2";
/// The same in the place that a sort names.
const VALUES_REFERENCE: &[u8] = b"4294967294";
/// More subtotals for a field than the one that its values have.
const CUSTOM_SUBTOTALS: [&[u8]; 11] = [
    b"sumSubtotal",
    b"countASubtotal",
    b"avgSubtotal",
    b"maxSubtotal",
    b"minSubtotal",
    b"productSubtotal",
    b"countSubtotal",
    b"stdDevSubtotal",
    b"stdDevPSubtotal",
    b"varSubtotal",
    b"varPSubtotal",
];

#[derive(Debug, Default)]
pub(super) struct FileTable {
    pub name: String,
    /// Without the report filters above it.
    pub body: Option<Area>,
    pub filter_row_count: usize,
    pub filter_column_count: usize,
    pub fields: Vec<TableField>,
    pub rows: Vec<AxisPlace>,
    pub columns: Vec<AxisPlace>,
    pub report_filters: Vec<ReportFilter>,
    pub values: Vec<DataField>,
    pub filters: Vec<ConditionFilter>,
    pub style: Option<FileStyle>,
    pub options: FileOptions,
}

#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the file"
)]
pub(super) struct FileOptions {
    pub hides_grand_total_row: bool,
    pub hides_grand_total_column: bool,
    pub hides_field_headers: bool,
    pub hides_expand_buttons: bool,
    pub hides_details: bool,
    pub keeps_column_widths: bool,
    pub resets_formats: bool,
    pub repeats_labels: bool,
    pub empty_text: Option<String>,
    pub error_text: Option<String>,
    pub row_header: Option<String>,
    pub column_header: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AxisPlace {
    Values,
    /// `None` for a place that is no number.
    Field(Option<usize>),
}

#[derive(Debug)]
pub(super) struct ReportFilter {
    pub field: Option<usize>,
    /// The one chosen item, by its place among those of the field.
    pub item: Option<usize>,
}

#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the file"
)]
pub(super) struct TableField {
    pub caption: Option<String>,
    /// `None` is by hand.
    pub sort: Option<SortType>,
    /// What a sort by value names: fields with the place of an item.
    pub sort_scope: Option<Vec<NamedItem>>,
    pub items: Vec<TableItem>,
    pub shows_items_without_data: bool,
    pub has_custom_subtotals: bool,
    pub is_outline: bool,
    pub is_compact: bool,
    pub has_subtotal: bool,
    pub has_subtotal_on_top: bool,
    pub has_blank_line_after_items: bool,
    pub has_page_break_after_items: bool,
    pub repeats_labels: Option<bool>,
}

/// A field in the place that a sort names, with one of its items.
#[derive(Debug, Clone, Copy)]
pub(super) struct NamedItem {
    pub field: AxisPlace,
    /// Among the items that the table lists. Of the values, the place of one.
    pub item: Option<usize>,
}

#[derive(Debug, Default)]
pub(super) struct TableItem {
    /// Among the items in the cache.
    pub place: Option<usize>,
    pub name: Option<String>,
    pub is_hidden: bool,
    pub is_collapsed: bool,
    /// A subtotal, and not an item.
    pub is_total: bool,
    /// A subtotal other than the usual one.
    pub is_custom_total: bool,
}

#[derive(Debug, Default)]
pub(super) struct DataField {
    pub field: Option<usize>,
    pub caption: Option<String>,
    pub summary: Option<String>,
    pub number_format: Option<u32>,
    /// `None` for a word that isn't known.
    pub shown_as: Option<ShownAsType>,
    pub base_field: usize,
    pub base_item: usize,
}

#[derive(Debug, Default)]
pub(super) struct ConditionFilter {
    pub field: Option<usize>,
    /// `None` for a word that isn't known.
    pub filter_type: Option<FilterType>,
    pub value: usize,
    pub first_text: Option<String>,
    pub second_text: Option<String>,
    pub numbers: Vec<Option<f64>>,
    pub rank: Option<FileRank>,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum FilterType {
    Label(LabelTest),
    Value(ValueTest),
    /// The first or last items by their values.
    Rank(PivotRankUnit),
    DateBetween,
}

impl FilterType {
    fn from_word(word: &[u8]) -> Option<Self> {
        if word == b"dateBetween" {
            return Some(Self::DateBetween);
        }

        let label = LabelTest::from_word(word).map(Self::Label);
        label
            .or_else(|| ValueTest::from_word(word).map(Self::Value))
            .or_else(|| PivotRankUnit::from_word(word).map(Self::Rank))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct FileRank {
    pub amount: f64,
    pub is_from_bottom: bool,
}

#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the file"
)]
pub(super) struct FileStyle {
    pub name: Option<String>,
    pub has_row_headers: bool,
    pub has_column_headers: bool,
    pub has_banded_rows: bool,
    pub has_banded_columns: bool,
}

impl FileTable {
    pub(super) fn read(xml: &mut XmlReader<impl Input>) -> Result<Self> {
        let mut table = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"pivotTableDefinition" if table.name.is_empty() => {
                        table.name = text(tag, b"name").unwrap_or_default();
                        table.options = FileOptions::of(tag);
                    }
                    // The newer one, in `extLst`.
                    b"pivotTableDefinition" => {
                        let repeats = flag(tag, b"fillDownLabelsDefault");
                        table.options.repeats_labels = repeats.unwrap_or(false);
                    }
                    b"location" => {
                        let area = tag.attribute(b"ref");
                        table.body = area.and_then(|written| parse_area(written.bytes()));
                        table.filter_row_count = place(tag, b"rowPageCount").unwrap_or(0);
                        table.filter_column_count = place(tag, b"colPageCount").unwrap_or(1);
                    }
                    b"pivotField" => {
                        let mut field = TableField::of(tag);
                        field.read_children(xml)?;
                        table.fields.push(field);
                    }
                    b"rowFields" => table.rows = read_axis(xml)?,
                    b"colFields" => table.columns = read_axis(xml)?,
                    b"pageField" => table.report_filters.push(ReportFilter {
                        field: place(tag, b"fld"),
                        item: place(tag, b"item"),
                    }),
                    b"dataField" => {
                        let mut value = DataField::of(tag);
                        value.read_children(xml)?;
                        table.values.push(value);
                    }
                    b"filter" => {
                        let mut filter = ConditionFilter::of(tag);
                        filter.read_children(xml)?;
                        table.filters.push(filter);
                    }
                    b"pivotTableStyleInfo" => table.style = Some(FileStyle::of(tag)),
                    b"pivotFields" | b"pageFields" | b"dataFields" | b"filters" | b"extLst"
                    | b"ext" => {}
                    _ => xml.skip_element()?,
                },
                Token::End | Token::Text(_) => {}
                Token::Finish => return Ok(table),
            }
        }
    }
}

impl FileOptions {
    fn of(tag: StartTag<'_>) -> Self {
        let is_on = |name: &[u8]| flag(tag, name).unwrap_or(true);
        let is_set = |name: &[u8]| flag(tag, name).unwrap_or(false);
        Self {
            // Excel's words are the other way round: a row of totals is under the columns.
            hides_grand_total_row: !is_on(b"rowGrandTotals"),
            hides_grand_total_column: !is_on(b"colGrandTotals"),
            hides_field_headers: !is_on(b"showHeaders"),
            hides_expand_buttons: !is_on(b"showDrill"),
            hides_details: !is_on(b"enableDrill"),
            keeps_column_widths: !is_set(b"useAutoFormatting"),
            resets_formats: !is_on(b"preserveFormatting"),
            repeats_labels: false,
            empty_text: text(tag, b"missingCaption").filter(|_| is_on(b"showMissing")),
            error_text: text(tag, b"errorCaption").filter(|_| is_set(b"showError")),
            row_header: text(tag, b"rowHeaderCaption"),
            column_header: text(tag, b"colHeaderCaption"),
        }
    }
}

impl TableField {
    fn of(tag: StartTag<'_>) -> Self {
        let is_on = |name: &[u8]| flag(tag, name).unwrap_or(true);
        let is_set = |name: &[u8]| flag(tag, name).unwrap_or(false);
        let sort_type = tag.attribute(b"sortType");
        Self {
            caption: text(tag, b"name"),
            sort: sort_type
                .and_then(|word| SortType::from_word(word.bytes()))
                .filter(|known| *known != SortType::Manual),
            sort_scope: None,
            items: Vec::new(),
            shows_items_without_data: is_on(b"showAll"),
            has_custom_subtotals: CUSTOM_SUBTOTALS.iter().any(|name| is_set(name)),
            is_outline: is_on(b"outline"),
            is_compact: is_on(b"compact"),
            has_subtotal: is_on(b"defaultSubtotal"),
            has_subtotal_on_top: is_on(b"subtotalTop"),
            has_blank_line_after_items: is_set(b"insertBlankRow"),
            has_page_break_after_items: is_set(b"insertPageBreak"),
            repeats_labels: None,
        }
    }

    fn read_children(&mut self, xml: &mut XmlReader<impl Input>) -> Result<()> {
        // How many of the elements passed through below are open.
        let mut depth = 0_usize;
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"items" | b"extLst" | b"ext" => depth += 1,
                    b"item" => {
                        self.items.push(TableItem::of(tag));
                        xml.skip_element()?;
                    }
                    b"autoSortScope" => self.sort_scope = Some(read_sort_scope(xml)?),
                    b"pivotField" => {
                        self.repeats_labels = flag(tag, b"fillDownLabels");
                        xml.skip_element()?;
                    }
                    _ => xml.skip_element()?,
                },
                Token::End if depth > 0 => depth -= 1,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

impl TableItem {
    fn of(tag: StartTag<'_>) -> Self {
        let kind = tag.attribute(b"t").map(|word| word.bytes());
        Self {
            place: place(tag, b"x"),
            name: text(tag, b"n"),
            is_hidden: flag(tag, b"h").unwrap_or(false),
            is_collapsed: !flag(tag, b"sd").unwrap_or(true),
            is_total: kind.is_some(),
            is_custom_total: kind.is_some_and(|word| word != b"default"),
        }
    }
}

impl DataField {
    fn of(tag: StartTag<'_>) -> Self {
        let shown_as = tag.attribute(b"showDataAs");
        Self {
            field: place(tag, b"fld"),
            caption: text(tag, b"name"),
            summary: text(tag, b"subtotal"),
            number_format: place(tag, b"numFmtId").and_then(|id| u32::try_from(id).ok()),
            shown_as: shown_as.map_or(Some(ShownAsType::Normal), |word| {
                ShownAsType::from_word(word.bytes())
            }),
            base_field: place(tag, b"baseField").unwrap_or(0),
            base_item: place(tag, b"baseItem").unwrap_or(0),
        }
    }

    /// The newer ways to show a value stand in an element of the same name in `extLst`.
    fn read_children(&mut self, xml: &mut XmlReader<impl Input>) -> Result<()> {
        let mut depth = 0_usize;
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"extLst" | b"ext" => depth += 1,
                    b"dataField" => {
                        let newer = tag.attribute(b"pivotShowAs");
                        self.shown_as = newer
                            .map_or(self.shown_as, |word| ShownAsType::from_word(word.bytes()));
                        xml.skip_element()?;
                    }
                    _ => xml.skip_element()?,
                },
                Token::End if depth > 0 => depth -= 1,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

impl ConditionFilter {
    fn of(tag: StartTag<'_>) -> Self {
        let word = tag.attribute(b"type");
        Self {
            field: place(tag, b"fld"),
            filter_type: word.and_then(|written| FilterType::from_word(written.bytes())),
            value: place(tag, b"iMeasureFld").unwrap_or(0),
            first_text: text(tag, b"stringValue1"),
            second_text: text(tag, b"stringValue2"),
            numbers: Vec::new(),
            rank: None,
        }
    }

    fn read_children(&mut self, xml: &mut XmlReader<impl Input>) -> Result<()> {
        let mut depth = 0_usize;
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"autoFilter" | b"filterColumn" | b"customFilters" => depth += 1,
                    b"customFilter" => {
                        self.numbers.push(number(tag, b"val"));
                        xml.skip_element()?;
                    }
                    b"top10" => {
                        self.rank = number(tag, b"val").map(|amount| FileRank {
                            amount,
                            is_from_bottom: !flag(tag, b"top").unwrap_or(true),
                        });
                        xml.skip_element()?;
                    }
                    _ => xml.skip_element()?,
                },
                Token::End if depth > 0 => depth -= 1,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

impl FileStyle {
    fn of(tag: StartTag<'_>) -> Self {
        let is_set = |name: &[u8]| {
            let written = tag.attribute(name);
            written.is_some_and(|value| parse_flag(value.bytes()))
        };
        Self {
            name: text(tag, b"name"),
            has_row_headers: is_set(b"showRowHeaders"),
            has_column_headers: is_set(b"showColHeaders"),
            has_banded_rows: is_set(b"showRowStripes"),
            has_banded_columns: is_set(b"showColStripes"),
        }
    }
}

fn read_axis(xml: &mut XmlReader<impl Input>) -> Result<Vec<AxisPlace>> {
    let mut places = Vec::new();
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                places.push(axis_place(tag, b"x"));
                xml.skip_element()?;
            }
            Token::End | Token::Finish => return Ok(places),
            Token::Text(_) => {}
        }
    }
}

fn read_sort_scope(xml: &mut XmlReader<impl Input>) -> Result<Vec<NamedItem>> {
    let mut named = Vec::new();
    let mut depth = 0_usize;
    loop {
        match xml.next_token()? {
            Token::Start(tag) => match tag.local_name() {
                b"pivotArea" | b"references" => depth += 1,
                b"reference" => {
                    let field = axis_place(tag, b"field");
                    depth += 1;
                    named.push(NamedItem { field, item: None });
                }
                b"x" => {
                    let item = place(tag, b"v");
                    if let Some(last) = named.last_mut() {
                        last.item = item;
                    }
                    xml.skip_element()?;
                }
                _ => xml.skip_element()?,
            },
            Token::End if depth > 0 => depth -= 1,
            Token::End | Token::Finish => return Ok(named),
            Token::Text(_) => {}
        }
    }
}

fn axis_place(tag: StartTag<'_>, name: &[u8]) -> AxisPlace {
    match tag.attribute(name).map(|value| value.bytes()) {
        Some(VALUES_FIELD | VALUES_REFERENCE) => AxisPlace::Values,
        _ => AxisPlace::Field(place(tag, name)),
    }
}
