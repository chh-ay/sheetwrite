use sheetwrite_base::{Axis, Lines, Row};
use sheetwrite_document::{
    FileProblems, GroupDepth, HeightInPoints, HeightSource, LineRuns, Loss, ProblemCode,
};

use crate::columns::OUTLINE_LEVEL_MAX;
use crate::error::SheetFault;
use crate::formats::{NewFormats, Styles};
use crate::number::{parse_flag, parse_index, parse_number};
use crate::problem::UNKNOWN_SETTING;
use crate::xml::tag::StartTag;

/// The document keeps the format, and the grid doesn't draw it yet.
const FORMATTED_ROW: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A row has a format of its own. Its empty cells don't show it here.",
);

/// What a sheet says about rows one below the other. Rows that it doesn't name are as the sheet's
/// default has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowSettings {
    pub rows: Lines,
    pub height: Option<RowHeight>,
    /// The cell format of its blank cells, if it has one of its own.
    pub style: Option<u32>,
    pub is_hidden: bool,
    pub outline_level: u32,
    pub is_collapsed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowHeight {
    pub points: f64,
    /// Whether a person or a program set it. Excel fits the others to their cells.
    pub is_custom: bool,
}

/// What the start tag of a row says.
pub(crate) struct RowTag {
    pub(crate) row: Row,
    pub(crate) settings: RowSettings,
}

impl RowTag {
    pub(crate) fn parse(
        tag: StartTag<'_>,
        next_row: u32,
        cell_format_count: u32,
    ) -> Result<Self, SheetFault> {
        let mut written_row = None;
        let mut points = None;
        let mut has_set_height = false;
        let mut written_style = Some(0);
        let mut has_format = false;
        let mut is_hidden = false;
        let mut outline_level = 0;
        let mut is_collapsed = false;

        for attribute in tag.attributes() {
            let value = attribute.value.bytes();
            match attribute.name {
                b"r" => written_row = Some(value),
                b"ht" => points = Some(parse_height(value).ok_or(SheetFault::Row)?),
                b"customHeight" => has_set_height = parse_flag(value),
                b"s" => written_style = parse_index(value),
                b"customFormat" => has_format = parse_flag(value),
                b"hidden" => is_hidden = parse_flag(value),
                b"outlineLevel" => {
                    let level = parse_index(value).filter(|level| *level <= OUTLINE_LEVEL_MAX);
                    outline_level = level.ok_or(SheetFault::Row)?;
                }
                b"collapsed" => is_collapsed = parse_flag(value),
                // Borders for which Excel made the row higher, and its height says that.
                b"thickTop" | b"thickBot" => {}
                _ => tag.set_attribute_unread(attribute.name),
            }
        }

        let row = row_at(written_row, next_row)?;
        // The number alone doesn't count.
        let style = if has_format {
            let known = written_style.filter(|style| *style < cell_format_count);
            Some(known.ok_or(SheetFault::Style)?)
        } else {
            None
        };
        // Excel shows a row without height like a hidden one.
        let has_no_height = points == Some(0.0);
        let height = points.filter(|_| !has_no_height).map(|own| RowHeight {
            points: own,
            is_custom: has_set_height,
        });

        let settings = RowSettings {
            rows: Lines::between(Axis::Row, row.index(), row.index()).ok_or(SheetFault::Address)?,
            height,
            style,
            is_hidden: is_hidden || has_no_height,
            outline_level,
            is_collapsed,
        };
        Ok(Self { row, settings })
    }
}

impl RowSettings {
    fn for_document(
        &self,
        styles: &Styles,
        problems: &mut FileProblems,
    ) -> sheetwrite_document::RowSettings {
        if self.style.is_some_and(|style| style != 0) {
            problems.report(FORMATTED_ROW, None);
        }

        let depth = u8::try_from(self.outline_level).ok();
        sheetwrite_document::RowSettings {
            height: self.height.and_then(|own| own.for_document(problems)),
            is_hidden: self.is_hidden,
            group_depth: depth.and_then(GroupDepth::new),
            has_collapsed_group: self.is_collapsed,
            format: self
                .style
                .and_then(|own| styles.cell_format(own))
                .map(Box::new),
        }
    }

    fn is_default(&self) -> bool {
        let default = Self {
            rows: self.rows,
            height: None,
            style: None,
            is_hidden: false,
            outline_level: 0,
            is_collapsed: false,
        };
        *self == default
    }

    pub(crate) fn add_to(self, runs: &mut Vec<Self>) {
        if self.is_default() {
            return;
        }

        let before = runs.last_mut().filter(|run| {
            let is_next = run.rows.last() + 1 == self.rows.first();
            is_next
                && Self {
                    rows: run.rows,
                    ..self
                } == **run
        });
        let joined = before.and_then(|run| {
            run.rows = Lines::between(Axis::Row, run.rows.first(), self.rows.last())?;
            Some(())
        });
        if joined.is_none() {
            runs.push(self);
        }
    }
}

/// The row a `<row>` starts, whose `r` is `written`; without it the row follows the one before.
/// Rows must ascend, as every program writes them: otherwise a small file could make the reader
/// start block after block.
pub(crate) fn row_at(written: Option<&[u8]>, next_row: u32) -> Result<Row, SheetFault> {
    let index = match written {
        Some(value) => parse_index(value)
            .and_then(|number| number.checked_sub(1))
            .ok_or(SheetFault::Address)?,
        None => next_row,
    };

    if index < next_row {
        return Err(SheetFault::RowOrder);
    }

    Row::new(index).ok_or(SheetFault::Address)
}

fn parse_height(written: &[u8]) -> Option<f64> {
    parse_number(written).filter(|points| *points >= 0.0)
}

/// `rows` in the order of the file.
#[expect(
    clippy::expect_used,
    reason = "a sheet with rows out of order isn't read"
)]
pub(crate) fn runs_for_document(
    rows: &[RowSettings],
    styles: &Styles,
    problems: &mut FileProblems,
) -> LineRuns<sheetwrite_document::RowSettings> {
    let runs = rows
        .iter()
        .map(|run| (run.rows, run.for_document(styles, problems)));
    LineRuns::new(runs).expect("the rows are in order")
}

pub(crate) fn runs_of_document(
    rows: &LineRuns<sheetwrite_document::RowSettings>,
    formats: &mut NewFormats,
) -> Vec<RowSettings> {
    let runs = rows.iter().map(|(lines, its)| {
        let sheetwrite_document::RowSettings {
            height,
            is_hidden,
            group_depth,
            has_collapsed_group,
            format,
        } = its;

        RowSettings {
            rows: lines,
            height: height.as_ref().map(|own| RowHeight {
                points: own.points.get(),
                is_custom: own.source == HeightSource::Set,
            }),
            style: format.as_deref().map(|own| formats.place_of(own.clone())),
            is_hidden: *is_hidden,
            outline_level: group_depth.map_or(0, |depth| u32::from(depth.get())),
            is_collapsed: *has_collapsed_group,
        }
    });
    runs.collect()
}

impl RowHeight {
    fn for_document(self, problems: &mut FileProblems) -> Option<sheetwrite_document::RowHeight> {
        let known = HeightInPoints::new(self.points);
        if known.is_none() {
            problems.report(UNKNOWN_SETTING, None);
        }

        let source = if self.is_custom {
            HeightSource::Set
        } else {
            HeightSource::FitsText
        };
        known.map(|points| sheetwrite_document::RowHeight { points, source })
    }
}
