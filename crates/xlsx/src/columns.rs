use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{ColumnSettings, FileProblems, GroupDepth, LineRuns, WidthInDigits};

use crate::error::{Result, SheetFault};
use crate::formats::Styles;
use crate::input::Input;
use crate::number::parse_number;
use crate::problem::UNKNOWN_SETTING;
use crate::spreadsheet::{has_flag, number_or_zero};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Every column could have settings of its own.
const RUNS_MAX: usize = usize_from_u32(Axis::Column.length());
pub(crate) const OUTLINE_LEVEL_MAX: u32 = 7;

/// Excel's own, in digits of Calibri with 11 points, for a sheet that names none.
pub(crate) const USUAL_WIDTH: f64 = 9.140_625;

/// What a sheet says about its columns. A sheet can have several `<cols>`, and where two of their
/// entries overlap, the later one counts, but it unlocks no cells.
#[derive(Debug, Default)]
pub(crate) struct Columns(Vec<Entry>);

#[derive(Debug)]
struct Entry {
    columns: Lines,
    /// The cell format of its blank cells.
    style: u32,
    settings: ColumnSettings,
}

impl Columns {
    /// Adds what the open `<cols>` has, up to its end tag. `usual_width` is that of the columns
    /// without an entry.
    pub(crate) fn read(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        cell_format_count: u32,
        usual_width: Option<WidthInDigits>,
        problems: &mut FileProblems,
    ) -> Result<()> {
        loop {
            match xml.next_token()? {
                Token::Start(_) if self.0.len() == RUNS_MAX => {
                    return Err(xml.locate(SheetFault::Column));
                }
                Token::Start(tag) if tag.local_name() == b"col" => {
                    let entry = parse_entry(tag, cell_format_count, usual_width, problems);
                    self.0.push(entry.map_err(|fault| xml.locate(fault))?);
                    xml.skip_element()?;
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }

    /// The last column with a width or a format of its own.
    pub(crate) fn last(&self) -> Option<u32> {
        self.0.iter().map(|entry| entry.columns.last()).max()
    }

    pub(crate) fn formats(&self) -> impl Iterator<Item = (Lines, u32)> + '_ {
        self.0.iter().map(|entry| (entry.columns, entry.style))
    }

    pub(crate) fn style_of(&self, column: u32) -> u32 {
        let mut entries = self.0.iter().rev();
        let holder =
            entries.find(|entry| (entry.columns.first()..=entry.columns.last()).contains(&column));
        holder.map_or(0, |entry| entry.style)
    }

    pub(crate) fn take_runs(&mut self, styles: &Styles) -> LineRuns<ColumnSettings> {
        let mut entries = std::mem::take(&mut self.0);
        for entry in entries.iter_mut().filter(|entry| entry.style != 0) {
            entry.settings.format = styles.cell_format(entry.style).map(Box::new);
        }

        let runs = entries
            .iter()
            .map(|entry| (entry.columns, entry.settings.clone()));
        LineRuns::new(runs).unwrap_or_else(|| overlapped(&entries))
    }
}

/// For entries that Excel doesn't write: they overlap or aren't in order. A column has its last
/// one, with the format of the last that locks it. A damaged file can name all columns thousands
/// of times, so nothing is copied before that is known.
#[expect(clippy::expect_used, reason = "each column comes once and in order")]
fn overlapped(entries: &[Entry]) -> LineRuns<ColumnSettings> {
    let mut last: Vec<Option<&ColumnSettings>> = vec![None; RUNS_MAX];
    let mut last_locked = last.clone();
    for Entry {
        columns, settings, ..
    } in entries
    {
        let places = usize_from_u32(columns.first())..=usize_from_u32(columns.last());
        if is_locked(settings) {
            last_locked[places.clone()].fill(Some(settings));
        }
        last[places].fill(Some(settings));
    }

    let settled = last.into_iter().zip(last_locked);
    let each = (0..).zip(settled).filter_map(|(column, (own, locked))| {
        let one = Lines::between(Axis::Column, column, column)?;
        let mut settings = own?.clone();
        if let Some(locked) = locked {
            settings.format.clone_from(&locked.format);
        }
        Some((one, settings))
    });
    LineRuns::new(each).expect("each column comes once and in order")
}

/// Whether cells without a format of their own are locked there. They are, unless a format says
/// otherwise.
fn is_locked(settings: &ColumnSettings) -> bool {
    let format = settings.format.as_ref();
    format.is_none_or(|own| own.protection.locked != Some(false))
}

fn parse_entry(
    tag: StartTag<'_>,
    cell_format_count: u32,
    usual_width: Option<WidthInDigits>,
    problems: &mut FileProblems,
) -> Result<Entry, SheetFault> {
    let column = |name| number_or_zero(tag, name)?.checked_sub(1);
    let columns = column(b"min")
        .zip(column(b"max"))
        .and_then(|(first, last)| Lines::between(Axis::Column, first, last));
    let style = number_or_zero(tag, b"style").filter(|&index| index < cell_format_count);

    let digits = match tag.attribute(b"width") {
        Some(written) => {
            let number = parse_number(written.bytes()).filter(|digits| *digits >= 0.0);
            Some(number.ok_or(SheetFault::Column)?)
        }
        None => None,
    };
    // Excel shows a column without width like a hidden one.
    let has_no_width = digits == Some(0.0);
    let width = digits.filter(|_| !has_no_width).and_then(|number| {
        let known = WidthInDigits::new(number);
        if known.is_none() {
            problems.report(UNKNOWN_SETTING, None);
        }
        known
    });
    let usual = usual_width.map_or(USUAL_WIDTH, WidthInDigits::get);
    let is_set = has_flag(tag, b"customWidth") || has_flag(tag, b"bestFit");

    Ok(Entry {
        columns: columns.ok_or(SheetFault::Column)?,
        style: style.ok_or(SheetFault::Style)?,
        settings: ColumnSettings {
            width: width.filter(|own| is_set || own.get() != usual),
            width_fits_numbers: has_flag(tag, b"bestFit"),
            is_hidden: has_flag(tag, b"hidden") || has_no_width,
            group_depth: group_depth(tag, SheetFault::Column)?,
            has_collapsed_group: has_flag(tag, b"collapsed"),
            ..ColumnSettings::default()
        },
    })
}

/// Fails with `fault` for more groups than Excel has.
pub(crate) fn group_depth(
    tag: StartTag<'_>,
    fault: SheetFault,
) -> Result<Option<GroupDepth>, SheetFault> {
    let level = number_or_zero(tag, b"outlineLevel").filter(|&level| level <= OUTLINE_LEVEL_MAX);
    let number = u8::try_from(level.ok_or(fault)?);
    Ok(number.ok().and_then(GroupDepth::new))
}
