use sheetwrite_base::Axis;
use sheetwrite_document::{
    Color, FileProblems, FrozenColumnCount, FrozenPanes, FrozenRowCount, HeightInPoints, Loss,
    PaletteIndex, ProblemCode, SheetSettings, SheetView, ViewLayout, WidthInDigits, ZoomPercent,
};

use crate::error::Result;
use crate::file_words::FileWord;
use crate::formats::Palette;
use crate::input::Input;
use crate::number::{parse_flag, parse_index, parse_number};
use crate::problem::known;
use crate::problem::UNKNOWN_SETTING;
use crate::spreadsheet::{has_flag, read_children, Child};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

const SPLIT_WINDOW: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A split window can't be read here. Frozen rows and columns can.",
);
const OTHER_WINDOW: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "The workbook has several windows. Only the view of the first one was read.",
);
const LOTUS_SETTING: Loss<'static> = (
    ProblemCode::CalculationContentNotRead,
    "Calculation as in Lotus 1-2-3 can't be read here.",
);

const ROWS_HIDDEN_BY_DEFAULT: Loss<'static> = (
    ProblemCode::HiddenRowsNotRead,
    "The sheet hides all rows that it doesn't name. SUBTOTAL still counts them here.",
);

/// The settings of a sheet as far as they were read.
#[derive(Debug, Default)]
pub(crate) struct FoundSettings {
    pub(crate) settings: SheetSettings,
    pub(crate) tab_color: Option<Color>,
}

/// What is inside an element whose start tag was read.
#[derive(Debug, Clone, Copy)]
pub(crate) enum SettingsContent {
    Nothing,
    Properties,
    Views,
    PageTexts(OwnPageTexts),
    PageBreaks(Axis),
}

/// Which pages have headers and footers of their own.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OwnPageTexts {
    pub(super) of_first_page: bool,
    pub(super) of_even_pages: bool,
}

/// The value of an attribute, or `None` without it. Reports one that can't be read.
pub(super) fn setting<T>(
    tag: StartTag<'_>,
    name: &[u8],
    problems: &mut FileProblems,
    read: impl FnOnce(&[u8]) -> Option<T>,
) -> Option<T> {
    let value = read(tag.attribute(name)?.bytes());
    if value.is_none() {
        problems.report(UNKNOWN_SETTING, None);
    }

    value
}

/// As [`setting`], and also `None` for what Excel does without the attribute.
pub(super) fn setting_unless<T>(
    usual: &[u8],
    tag: StartTag<'_>,
    name: &[u8],
    problems: &mut FileProblems,
    read: impl FnOnce(&[u8]) -> Option<T>,
) -> Option<T> {
    let written = tag.attribute(name)?;
    if written.bytes() == usual {
        return None;
    }

    setting(tag, name, problems, read)
}

/// A flag that is on unless the file turns it off.
pub(super) fn is_turned_off(tag: StartTag<'_>, name: &[u8]) -> bool {
    tag.attribute(name)
        .is_some_and(|flag| !parse_flag(flag.bytes()))
}

impl FoundSettings {
    /// Reads the start tag of one of these elements. [`Self::read_content`] has to follow. `None` for
    /// an element of another subject.
    pub(crate) fn open(
        &mut self,
        tag: StartTag<'_>,
        problems: &mut FileProblems,
    ) -> Option<SettingsContent> {
        Some(match tag.local_name() {
            b"sheetPr" => {
                if has_flag(tag, b"transitionEvaluation") {
                    problems.report(LOTUS_SETTING, None);
                }
                // A name for macros, and that a filter is on. Both are reported themselves.
                tag.leave_out(&[b"codeName", b"filterMode"]);
                SettingsContent::Properties
            }
            b"sheetViews" => SettingsContent::Views,

            b"sheetFormatPr" => {
                self.read_line_defaults(tag, problems);
                SettingsContent::Nothing
            }
            b"sheetProtection" => {
                self.read_protection(tag, problems);
                SettingsContent::Nothing
            }

            b"printOptions" => {
                self.read_print_options(tag);
                SettingsContent::Nothing
            }
            b"pageMargins" => {
                self.read_margins(tag, problems);
                SettingsContent::Nothing
            }
            b"pageSetup" => {
                self.read_page_setup(tag, problems);
                SettingsContent::Nothing
            }

            b"headerFooter" => self.open_page_texts(tag),
            b"rowBreaks" => SettingsContent::PageBreaks(Axis::Row),
            b"colBreaks" => SettingsContent::PageBreaks(Axis::Column),
            _ => return None,
        })
    }

    pub(crate) fn read_content(
        &mut self,
        content: SettingsContent,
        xml: &mut XmlReader<impl Input>,
        palette: &Palette,
        problems: &mut FileProblems,
    ) -> Result<()> {
        match content {
            SettingsContent::Nothing => xml.finish_element(),
            SettingsContent::Properties => self.read_properties(xml, palette, problems),
            SettingsContent::Views => self.read_views(xml, problems),
            SettingsContent::PageTexts(own) => self.read_page_texts(xml, own, problems),
            SettingsContent::PageBreaks(axis) => self.read_page_breaks(xml, axis, problems),
        }
    }

    fn read_properties(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        palette: &Palette,
        problems: &mut FileProblems,
    ) -> Result<()> {
        read_children(xml, |tag| {
            match tag.local_name() {
                b"tabColor" => self.tab_color = known(problems, palette.parse_color(tag)),
                b"outlinePr" => {
                    let defaults = &mut self.settings.line_defaults;
                    defaults.sums_up_above = is_turned_off(tag, b"summaryBelow");
                    defaults.sums_up_at_the_left = is_turned_off(tag, b"summaryRight");
                }
                b"pageSetUpPr" => self.read_fit(tag),
                _ => return Child::Unknown,
            }
            Child::Read
        })
    }

    fn read_fit(&mut self, tag: StartTag<'_>) {
        if has_flag(tag, b"fitToPage") {
            self.fit_on_one_page();
        }
    }

    /// Excel ignores a height that isn't marked as set, and fits those rows to the usual font.
    fn read_line_defaults(&mut self, tag: StartTag<'_>, problems: &mut FileProblems) {
        // A height counts only with `customHeight`. The rows and columns say how deep they are
        // grouped.
        tag.leave_out(&[b"defaultRowHeight", b"outlineLevelRow", b"outlineLevelCol"]);
        tag.leave_out_usual(b"baseColWidth", b"8");

        let defaults = &mut self.settings.line_defaults;
        defaults.hides_rows = has_flag(tag, b"zeroHeight");
        if defaults.hides_rows {
            problems.report(ROWS_HIDDEN_BY_DEFAULT, None);
        }
        defaults.width = setting(tag, b"defaultColWidth", problems, |written| {
            WidthInDigits::new(parse_number(written)?)
        });
        if has_flag(tag, b"customHeight") {
            defaults.height = setting(tag, b"defaultRowHeight", problems, |written| {
                HeightInPoints::new(parse_number(written)?)
            });
        }
    }

    /// A sheet has a view for each window of the workbook. Excel shows the first window.
    fn read_views(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        problems: &mut FileProblems,
    ) -> Result<()> {
        let mut views = Vec::new();
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"sheetView" => {
                    let window = tag.attribute(b"workbookViewId");
                    let is_of_first = window.is_none_or(|id| parse_index(id.bytes()) == Some(0));
                    let view = read_view(tag, problems);
                    views.push((is_of_first, view, read_frozen_panes(xml, problems)?));
                }
                Token::Start(_) => xml.skip_unread()?,
                Token::End | Token::Finish => break,
                Token::Text(_) => {}
            }
        }

        if views.len() > 1 {
            problems.report(OTHER_WINDOW, None);
        }
        let of_first = views.iter().position(|(is_of_first, ..)| *is_of_first);
        if let Some((_, view, frozen)) = views.into_iter().nth(of_first.unwrap_or(0)) {
            self.settings.view = view;
            self.settings.frozen = frozen;
        }
        Ok(())
    }
}

fn read_view(tag: StartTag<'_>, problems: &mut FileProblems) -> SheetView {
    // Which tab was open is a setting of the window, and those are reported.
    tag.leave_out(&[b"tabSelected"]);
    let has_own_grid_color = is_turned_off(tag, b"defaultGridColor");
    SheetView {
        layout: setting_unless(b"normal", tag, b"view", problems, ViewLayout::from_word),
        zoom: setting_unless(b"100", tag, b"zoomScale", problems, |written| {
            ZoomPercent::new(u16::try_from(parse_index(written)?).ok()?)
        }),
        is_right_to_left: has_flag(tag, b"rightToLeft"),
        hides_grid_lines: is_turned_off(tag, b"showGridLines"),
        grid_line_color: if has_own_grid_color {
            setting(tag, b"colorId", problems, |written| {
                PaletteIndex::new(u8::try_from(parse_index(written)?).ok()?)
            })
        } else {
            None
        },
        hides_headings: is_turned_off(tag, b"showRowColHeaders"),
        hides_zeros: is_turned_off(tag, b"showZeros"),
        hides_outline_buttons: is_turned_off(tag, b"showOutlineSymbols"),
        shows_formulas: has_flag(tag, b"showFormulas"),
    }
}

/// Reads what is inside a view. Its selection is each person's own.
fn read_frozen_panes(
    xml: &mut XmlReader<impl Input>,
    problems: &mut FileProblems,
) -> Result<FrozenPanes> {
    let mut frozen = FrozenPanes::default();
    read_children(xml, |tag| {
        if tag.local_name() != b"pane" {
            return Child::Unknown;
        }

        frozen = parse_frozen_panes(tag, problems);
        Child::Read
    })?;
    Ok(frozen)
}

fn parse_frozen_panes(tag: StartTag<'_>, problems: &mut FileProblems) -> FrozenPanes {
    let state = tag.attribute(b"state");
    let is_frozen = state.is_some_and(|word| matches!(word.bytes(), b"frozen" | b"frozenSplit"));
    if !is_frozen {
        problems.report(SPLIT_WINDOW, None);
        return FrozenPanes::default();
    }

    FrozenPanes {
        rows: setting_unless(b"0", tag, b"ySplit", problems, |written| {
            FrozenRowCount::new(parse_index(written)?)
        }),
        columns: setting_unless(b"0", tag, b"xSplit", problems, |written| {
            FrozenColumnCount::new(parse_index(written)?)
        }),
    }
}
