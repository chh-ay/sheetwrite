use sheetwrite_base::{Axis, Lines, Row};

use crate::error::SheetFault;
use crate::number::{is_flag_off, parse_number};
use crate::spreadsheet::{has_flag, number_or_zero};
use crate::xml::tag::StartTag;

pub(crate) const OUTLINE_LEVEL_MAX: u32 = 7;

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

        Ok(Self {
            rows: Lines::between(Axis::Row, row.index(), row.index()).ok_or(SheetFault::Address)?,
            height: RowHeight::parse(tag)?,
            style,
            is_hidden: has_flag(tag, b"hidden"),
            outline_level: number_or_zero(tag, b"outlineLevel")
                .filter(is_allowed)
                .ok_or(SheetFault::Row)?,
            is_collapsed: has_flag(tag, b"collapsed"),
        })
    }

    /// Also true for rows without height, which Excel shows like hidden ones.
    #[must_use]
    pub fn hides_cells(&self) -> bool {
        self.is_hidden || self.height.is_some_and(|height| height.points == 0.0)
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

impl RowHeight {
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
