use sheetwrite_base::Axis;
use sheetwrite_document::{
    FileProblems, HeaderAndFooter, Inches, Loss, PageBreaks, PageCount, PageCounts, PageMargins,
    PageNumber, PageOrientation, PageSetup, PageText, PageTexts, PaperNumber, PrintPercent,
    PrintSize, PrintedErrors, PrintedNotes, ProblemCode,
};

use super::read::OwnPageTexts;
use super::read::{is_turned_off, setting, setting_unless};
use super::write::{if_off, if_on};
use super::{FoundSettings, SettingsContent};
use crate::error::Result;
use crate::file_words::FileWord;
use crate::input::Input;
use crate::number::{parse_index, parse_number};
use crate::problem::UNKNOWN_SETTING;
use crate::spreadsheet::{has_flag, read_children, read_text, Child};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::xml::writer::{Element, OpenTag};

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

        // The printer's own, whose settings are a part that is reported.
        tag.leave_out(&[
            b"r:id",
            b"horizontalDpi",
            b"verticalDpi",
            b"usePrinterDefaults",
        ]);
        // Either the pages or the scale count, and a first number only with its flag.
        tag.leave_out(&[b"fitToWidth", b"fitToHeight", b"scale", b"firstPageNumber"]);
        tag.leave_out_usual(b"copies", b"1");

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
                        xml.skip_unread()?;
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
        // A break can also be for a part of the line only.
        let last_across: &[u8] = match axis {
            Axis::Row => b"16383",
            Axis::Column => b"1048575",
        };
        read_children(xml, |tag| {
            if tag.local_name() != b"brk" {
                return Child::Unknown;
            }

            tag.leave_out_usual(b"min", b"0");
            tag.leave_out_usual(b"max", last_across);
            let line = setting(tag, b"id", problems, parse_index);
            if has_flag(tag, b"man") {
                lines.extend(line.filter(|&after| 0 < after && after < axis.length()));
            }
            Child::Read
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

/// A mark in `<sheetPr>` says so; without it, Excel takes the percent.
pub(super) const fn fits_pages(setup: &PageSetup) -> bool {
    matches!(setup.size, Some(PrintSize::FitPages(_)))
}

pub(super) fn write_print_settings(sheet: &mut Element<'_>, setup: &PageSetup) {
    let has_options = setup.is_centered_horizontally
        || setup.is_centered_vertically
        || setup.prints_grid_lines
        || setup.prints_headings;
    if has_options {
        sheet
            .child("printOptions")
            .optional_attribute("horizontalCentered", if_on(setup.is_centered_horizontally))
            .optional_attribute("verticalCentered", if_on(setup.is_centered_vertically))
            .optional_attribute("headings", if_on(setup.prints_headings))
            .optional_attribute("gridLines", if_on(setup.prints_grid_lines));
    }

    if let Some(margins) = &setup.margins {
        sheet
            .child("pageMargins")
            .attribute("left", margins.left.get())
            .attribute("right", margins.right.get())
            .attribute("top", margins.top.get())
            .attribute("bottom", margins.bottom.get())
            .attribute("header", margins.header.get())
            .attribute("footer", margins.footer.get());
    }

    write_page(sheet, setup);
    if let Some(texts) = &setup.texts {
        write_page_texts(sheet, texts);
    }
    write_page_breaks(sheet, "rowBreaks", Axis::Column, setup.row_breaks.as_ref());
    write_page_breaks(sheet, "colBreaks", Axis::Row, setup.column_breaks.as_ref());
}

fn write_page(sheet: &mut Element<'_>, setup: &PageSetup) {
    let (percent, pages) = match &setup.size {
        Some(PrintSize::Percent(percent)) => (Some(percent.get()), None),
        Some(PrintSize::FitPages(pages)) => (None, Some(pages)),
        None => (None, None),
    };
    // 1 is what Excel takes without the attribute, and 0 stands for as many as it takes.
    let written = |count: Option<PageCount>| match count.map(PageCount::get) {
        Some(1) => None,
        Some(own) => Some(own),
        None => Some(0),
    };
    let first_page = setup.first_page_number.map(PageNumber::get);
    let order = setup.goes_right_before_down.then_some("overThenDown");

    let mut xml = String::new();
    OpenTag::new(&mut xml, "pageSetup")
        .optional_attribute("paperSize", setup.paper.map(PaperNumber::get))
        .optional_attribute("scale", percent)
        .optional_attribute("firstPageNumber", first_page)
        .optional_attribute("fitToWidth", pages.and_then(|counts| written(counts.wide)))
        .optional_attribute("fitToHeight", pages.and_then(|counts| written(counts.tall)))
        .optional_attribute("pageOrder", order)
        .optional_attribute("orientation", setup.orientation)
        .optional_attribute("blackAndWhite", if_on(setup.is_black_and_white))
        .optional_attribute("draft", if_on(setup.is_draft))
        .optional_attribute("cellComments", setup.notes)
        .optional_attribute("useFirstPageNumber", if_on(first_page.is_some()))
        .optional_attribute("errors", setup.errors);
    if xml != "<pageSetup/>" {
        sheet.piece(&xml);
    }
}

fn write_page_texts(sheet: &mut Element<'_>, texts: &PageTexts) {
    let PageTexts {
        all_or_odd_pages,
        even_pages,
        first_page,
        keeps_its_size,
        ignores_page_margins,
    } = texts;
    let mut element = sheet
        .child("headerFooter")
        .optional_attribute("differentOddEven", if_on(even_pages.is_some()))
        .optional_attribute("differentFirst", if_on(first_page.is_some()))
        .optional_attribute("scaleWithDoc", if_off(*keeps_its_size))
        .optional_attribute("alignWithMargins", if_off(*ignores_page_margins))
        .content();

    for (own, header, footer) in [
        (all_or_odd_pages, "oddHeader", "oddFooter"),
        (even_pages, "evenHeader", "evenFooter"),
        (first_page, "firstHeader", "firstFooter"),
    ] {
        let Some(pair) = own else {
            continue;
        };
        for (name, text) in [(header, &pair.header), (footer, &pair.footer)] {
            if let Some(written) = text {
                element.child(name).text(written.as_str());
            }
        }
    }
}

/// `across` is the axis along which each break goes, from the first to the last line.
fn write_page_breaks(
    sheet: &mut Element<'_>,
    name: &'static str,
    across: Axis,
    breaks: Option<&PageBreaks>,
) {
    let Some(lines) = breaks
        .map(PageBreaks::as_slice)
        .filter(|all| !all.is_empty())
    else {
        return;
    };

    let list = sheet.child(name).attribute("count", lines.len());
    let mut element = list.attribute("manualBreakCount", lines.len()).content();
    for line in lines {
        element
            .child("brk")
            .attribute("id", *line)
            .attribute("max", across.length() - 1)
            .attribute("man", true);
    }
}
