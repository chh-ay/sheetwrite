use sheetwrite_base::{Axis, Lines, Row};
use sheetwrite_document::{
    FileProblems, GroupDepth, HeightInPoints, HeightSource, LineRuns, Loss, ProblemCode,
};

use crate::columns::OUTLINE_LEVEL_MAX;
use crate::error::SheetFault;
use crate::formats::{NewFormats, Styles};
use crate::number::{is_flag_off, parse_number};
use crate::problem::UNKNOWN_SETTING;
use crate::spreadsheet::{has_flag, number_or_zero};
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

/// Also with a damaged flag, because the format can lock the cells of the row.
pub(crate) fn has_own_format(tag: StartTag<'_>) -> bool {
    tag.attribute(b"customFormat")
        .is_some_and(|flag| !is_flag_off(flag.bytes()))
}

impl RowSettings {
    pub(crate) fn parse(
        tag: StartTag<'_>,
        row: Row,
        cell_format_count: u32,
    ) -> Result<Self, SheetFault> {
        let is_known = |style: &u32| *style < cell_format_count;
        let style = if has_own_format(tag) {
            let written = number_or_zero(tag, b"s").filter(is_known);
            Some(written.ok_or(SheetFault::Style)?)
        } else {
            None
        };
        let is_allowed = |level: &u32| *level <= OUTLINE_LEVEL_MAX;
        // Excel shows a row without height like a hidden one.
        let height = RowHeight::parse(tag)?;
        let has_no_height = height.is_some_and(|own| own.points == 0.0);

        Ok(Self {
            rows: Lines::between(Axis::Row, row.index(), row.index()).ok_or(SheetFault::Address)?,
            height: height.filter(|_| !has_no_height),
            style,
            is_hidden: has_flag(tag, b"hidden") || has_no_height,
            outline_level: number_or_zero(tag, b"outlineLevel")
                .filter(is_allowed)
                .ok_or(SheetFault::Row)?,
            is_collapsed: has_flag(tag, b"collapsed"),
        })
    }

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

    fn parse(tag: StartTag<'_>) -> Result<Option<Self>, SheetFault> {
        let Some(written) = tag.attribute(b"ht") else {
            return Ok(None);
        };

        let points = parse_number(written.bytes()).filter(|points| *points >= 0.0);
        Ok(Some(Self {
            points: points.ok_or(SheetFault::Row)?,
            is_custom: has_flag(tag, b"customHeight"),
        }))
    }
}
