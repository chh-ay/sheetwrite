//! Reports what a file holds that nothing here reads. Anything unknown counts as able to change
//! results, so a new kind of content can't make a recalculation wrong unnoticed.

use sheetwrite_document::{FileProblems, Loss, ProblemCode};

use crate::error::Result;
use crate::input::Input;
use crate::number::parse_flag;
use crate::package::CONTENT_TYPES_ENTRY;
use crate::spreadsheet::has_flag;
use crate::subjects::{self, Handling, Subject};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

const fn changes_results(message: &'static str) -> Loss<'static> {
    (ProblemCode::CalculationContentNotRead, message)
}

fn more_unknown(count: u32) -> String {
    match count {
        1 => "1 more unknown part was found.".to_owned(),
        _ => format!("{count} more unknown parts were found."),
    }
}

/// What is left to pass over after an element's start tag.
#[must_use]
pub(crate) enum Rest {
    /// The element is reported or not missed as a whole.
    Whole,
    /// Its attributes were read, and it has nothing inside.
    Nothing,
    /// A list, whose entries count one by one.
    Entries(&'static Subject),
    /// Settings and features of newer versions of Excel, each under an address of its own.
    Extensions,
}

/// `unknown` says what it is if no subject has it.
fn add(problems: &mut FileProblems, found: Option<&Subject>, unknown: impl FnOnce() -> String) {
    let Some(subject) = found else {
        let message = format!("The unknown {} can't be read here.", unknown());
        let loss = (ProblemCode::CalculationContentNotRead, message.as_str());
        problems.report_own(loss, more_unknown, None);
        return;
    };

    match subject.handling {
        Handling::Read | Handling::NotMissed => {}
        Handling::Lost(loss) => problems.report(loss, None),
    }
}

fn element(place: &str, name: &[u8]) -> String {
    format!("{place} element <{}>", String::from_utf8_lossy(name))
}

pub(crate) fn add_unknown_element(problems: &mut FileProblems, place: &str, name: &[u8]) {
    add(problems, None, || element(place, name));
}

pub(crate) fn add_part(problems: &mut FileProblems, name: &str) {
    if name != CONTENT_TYPES_ENTRY && !name.ends_with(".rels") {
        add(problems, subjects::of_part(name), || format!("part {name}"));
    }
}

/// A picture or a data type such as Stocks. The file has `#VALUE!` in such a cell.
pub(crate) fn add_rich_value(problems: &mut FileProblems) {
    let loss = changes_results("Pictures and data types in cells can't be read here.");
    problems.report(loss, None);
}

pub(crate) fn add_filter_settings(problems: &mut FileProblems) {
    add(problems, Some(&subjects::FILTER_SETTINGS), String::new);
}

pub(crate) fn add_workbook_element(problems: &mut FileProblems, tag: StartTag<'_>) -> Rest {
    match tag.local_name() {
        b"extLst" => return Rest::Extensions,
        b"calcPr" => {
            if has_flag(tag, b"iterate") {
                let loss = changes_results("Iterative calculation can't be read here.");
                problems.report(loss, None);
            }

            let has_full_precision = tag
                .attribute(b"fullPrecision")
                .is_none_or(|flag| parse_flag(flag.bytes()));
            if !has_full_precision {
                let loss =
                    changes_results("Calculation with displayed precision can't be read here.");
                problems.report(loss, None);
            }

            // How Excel divides its work, and the limits of iterative calculation.
            tag.leave_out(&[
                b"calcId",
                b"calcCompleted",
                b"calcOnSave",
                b"concurrentCalc",
                b"concurrentManualCount",
                b"forceFullCalc",
                b"fullCalcOnLoad",
                b"iterateCount",
                b"iterateDelta",
            ]);
            tag.leave_out_usual(b"calcMode", b"auto");
            tag.leave_out_usual(b"refMode", b"A1");
            return Rest::Nothing;
        }
        name => add(problems, subjects::of_workbook_element(name), || {
            element("workbook", name)
        }),
    }

    Rest::Whole
}

pub(crate) fn add_sheet_element(problems: &mut FileProblems, tag: StartTag<'_>) -> Rest {
    match tag.local_name() {
        b"extLst" => return Rest::Extensions,
        name => {
            if let Some(list) = subjects::of_sheet_list(name) {
                return Rest::Entries(list);
            }

            add(problems, subjects::of_sheet_element(name), || {
                element("sheet", name)
            });
        }
    }

    Rest::Whole
}

pub(crate) fn skip(
    problems: &mut FileProblems,
    rest: Rest,
    xml: &mut XmlReader<impl Input>,
) -> Result<()> {
    match rest {
        Rest::Whole => return xml.leave_out(),
        Rest::Nothing => return xml.finish_element(),
        Rest::Entries(_) | Rest::Extensions => {}
    }

    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                match rest {
                    Rest::Whole | Rest::Nothing => {}
                    Rest::Entries(list) => add(problems, Some(list), String::new),
                    Rest::Extensions => add_extension(problems, tag),
                }
                xml.leave_out()?;
            }
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

fn add_extension(problems: &mut FileProblems, tag: StartTag<'_>) {
    let written = tag.attribute(b"uri").map(|uri| uri.decode());
    let address = written.unwrap_or_default();
    add(problems, subjects::of_extension(&address), || {
        format!("extension {address}")
    });
}
