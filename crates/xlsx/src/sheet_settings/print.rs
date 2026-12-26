use sheetwrite_base::Axis;
use sheetwrite_document::{
    FileProblems, HeaderAndFooter, Inches, Loss, PageBreaks, PageCount, PageCounts, PageMargins,
    PageNumber, PageOrientation, PageText, PageTexts, PaperNumber, PrintPercent, PrintSize,
    PrintedErrors, PrintedNotes, ProblemCode,
};

use super::read::OwnPageTexts;
use super::read::{is_turned_off, setting, setting_unless};
use super::{FoundSettings, SettingsContent, UNKNOWN_SETTING};
use crate::error::Result;
use crate::file_words::FileWord;
use crate::input::Input;
use crate::number::{parse_index, parse_number};
use crate::spreadsheet::{has_flag, read_children, read_text};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

const OWN_PAPER_SIZE: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A paper size of the user's own can't be read here. The sheet prints on the printer's paper.",
);
const TOO_MANY_BREAKS: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A sheet has more page breaks than Excel keeps. They were left out.",
);
const LONG_PAGE_TEXT: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A header or footer is longer than Excel's 255 characters. It was left out.",
);

const NO_TEXTS: HeaderAndFooter = HeaderAndFooter {
    header: None,
    footer: None,
};

fn small_number(written: &[u8]) -> Option<u16> {
    u16::try_from(parse_index(written)?).ok()
}

impl FoundSettings {
    /// `<pageSetup>`, which comes later, can say another number of pages.
    pub(super) fn fit_on_one_page(&mut self) {
        let one = PageCount::new(1);
        self.settings.page_setup.size = Some(PrintSize::FitPages(PageCounts {
            wide: one,
            tall: one,
        }));
    }

    pub(super) fn read_print_options(&mut self, tag: StartTag<'_>) {
        let setup = &mut self.settings.page_setup;
        setup.is_centered_horizontally = has_flag(tag, b"horizontalCentered");
        setup.is_centered_vertically = has_flag(tag, b"verticalCentered");
        setup.prints_headings = has_flag(tag, b"headings");
        // Both have to be on, and Excel always writes them alike.
        setup.prints_grid_lines =
            has_flag(tag, b"gridLines") && !is_turned_off(tag, b"gridLinesSet");
    }

    pub(super) fn read_margins(&mut self, tag: StartTag<'_>, problems: &mut FileProblems) {
        let margins = parse_margins(tag);
        if margins.is_none() {
            problems.report(UNKNOWN_SETTING, None);
        }
        self.settings.page_setup.margins = margins;
    }

    pub(super) fn read_page_setup(&mut self, tag: StartTag<'_>, problems: &mut FileProblems) {
        if tag.attribute(b"paperHeight").is_some() || tag.attribute(b"paperWidth").is_some() {
            problems.report(OWN_PAPER_SIZE, None);
        }

        let size = match self.settings.page_setup.size {
            Some(PrintSize::FitPages(_)) => {
                Some(PrintSize::FitPages(read_page_counts(tag, problems)))
            }
            Some(PrintSize::Percent(_)) | None => {
                let percent = setting_unless(b"100", tag, b"scale", problems, |written| {
                    PrintPercent::new(small_number(written)?)
                });
                percent.map(PrintSize::Percent)
            }
        };

        let setup = &mut self.settings.page_setup;
        setup.size = size;
        setup.paper = setting(tag, b"paperSize", problems, |written| {
            PaperNumber::new(small_number(written)?)
        });
        setup.orientation = setting_unless(
            b"default",
            tag,
            b"orientation",
            problems,
            PageOrientation::from_word,
        );
        setup.notes = setting_unless(
            b"none",
            tag,
            b"cellComments",
            problems,
            PrintedNotes::from_word,
        );
        setup.errors = setting_unless(
            b"displayed",
            tag,
            b"errors",
            problems,
            PrintedErrors::from_word,
        );
        if has_flag(tag, b"useFirstPageNumber") {
            setup.first_page_number = setting(tag, b"firstPageNumber", problems, |written| {
                PageNumber::new(small_number(written)?)
            });
        }

        setup.is_black_and_white = has_flag(tag, b"blackAndWhite");
        setup.is_draft = has_flag(tag, b"draft");
        let order = tag.attribute(b"pageOrder");
        setup.goes_right_before_down = order.is_some_and(|word| word.bytes() == b"overThenDown");
    }

    pub(super) fn open_page_texts(&mut self, tag: StartTag<'_>) -> SettingsContent {
        self.settings.page_setup.texts = Some(PageTexts {
            all_or_odd_pages: None,
            even_pages: None,
            first_page: None,
            keeps_its_size: is_turned_off(tag, b"scaleWithDoc"),
            ignores_page_margins: is_turned_off(tag, b"alignWithMargins"),
        });

        SettingsContent::PageTexts(OwnPageTexts {
            of_first_page: has_flag(tag, b"differentFirst"),
            of_even_pages: has_flag(tag, b"differentOddEven"),
        })
    }

    /// Excel keeps the texts of first and even pages when they are turned off, but shows them
    /// nowhere.
    pub(super) fn read_page_texts(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        own: OwnPageTexts,
        problems: &mut FileProblems,
    ) -> Result<()> {
        let mut all = NO_TEXTS;
        let mut even = NO_TEXTS;
        let mut first = NO_TEXTS;
        loop {
            let target = match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"oddHeader" => &mut all.header,
                    b"oddFooter" => &mut all.footer,
                    b"evenHeader" => &mut even.header,
                    b"evenFooter" => &mut even.footer,
                    b"firstHeader" => &mut first.header,
                    b"firstFooter" => &mut first.footer,
                    _ => {
                        xml.skip_element()?;
                        continue;
                    }
                },
                Token::End | Token::Finish => break,
                Token::Text(_) => continue,
            };

            let mut text = String::new();
            read_text(xml, &mut text)?;
            *target = page_text(&text, problems);
        }

        if let Some(texts) = &mut self.settings.page_setup.texts {
            texts.all_or_odd_pages = (all != NO_TEXTS).then_some(all);
            texts.even_pages = own.of_even_pages.then_some(even);
            texts.first_page = own.of_first_page.then_some(first);
        }
        Ok(())
    }

    /// A file names the line before each break, counted from 1: that is the line after it, counted
    /// from 0. Breaks that Excel made itself aren't marked as set by hand.
    pub(super) fn read_page_breaks(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        axis: Axis,
        problems: &mut FileProblems,
    ) -> Result<()> {
        let mut lines = Vec::new();
        read_children(xml, |tag| {
            if tag.local_name() == b"brk" && has_flag(tag, b"man") {
                let line = setting(tag, b"id", problems, parse_index);
                lines.extend(line.filter(|&after| 0 < after && after < axis.length()));
            }
        })?;

        lines.sort_unstable();
        lines.dedup();
        if lines.is_empty() {
            return Ok(());
        }

        let breaks = PageBreaks::new(lines);
        if breaks.is_none() {
            problems.report(TOO_MANY_BREAKS, None);
        }
        match axis {
            Axis::Row => self.settings.page_setup.row_breaks = breaks,
            Axis::Column => self.settings.page_setup.column_breaks = breaks,
        }
        Ok(())
    }
}

fn parse_margins(tag: StartTag<'_>) -> Option<PageMargins> {
    let inches = |name| Inches::new(parse_number(tag.attribute(name)?.bytes())?);
    Some(PageMargins {
        left: inches(b"left")?,
        right: inches(b"right")?,
        top: inches(b"top")?,
        bottom: inches(b"bottom")?,
        header: inches(b"header")?,
        footer: inches(b"footer")?,
    })
}

/// An empty one is the same as none.
fn page_text(written: &str, problems: &mut FileProblems) -> Option<PageText> {
    if written.is_empty() {
        return None;
    }

    let text = PageText::new(written);
    if text.is_none() {
        problems.report(LONG_PAGE_TEXT, None);
    }
    text
}

/// 0 stands for as many pages as it takes.
fn read_page_counts(tag: StartTag<'_>, problems: &mut FileProblems) -> PageCounts {
    let mut count = |name: &[u8]| match tag.attribute(name) {
        None => PageCount::new(1),
        Some(written) if written.bytes() == b"0" => None,
        Some(_) => setting(tag, name, problems, |number| {
            PageCount::new(small_number(number)?)
        }),
    };
    PageCounts {
        wide: count(b"fitToWidth"),
        tall: count(b"fitToHeight"),
    }
}
