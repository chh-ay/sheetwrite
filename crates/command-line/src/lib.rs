//! The `sheetwrite` program: it looks into Excel workbooks, recalculates and edits them, without
//! Excel and without a browser. Each command reads the file, asks the engine where it has to, and
//! gives a report as text or JSON. Nothing here decides what a formula means or how a file spells
//! a cell.

mod arguments;
mod calculation;
mod cell_content;
mod cell_formats;
mod edit;
mod formula_text;
mod formula_tokens;
mod inspect;
mod moment;
mod opened_workbook;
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
    let answer = answer(command_line, output, messages);
    match answer.written {
        Ok(()) => answer.status,
        // Whoever reads the report stopped reading, as `head` does. The command itself is done.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => answer.status,
        Err(error) => {
            let saved = match answer.saved_to {
                Some(path) => format!("The workbook is saved to {path}, but the"),
                None => "The".to_owned(),
            };
            // The messages can be closed too, and then only the status is left.
            let _is_read = writeln!(messages, "{saved} report couldn't be written: {error}");
            ExitStatus::FileFailed
        }
    }
}

struct Answer {
    status: ExitStatus,
    /// Whether the report could be written.
    written: io::Result<()>,
    saved_to: Option<String>,
}

fn answer(
    command_line: impl IntoIterator<Item = OsString>,
    output: &mut impl Write,
    messages: &mut impl Write,
) -> Answer {
    let arguments = match Arguments::try_parse_from(command_line) {
        Ok(arguments) => arguments,
        Err(usage) => return write_usage(&usage, output, messages),
    };

    let result = match &arguments.command {
        Command::Inspect(asked) => inspect::run(asked),
        Command::Validate(asked) => validate::run(asked),
        Command::Recalc(asked) => recalculate::run(asked),
        Command::Edit(asked) => edit::run(asked),
    };
    match result {
        Ok(outcome) => Answer {
            status: outcome.status,
            written: write_outcome(&outcome, arguments.json, output, messages),
            saved_to: outcome.saved_to,
        },
        Err(failure) => Answer {
            status: failure.status,
            written: write_failure(&failure, arguments.json, output, messages),
            saved_to: None,
        },
    }
}

/// Help and the version are asked for, so they are output and no failure.
fn write_usage(usage: &clap::Error, output: &mut impl Write, messages: &mut impl Write) -> Answer {
    let text = usage.render();
    let (status, written) = if usage.use_stderr() {
        (ExitStatus::WrongArguments, write!(messages, "{text}"))
    } else {
        (ExitStatus::Done, write!(output, "{text}"))
    };

    Answer {
        status,
        written,
        saved_to: None,
    }
}

fn write_outcome(
    outcome: &Outcome,
    is_json: bool,
    output: &mut impl Write,
    messages: &mut impl Write,
) -> io::Result<()> {
    if let Some(missing) = &outcome.missing_zone {
        let warning = format!("warning: {missing}\n");
        // The report comes also when nobody reads the messages.
        let _is_read = messages.write_all(without_controls(warning.as_bytes()).as_bytes());
    }

    if is_json {
        outcome.report.write_json(output)?;
    } else {
        let mut text = Vec::new();
        outcome.report.write_text(&mut text)?;
        output.write_all(without_controls(&text).as_bytes())?;
    }

    output.flush()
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
) -> io::Result<()> {
    if is_json {
        failure.write_json(output)?;
        output.flush()
    } else {
        let mut text = Vec::new();
        failure.write_text(&mut text)?;
        messages.write_all(without_controls(&text).as_bytes())
    }
}
