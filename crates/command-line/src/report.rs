use std::io::{self, Write};

use serde::ser::{Error, SerializeStruct};
use serde::{Serialize, Serializer};
use serde_json::value::RawValue;
use sheetwrite_document::problem::Problem;
use sheetwrite_document::problem::ProblemSeverity;
use sheetwrite_document::record::to_json;

use crate::moment::MissingZone;

/// What the program ends with. A script can tell the cases apart without reading the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitStatus {
    Done,
    /// Done, and there is something to look at.
    Found,
    WrongArguments,
    FileFailed,
    /// Nothing was done, because the result could be wrong.
    Refused,
}

impl ExitStatus {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::Found => 1,
            Self::WrongArguments => 2,
            Self::FileFailed => 3,
            Self::Refused => 4,
        }
    }
}

pub(crate) struct Outcome {
    pub(crate) status: ExitStatus,
    pub(crate) report: Box<dyn Report>,
    pub(crate) missing_zone: Option<MissingZone>,
    /// The path of the workbook that was written.
    pub(crate) saved_to: Option<String>,
}

pub(crate) trait Report {
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()>;
    fn write_json(&self, output: &mut dyn Write) -> io::Result<()>;
}

pub(crate) fn write_json_line(report: &impl Serialize, output: &mut dyn Write) -> io::Result<()> {
    serde_json::to_writer(&mut *output, report)?;
    writeln!(output)
}

/// Why a command gave no report.
#[derive(Debug, Serialize)]
pub(crate) struct Failure {
    #[serde(skip)]
    pub(crate) status: ExitStatus,
    #[serde(flatten)]
    pub(crate) problems: ProblemList,
}

impl Failure {
    pub(crate) fn new(status: ExitStatus, problems: impl Into<ProblemList>) -> Self {
        Self {
            status,
            problems: problems.into(),
        }
    }

    pub(crate) fn write_text(&self, messages: &mut impl Write) -> io::Result<()> {
        self.problems.write_text(messages)
    }

    pub(crate) fn write_json(&self, output: &mut impl Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}

/// The problems of a report or a failure, and how many more there are.
#[derive(Debug)]
pub(crate) struct ProblemList {
    pub(crate) problems: Vec<Problem>,
    pub(crate) omitted_problem_count: usize,
}

impl Serialize for ProblemList {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The document crate alone knows how a problem is written.
        let written = self.problems.iter().map(to_json).map(RawValue::from_string);
        let listed: Vec<_> = written
            .collect::<Result<_, _>>()
            .map_err(S::Error::custom)?;

        let mut fields = serializer.serialize_struct("ProblemList", 2)?;
        fields.serialize_field("problems", &listed)?;
        fields.serialize_field("omittedProblemCount", &self.omitted_problem_count)?;
        fields.end()
    }
}

impl ProblemList {
    /// One line per problem, and the hint once after the problems that share it.
    pub(crate) fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        for (position, problem) in self.problems.iter().enumerate() {
            let severity = match problem.severity {
                ProblemSeverity::Error => "error",
                ProblemSeverity::Warning => "warning",
                ProblemSeverity::Info => "info",
            };
            write!(output, "{severity}: ")?;
            if let Some(location) = &problem.location {
                write!(output, "{location}: ")?;
            }

            writeln!(output, "{}", problem.message)?;
            let next = self.problems.get(position + 1);
            if next.is_none_or(|following| following.hint != problem.hint) {
                writeln!(output, "  {}", problem.hint)?;
            }
        }

        if self.omitted_problem_count > 0 {
            let more = counted(self.omitted_problem_count, "more problem");
            writeln!(output, "and {more}")?;
        }

        Ok(())
    }
}

impl From<Vec<Problem>> for ProblemList {
    fn from(problems: Vec<Problem>) -> Self {
        Self {
            problems,
            omitted_problem_count: 0,
        }
    }
}

/// `1 formula`, `2 formulas`.
pub(crate) fn counted(count: usize, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
}
