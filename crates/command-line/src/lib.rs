//! The `sheetwrite` program: it looks into Excel workbooks, recalculates and edits them, without
//! Excel and without a browser. Each command reads the file, asks the engine where it has to, and
//! gives a report as text or JSON. Nothing here decides what a formula means or how a file spells
//! a cell.

mod arguments;
mod calculation;
mod cell_content;
mod edit;
mod edited_workbook;
mod formula_text;
mod formula_tokens;
mod inspect;
mod mcp;
mod moment;
mod recalculate;
mod report;
mod saved_workbook;
mod sheet_size;
mod uncalculable;
mod validate;
mod workbook_file;

use std::ffi::OsString;
use std::io::{self, Write};

use clap::Parser;

use crate::arguments::{Arguments, Command};
pub use crate::report::ExitStatus;
use crate::report::{Failure, Outcome};

/// Runs one command line, whose first entry is the program's name. The report goes to `output`,
/// and what a person should know about a failure to `messages`.
pub fn run(
    command_line: impl IntoIterator<Item = OsString>,
    output: &mut impl Write,
    messages: &mut impl Write,
) -> ExitStatus {
    let arguments = match Arguments::try_parse_from(command_line) {
        Ok(arguments) => arguments,
        Err(usage) => return write_usage(&usage, output, messages),
    };

    let result = match &arguments.command {
        Command::Mcp(asked) => {
            // The server talks over the standard streams itself. Only its failure is told here.
            return mcp::run(asked).unwrap_or_else(|failure| {
                let written = write_failure(&failure, false, output, messages);
                written.unwrap_or(ExitStatus::FileFailed)
            });
        }
        Command::Inspect(asked) => inspect::run(asked),
        Command::Validate(asked) => validate::run(asked),
        Command::Recalc(asked) => recalculate::run(asked),
        Command::Edit(asked) => edit::run(asked),
    };

    let written = match result {
        Ok(outcome) => write_outcome(&outcome, arguments.json, output),
        Err(failure) => write_failure(&failure, arguments.json, output, messages),
    };

    // Whoever reads the output stopped reading, as `head` does.
    written.unwrap_or(ExitStatus::FileFailed)
}

/// Help and the version are asked for, so they are output and no failure.
fn write_usage(
    usage: &clap::Error,
    output: &mut impl Write,
    messages: &mut impl Write,
) -> ExitStatus {
    let text = usage.render();
    let (status, written) = if usage.use_stderr() {
        (ExitStatus::WrongArguments, write!(messages, "{text}"))
    } else {
        (ExitStatus::Done, write!(output, "{text}"))
    };

    written.map_or(ExitStatus::FileFailed, |()| status)
}

fn write_outcome(
    outcome: &Outcome,
    is_json: bool,
    output: &mut impl Write,
) -> io::Result<ExitStatus> {
    if is_json {
        let mut json = Vec::new();
        outcome.report.write_json(&mut json)?;
        output.write_all(&json)?;
    } else {
        let mut text = Vec::new();
        outcome.report.write_text(&mut text)?;
        output.write_all(without_controls(&text).as_bytes())?;
    }

    output.flush()?;
    Ok(outcome.status)
}

/// A workbook may hold characters that a terminal takes for commands. They are shown as `\u{1b}`.
fn without_controls(text: &[u8]) -> String {
    let mut shown = String::with_capacity(text.len());
    for character in String::from_utf8_lossy(text).chars() {
        if character.is_control() && !matches!(character, '\n' | '\t') {
            shown.extend(character.escape_unicode());
        } else {
            shown.push(character);
        }
    }

    shown
}

fn write_failure(
    failure: &Failure,
    is_json: bool,
    output: &mut impl Write,
    messages: &mut impl Write,
) -> io::Result<ExitStatus> {
    if is_json {
        failure.write_json(output)?;
        output.flush()?;
    } else {
        let mut text = Vec::new();
        failure.write_text(&mut text)?;
        messages.write_all(without_controls(&text).as_bytes())?;
    }

    Ok(failure.status)
}
